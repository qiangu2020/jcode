# Named provider models and context overrides

Put local configuration in `~/.jcode/config.toml`. Back it up before migrating
another agent's settings. Keep API keys out of this file and out of Git.

## Choose a protocol and explicit model capabilities

A named OpenAI-compatible profile can select the Responses protocol explicitly.
The `api` values `responses` and `openai-responses` select `/responses` instead
of `/chat/completions`.

```toml
[providers.gateway]
type = "openai-compatible"
base_url = "https://gateway.example/v1"
api = "responses"
auth = "bearer"
api_key_env = "GATEWAY_API_KEY"
env_file = "gateway.env"
requires_api_key = true
model_catalog = false
default_model = "reasoning-model"

[[providers.gateway.models]]
id = "reasoning-model"
context_window = 1000000
max_output_tokens = 128000
input = ["text", "image"]
reasoning = true
reasoning_efforts = ["medium", "high", "xhigh", "max"]
reasoning_effort = "xhigh"
reasoning_required = false

[providers.gateway.headers]
originator = "my-client"
```

Store `GATEWAY_API_KEY=...` in `~/.config/jcode/gateway.env` on Linux with
permissions `0600`. Other platforms use their platform config directory.
With `JCODE_HOME` set, the file belongs under `$JCODE_HOME/config/jcode`.

- `context_window` sets the model's context budget.
- `max_output_tokens` sets its generation limit, including after model switches
  and provider forks.
- `reasoning_efforts` declares the available non-disabled effort levels.
  Unsupported levels are rejected rather than silently downgraded.
- `reasoning_required = true` disallows disabling effort for models that require
  reasoning.
- `reasoning_disable_mode = "none-effort"` sends `reasoning.effort = "none"`
  when effort is disabled. Otherwise the disabled reasoning field is omitted.
- `model_catalog = false` keeps the explicit model list. Enable discovery only
  when the endpoint provides a compatible model catalog and you want it used.

Select the profile with `jcode --provider-profile gateway`, or select its models
from `/model`. Named profile credentials remain separate from native OAuth.

## Override native model context windows

Use provider-scoped tables to override native model limits without changing their
credentials or routing:

```toml
[provider.context_windows.claude]
"claude-opus-5-5" = 1000000

[provider.context_windows.openai]
"gpt-6.2-astra" = 922000
```

These are configuration examples, not claims about limits available to every
account. Copy the effective value from your source agent or provider. A raw
catalog cache can differ from the source agent's resolved model budget.
For OMP, inspect `omp models anthropic --json` and
`omp models openai-codex --json`, not just `models.db`.

Native overrides take precedence over refreshed catalog values. Named profiles
keep their own model context windows, so a gateway and native OAuth can use the
same model ID with different limits. Remove an override to return to catalog or
built-in defaults. On Claude models with an opt-in long-context path, a configured
budget above 200,000 tokens also selects the `context-1m` request beta. This does
not enable long context on models that have no supported opt-in path, or change
account entitlements.
