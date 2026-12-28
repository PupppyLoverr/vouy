# Custom providers

Use this for any server that speaks one of three APIs: a model on your own computer, a company gateway, or a cloud provider Vouy does not list.

Add it under `providers` in `~/.vouy/settings.json`. The name you give it (`router` below) is what you pass to `--provider`.

## A full example

```json
{
  "providers": {
    "router": {
      "protocol": "openai-chat-completions",
      "base_url": "https://openrouter.ai/api/v1",
      "auth": { "type": "bearer", "env": "OPENROUTER_API_KEY" },
      "model_metadata": {
        "google/gemini-2.5-flash-lite": {
          "context_window": 1048576,
          "max_output_tokens": 65535,
          "supports_tool_use": true,
          "supports_vision": true,
          "reasoning_efforts": {
            "low": { "reasoning": { "effort": "low" } },
            "high": { "reasoning": { "effort": "high" } }
          }
        }
      }
    }
  }
}
```

```bash
vouy ask --provider router --model google/gemini-2.5-flash-lite --effort low "Fix the failing test"
```

A server on your own computer needs less:

```json
{
  "providers": {
    "local": {
      "protocol": "openai-chat-completions",
      "base_url": "http://localhost:11434/v1",
      "auth": { "type": "none" }
    }
  }
}
```

## Provider fields

The first three are required.

| Field | What it does |
| --- | --- |
| `protocol` | `openai-chat-completions`, `openai-responses` or `anthropic-messages`. |
| `base_url` | The address before `/chat/completions`, `/responses` or `/messages`. It must use `https`, except on this computer. |
| `auth` | `{ "type": "none" }`, `{ "type": "bearer", "env": "NAME" }` to read the key from an environment variable, or `{ "type": "command", "command": ["/path/to/helper"] }` to run a program that prints it. Never put the key itself in the file. |
| `headers` | Extra headers, each read from an environment variable: `{ "X-Org": { "env": "MY_ORG" } }`. |
| `reviewer_model` | The model that checks risky commands in Auto mode. |
| `title_model` | The model that names tasks. |
| `vision_model` | The model that reads images. |
| `fetch_models` | `true` asks the server for its list of models. |
| `timeouts` | `connect_ms`, `first_response_ms` and `stall_ms`. |
| `tool_choice_mode` | `omit` or `send`, for servers that need or refuse the `tool_choice` field. |
| `model_defaults` | Model fields for every model that does not set its own. |
| `model_metadata` | Model fields by model name. |

## Model fields

| Field | What it does |
| --- | --- |
| `context_window` | How many tokens the model can read. Vouy shortens long chats to fit. |
| `max_output_tokens` | The longest reply, in tokens. It must be smaller than `context_window`. |
| `supports_tool_use` | Whether the model can use tools. Vouy needs this to edit files and run commands. |
| `supports_vision` | Whether the model can read images. |
| `output_limit_field` | `max_tokens` or `max_completion_tokens`, for `openai-chat-completions` only. |
| `request` | Fields added to every request, such as `{ "temperature": 0.2 }`. |
| `reasoning_efforts` | The effort levels the model offers, and the fields that choose each one. |

## Reasoning effort

Servers ask for reasoning in different ways, so `reasoning_efforts` says exactly what each level sends:

| Server expects | Write |
| --- | --- |
| `reasoning_effort` | `"low": { "reasoning_effort": "low" }` |
| `reasoning.effort` | `"low": { "reasoning": { "effort": "low" } }` |
| A thinking budget | `"high": { "thinking": { "type": "enabled", "budget_tokens": 2048 } }` |

If you leave `reasoning_efforts` out, `vouy ask --effort low` still works on the two OpenAI protocols. Vouy sends the usual field for that protocol and says so. On `anthropic-messages`, list the levels yourself.

An empty list, `"reasoning_efforts": {}`, means the model has none, and `--effort` is refused.

## Fewer tokens

`vouy ask --lean` starts with shorter instructions and fewer tools. It suits small models and short coding tasks. The other tools are still there when the model looks for them.

## What a run used

`vouy ask --json` reports it:

- `usage.input_tokens` counts everything sent, including tokens the provider read from its cache.
- `usage.cache_read_tokens` is the cached part, when the provider reports it.
- `requests` splits the requests into `turn`, `compaction` and `safety_review`. Tokens used by safety reviews are not in `usage`.
- `effort` is the level the run asked for, or `default`.
