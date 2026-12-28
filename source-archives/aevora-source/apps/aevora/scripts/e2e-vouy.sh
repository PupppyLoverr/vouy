#!/bin/bash
# Lets the real Vouy work on a workspace through the real "aevora mcp". A script plays the language model, so nothing
# leaves this computer, and the settings of the person are not touched.
#   e2e-vouy.sh [VOUY] [AEVORA]
# Without a vouy command it says so and does nothing. PORT (18300) is the port of the model. With WINDOW=1 the app is
# open on DISPLAY meanwhile and does the work, and xdotool answers its questions with Escape.
set -u
here="$(cd "$(dirname "$0")" && pwd)"
vouy="${1:-${VOUY_BIN_PATH:-$(command -v vouy || true)}}"
aevora="${2:-$here/../target/debug/aevora}"
if [ -z "$vouy" ] || [ ! -x "$vouy" ]; then
  echo "SKIPPED: no vouy command. Give its path as the first argument."
  exit 0
fi
command -v python3 > /dev/null || { echo "SKIPPED: python3 is missing."; exit 0; }
if [ $# -lt 2 ]; then
  (cd "$here/.." && cargo build --quiet --package desktop) || exit 1
fi
port="${PORT:-18300}"
room="$(mktemp -d)"
model=
window=
trap 'stop_window; stop_model; rm -rf "$room"' EXIT
mkdir -p "$room/bin" "$room/home/.vouy" "$room/my workspace"
chmod 700 "$room/home/.vouy"
ln -s "$(realpath "$vouy")" "$room/bin/vouy"
ln -s "$(realpath "$aevora")" "$room/bin/aevora"
echo '{"format": "aevora-workspace", "version": 1, "id": "w_e2e"}' > "$room/my workspace/workspace.json"
cat > "$room/home/.vouy/settings.json" <<JSON
{
  "provider": "mock",
  "permission_mode": "ask",
  "permission": {"mcp_aevora_*": "allow"},
  "auto_upgrade": false,
  "providers": {"mock": {
    "protocol": "openai-chat-completions", "base_url": "http://127.0.0.1:$port/v1", "auth": {"type": "none"},
    "tool_choice_mode": "send",
    "model_metadata": {"mock-1": {
      "context_window": 128000, "max_output_tokens": 4096, "supports_tool_use": true, "supports_vision": false}}
  }},
  "models": {"mock": "mock-1"}
}
JSON

clean() {
  env -i PATH="$room/bin:/usr/local/bin:/usr/bin:/bin" HOME="$room/home" LANG=C.UTF-8 TERM=dumb NO_COLOR=1 \
    VOUY_DISABLE_KEYCHAIN=1 VOUY_NO_OPEN_BROWSER=1 VOUY_AUTO_UPGRADE=0 "$@" < /dev/null
}

stop_model() {
  [ -z "$model" ] && return
  kill "$model" 2> /dev/null
  wait "$model" 2> /dev/null
  model=
}

stop_window() {
  [ -z "$window" ] && return
  kill "$window" 2> /dev/null
  wait "$window" 2> /dev/null
  window=
}

start_window() {
  command -v xdotool > /dev/null || { echo "FAILED: WINDOW=1 needs xdotool."; exit 1; }
  (exec env -i PATH="$PATH" HOME="$room/home" LANG=C.UTF-8 DISPLAY="${DISPLAY:-}" XAUTHORITY="${XAUTHORITY:-}" \
    AEVORA_WORKSPACE="$room/my workspace" "$aevora" < /dev/null > "$room/window.log" 2>&1) &
  window=$!
  for _ in $(seq 200); do
    [ -e "$room/my workspace/.aevora/endpoint.json" ] && return
    kill -0 "$window" 2> /dev/null || break
    sleep 0.05
  done
  echo "FAILED: the window did not open."
  cat "$room/window.log"
  exit 1
}

refuse() { # WHAT: answers every question of the window while WHAT runs
  while sleep 1; do xdotool key Escape; done &
  local answers=$!
  "$@"
  kill "$answers" 2> /dev/null
  wait "$answers" 2> /dev/null
}

start_model() { # SCRIPT
  stop_model
  python3 "$here/e2e/model.py" "$port" "$here/e2e/$1.json" "$room/$1.log" &
  model=$!
  for _ in $(seq 100); do
    (exec 3<> "/dev/tcp/127.0.0.1/$port") 2> /dev/null && return
    kill -0 "$model" 2> /dev/null || break
    sleep 0.05
  done
  echo "FAILED: the model did not start on port $port."
  exit 1
}

failed=0
check() { # NAME PATTERN TEXT
  if grep -qE -- "$2" <<< "$3"; then
    echo "ok      $1"
  else
    echo "FAILED  $1: there is no /$2/ in"
    head -c 3000 <<< "$3" | sed 's/^/        /'
    failed=1
  fi
}

results() { # SCRIPT: what the tools told the model, one result on each line
  tail -n 1 "$room/$1.log" | python3 -c '
import json, sys
for message in json.load(sys.stdin)["messages"]:
    if message["role"] == "tool":
        content = message["content"]
        text = content if isinstance(content, str) else "".join(part.get("text", "") for part in content)
        print(text.replace("\n", "\\n"))'
}

cd "$room" || exit 1
said="$(clean aevora agents add Vouy --workspace "$room/my workspace" --level edit --tasks edit --connect vouy 2>&1)"
check "the agent gets access" 'Vouy has access: all canvases: edit' "$said"
check "vouy can start it" 'Vouy knows how to start it' "$said"
check "vouy takes every tool" '"status":"ready".*"tools_left_out":null.*"name":"save_items"' "$(clean vouy mcp show aevora --json)"

[ "${WINDOW:-}" = 1 ] && start_window
start_model make
check "vouy makes a canvas" 'Made the plan' "$(clean vouy ask --no-save "Make a launch plan in Aevora" 2>&1)"
told="$(results make)"
check "the toolbox shows all tools at once" 'each with its arguments.*mcp_aevora_get_status.*mcp_aevora_save_items' "$(sed -n 1p <<< "$told")"
check "the status is read" '"authorized":true' "$(sed -n 2p <<< "$told")"
[ -n "$window" ] && check "the window does the work" '"app_open":true' "$(sed -n 2p <<< "$told")"
check "a canvas is made" '"canvas":"c_' "$(sed -n 3p <<< "$told")"
check "a map and a note are added" '"\$note":"k_.*"tx":' "$(sed -n 4p <<< "$told")"

start_model change
answer=
reason=approval_required
[ -n "$window" ] && { answer=refuse; reason=declined; }
check "vouy changes a canvas" 'Changed the plan' "$($answer clean vouy ask --no-save "Set the date in the launch plan" 2>&1)"
told="$(results change)"
check "the canvas is found" 'Launch plan' "$(sed -n 1p <<< "$told")"
check "the note is read" 'Ask Mara about the date' "$(sed -n 2p <<< "$told")"
check "the change is made" '"\$card":"k_.*"tx":' "$(sed -n 3p <<< "$told")"
check "removing needs a person" "$reason" "$(sed -n 4p <<< "$told")"
check "the canvas shows the change" 'Website.*Book the room|Book the room.*Website' "$(sed -n 5p <<< "$told")"
check "the new text is there" 'The date is 4 May' "$(sed -n 5p <<< "$told")"

on_disk="$(cat "$room/my workspace"/canvases/*/canvas.json "$room/my workspace"/canvases/*/journal.log 2> /dev/null)"
check "the change is on disk" 'The date is 4 May' "$on_disk"
clean aevora agents revoke Vouy --workspace "$room/my workspace" > /dev/null
start_model change
clean vouy ask --no-save "Set the date in the launch plan" > /dev/null 2>&1
check "without access nothing is told" 'unauthorized' "$(results change | sed -n 1p)"

[ "$failed" = 0 ] && echo "All checks passed with Vouy $(clean vouy --version) and $(clean aevora --version)."
exit "$failed"
