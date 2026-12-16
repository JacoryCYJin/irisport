# Hook Lifecycle

All 12 AI agent integrations feed Irisport by piping lifecycle JSON payloads into `irisport-hook --source <source>`, returning source-required stdout responses and writing normalized events into `$IRISPORT_HOME/events/inbox/`.

## Sub-features

- `HL-01` Prompt submission / turn start events (`UserPromptSubmit`, `TurnStarted`, `PreInvocation`, `beforeSubmitPrompt`, `pre_user_prompt`, `BeforeAgent`, `userPromptSubmitted`, `session.busy`, `turn_start`) normalize to start/prompt inbox records.
- `HL-02` Completion / failure / cancellation events (`Stop`, `StopFailure`, `AfterAgent`, `agentStop`, `session.idle`, `session.error`, `turn_end`, `SessionEnd`) normalize to terminal inbox records (`Stop`, `StopFailure`, `Interrupt`).
- `HL-03` Protocol stdout contracts: Cursor `beforeSubmitPrompt` prints `{"continue":true}`; Cursor `stop`, Windsurf, Antigravity, and Gemini CLI print `{}`.

## How to get to it (user POV)

- Host IDEs or CLIs (`ChatGPT`, `Kimi Code`, `WorkBuddy`, `Antigravity`, `Qoder`, `Claude`, `Cursor`, `Windsurf`, `Gemini CLI`, `Copilot`, `OpenCode`, `Pi`) invoke `~/.irisport/.../irisport-hook.sh --source <id>` automatically on turn start/stop after being connected in Settings → Sources.

## Driving it with verify-irisport.sh

Preconditions: `verify-irisport.sh doctor` passes (`hook_bin=ok`), and `RUN_ID` is chosen for isolation.

- **Cursor `beforeSubmitPrompt` (must return `{"continue":true}`):**
  `bash .agents/skills/verify-irisport/scripts/verify-irisport.sh drive-hook cursor '{"hook_event_name":"beforeSubmitPrompt","conversation_id":"hl-cur-1","prompt":"check hook","workspace_roots":["/tmp/repo"]}' "$RUN_ID"`
  Observable proof: exit code `0`, stdout is exact `{"continue":true}`, inbox file has `"source":"cursor"` and `"event":"UserPromptSubmit"`.
- **Gemini CLI `BeforeAgent` (must output strict `{}` JSON):**
  `bash .agents/skills/verify-irisport/scripts/verify-irisport.sh drive-hook gemini-cli '{"hook_event_name":"BeforeAgent","session_id":"hl-gem-1","prompt":"check gemini"}' "$RUN_ID"`
  Observable proof: exit code `0`, stdout is exact `{}`, inbox file has `"source":"gemini-cli"` and `"event":"UserPromptSubmit"`.
- **Unit suite across all normalizers:**
  `PATH="$HOME/.cargo/bin:$PATH" cargo test --manifest-path hook/Cargo.toml`
  Observable proof: all hook unit tests pass (`0 failed`).

## Gotchas

- Never run `cargo test` in `hook/` alone and assume the desktop app sees the change; always run `bash scripts/prepare-hook.sh` (or `verify-irisport.sh build`) to update `src-tauri/bin/irisport-hook`.
- Antigravity skips transcripts under `/antigravity-ide/` or `/antigravity-cli/`, and `fullyIdle: false` non-error stops are ignored by design.
- Always run `verify-irisport.sh cleanup "$RUN_ID"` afterward so `/tmp/irisport-verify-$RUN_ID` is deleted while `/tmp/irisport-proof-$RUN_ID` remains.
