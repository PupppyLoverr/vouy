#!/bin/bash
set -u
cd "$(dirname "$0")"
here=$PWD
: "${VOUY_ENGINE:=vouy}"
server=${VOUY_SERVER:-$here/target/debug/vouy-server}
every="files git hub crew flock tides accounts imports usage prefs knows machine team texts push sessions studio sites sims tools screen"
top=$(mktemp -d)
for block in $(seq 10 31 | shuf); do
  mine=${TMPDIR:-/tmp}/vouy-smoke-$block
  mkdir "$mine" 2> /dev/null && break
  mine=
done
[ -n "$mine" ] || { echo "Every block of ports is taken. Remove old ${TMPDIR:-/tmp}/vouy-smoke folders."; exit 1; }
trap 'rm -rf "$top"; rmdir "$mine"' EXIT
base=$((block * 1000))

one() {
  local name=$1 n=$2 r=$top/$1 port=$((base + $2)) model=$((base + 100 + $2)) pids=() code
  mkdir -p "$r/data/home/.vouy" "$r/work"
  [[ $name =~ ^(tides|flock|knows)$ ]] || mkdir -p "$r/work/aurora" "$r/work/site"
  case $name in
    sessions|studio|sites|sims)
      PORT=$port MODEL_PORT=$model VOUY_ENGINE=$VOUY_ENGINE bun "smoke_$name.ts" > "$r/out" 2>&1
      code=$?
      ;;
    *)
      python3 smoke_model.py "$model" "$r/model.log" > /dev/null 2>&1 & pids+=($!)
      touch "$r/model.log"
      export VOUY_DATA=$r/data VOUY_WORK=$r/work VOUY_LISTEN=127.0.0.1:$port VOUY_HOST=127.0.0.1 VOUY_NO_WIZARD=1 VOUY_NAME="Office Mac mini"
      export VOUY_PROVIDER_URL=http://127.0.0.1:$model/v1 VOUY_PROVIDER_KEY=test VOUY_MODEL=fake-1
      export TELEGRAM_PORT=$((base + 300 + n)) RELAY_PORT=$((base + 400 + n))
      export VOUY_TELEGRAM_API=http://127.0.0.1:$TELEGRAM_PORT VOUY_PUSH_RELAY=http://127.0.0.1:$RELAY_PORT
      [ "$(id -u)" = 0 ] && export VOUY_USER=0
      if [ "$name" = machine ]; then
        mkdir -p "$r/cdn"
        echo 99.0.0 > "$r/cdn/latest.txt"
        python3 -m http.server $((base + 500 + n)) --bind 127.0.0.1 --directory "$r/cdn" > /dev/null 2>&1 & pids+=($!)
        export VOUY_TEST_UPGRADE_BASE_URL=http://127.0.0.1:$((base + 500 + n))
      fi
      [ "$name" = screen ] && unset DISPLAY WAYLAND_DISPLAY
      if [ "$name" = screen ] && command -v Xvfb > /dev/null; then
        Xvfb ":$((block * 10 + 400 + n))" -screen 0 1600x1000x24 -nolisten tcp > /dev/null 2>&1 & pids+=($!)
        export DISPLAY=":$((block * 10 + 400 + n))"
        sleep 0.5
      fi
      if [ "$name" = tools ]; then
        touch "$r/media.log"
        python3 smoke_media.py $((base + 600 + n)) "$r/media.log" > /dev/null 2>&1 & pids+=($!)
        export VOUY_MEDIA_URL=http://127.0.0.1:$((base + 600 + n))
      fi
      cp "$(command -v "$VOUY_ENGINE")" "$r/vouy"
      export VOUY_ENGINE=$r/vouy
      if [ "$name" = tides ]; then
        python3 -c 'import fcntl,sys,time
f=open(sys.argv[1],"a"); fcntl.flock(f,fcntl.LOCK_EX); time.sleep(45)' "$r/data/home/.vouy/tides.lock" & pids+=($!)
        sleep 0.5
      fi
      (cd "$r" && exec "$server" > server.log 2>&1) & pids+=($!)
      for _ in $(seq 100); do grep -q "vouy://" "$r/server.log" 2>/dev/null && break; sleep 0.1; done
      local home=$r/data/home link
      invite() { "$server" link 2>&1 | grep -o 'vouy://[^ ]*' | head -1; }
      link=$(invite)
      local args=("$link")
      case $name in
        crew|team) args+=("$home" "$r/model.log") ;;
        flock|usage|prefs|texts) args+=("$home") ;;
        screen) args+=("$home" "$r/data" "$server") ;;
        tides) args+=("$home" "$VOUY_ENGINE" "$r/model.log") ;;
        accounts) args+=("$home" "$server" "$r/model.log" "$VOUY_PROVIDER_URL") ;;
        imports) args+=("$home" "$r/work") ;;
        tools) args+=("$home" "$r/work" "$r/model.log" "$r/media.log") ;;
        machine) args+=("$(invite)" "$r/data" "$(invite)") ;;
        push) args+=("" "$(invite)") ;;
        hub) args+=("$server" remove smoke-hub) ;;
        knows)
          python3 smoke_oauth.py $((base + 200 + n)) > /dev/null 2>&1 & pids+=($!)
          args+=("$home" "$r/work" "$here/smoke_mcp.py" "http://127.0.0.1:$((base + 200 + n))/mcp")
          ;;
      esac
      bun "smoke_$name.ts" "${args[@]}" > "$r/out" 2>&1
      code=$?
      for p in "${pids[@]}"; do pkill -P "$p"; kill "$p"; done 2> /dev/null
      ;;
  esac
  if [ $code = 0 ]; then
    echo "pass $name, $(grep -c '^ok' "$r/out") checks"
  else
    echo "FAIL $name"
    tail -n 12 "$r/out" | cut -c1-600 | sed 's/^/     /'
    return 1
  fi
}

n=0 bad=0 jobs=()
for name in ${*:-$every}; do
  n=$((n + 1))
  one "$name" "$n" & jobs+=($!)
  if [ ${#jobs[@]} -ge "${SMOKE_JOBS:-3}" ]; then
    wait "${jobs[0]}" || bad=1
    jobs=("${jobs[@]:1}")
  fi
done
for j in "${jobs[@]}"; do wait "$j" || bad=1; done
exit $bad
