---
name: verify-irisport
description: "Project-local verification harness for Irisport (macOS Tauri v2 menu bar task inbox, irisport-hook CLI, SQLite state machine, and Vue 3 popover/settings UI). Use whenever verifying hook protocols, session lifecycle, quota rings, or Settings changes after code edits."
---

# Verify Irisport

Scripted verification guide for driving Irisport safely in an isolated sandbox without corrupting the user's running instance or `~/Library/Application Support/Irisport/`.

## Launch

- **Rebuild binaries and run unit suites:**
  `bash .agents/skills/verify-irisport/scripts/verify-irisport.sh build`
  This executes `bash scripts/prepare-hook.sh` (producing `src-tauri/bin/irisport-hook`), `cargo test --manifest-path hook/Cargo.toml`, `cargo test --manifest-path src-tauri/Cargo.toml`, and `npm run build`.
- **Single-instance & port rule (critical):**
  Irisport registers `tauri_plugin_single_instance` and Vite binds `127.0.0.1:1438` with `--strictPort`. **Do not** launch a second Tauri GUI if `bash scripts/dev.sh status` reports an active instance, and **never** alter `~/Library/Application Support/Irisport/` or `~/.codex` / `~/.cursor` / `~/.gemini` configs during verification.
- **State isolation:**
  Always isolate CLI/installer verification with `IRISPORT_HOME=/tmp/irisport-verify-<run-id>` (and source overrides `CODEX_HOME`, `KIMI_CODE_HOME`, `WORKBUDDY_HOME`, `ANTIGRAVITY_HOME`, `ANTIGRAVITY_CONFIG_HOME`, `QODER_HOME`, `CLAUDE_HOME`, `CURSOR_HOME`, `WINDSURF_HOME`, `GEMINI_CLI_HOME`, `COPILOT_HOME`, `OPENCODE_HOME`, `PI_CODING_AGENT_DIR` when testing installers).
- **GUI dev instance (only when `bash scripts/dev.sh status` says `未运行`):**
  `bash scripts/dev.sh start` — ready when `.dev/logs/dev.log` shows Vite listening on `http://127.0.0.1:1438` and Tauri compiled cleanly.

## Doctor

Run before any verification step:

```bash
bash .agents/skills/verify-irisport/scripts/verify-irisport.sh doctor
```

Passes only when `src-tauri/bin/irisport-hook` exists and is executable, `cargo`/`node`/`npm` are available, and `git_head` + `dev_status` are printed. If `hook_bin` fails, run `bash scripts/prepare-hook.sh` first.

## Drive

Read [`features/README.md`](./features/README.md) first, then pick the matching recipe under [`features/`](./features/):

- **Hook normalization & protocol stdout:**
  Drive the compiled `src-tauri/bin/irisport-hook` binary via `verify-irisport.sh drive-hook <source> <payload-json> [run-id]`.
- **Session lifecycle, read-sync & watchdog state machine:**
  Drive via Rust unit suites (`cargo test --manifest-path src-tauri/Cargo.toml -- store::`) and installer isolation tests (`cursor::`, `gemini_cli::`, etc.).
- **Frontend UI & ARIA contracts:**
  Build (`npm run build`) and inspect stable ARIA attributes in Vue templates:
  - Panel quota strip: `aria-label` from `quota_aria_label` (`模型额度状态`), `tabindex="0"` items with `:aria-label="item.label"`, `.quota-center-metrics` in-ring numbers.
  - Panel task list: `aria-label` from `panel_aria_list`, per-row dismiss buttons, footer `设置` button.
  - Settings window tabs: `role="tablist"` / `role="tabpanel"` (`通用`, `通知`, `来源`), batch action button `.sources-toolbar button.primary`, notification test button in `.settings-section`.

## Evidence

- Every `drive-hook` run writes proof artifacts to `/tmp/irisport-proof-<run-id>/`:
  - `<source>-result.txt` containing timestamp, exact command, stdin payload, `exit_code`, `stdout`, `stderr`, `inbox_count`, and full inbox JSON lines.
  - Copies of every generated `$IRISPORT_HOME/events/inbox/*.json` file.
- **Proof standards:**
  - Verify the real CLI/store/UI path, not internal mocks where production logic can run.
  - Record both the action (command + payload) and side effects (exit code + stdout + written inbox JSON).
  - Never report a skipped UI/native-notification step as passed via CLI tests; mark unverified UI steps explicitly if no desktop GUI session was driven.

## Cleanup

Tear down only the scratch sandbox after verification (never kill user processes by name, and **never** delete `/tmp/irisport-proof-<run-id>/`):

```bash
bash .agents/skills/verify-irisport/scripts/verify-irisport.sh cleanup <run-id>
```

Confirm after cleanup that `/tmp/irisport-verify-<run-id>` is gone and `/tmp/irisport-proof-<run-id>/` still holds the proof files.

## Helpers

`bash .agents/skills/verify-irisport/scripts/verify-irisport.sh` subcommands:

- `doctor` — read-only environment, binary, git commit, and dev-instance check.
- `build` — runs `prepare-hook.sh`, `hook` tests, `src-tauri` tests, and `npm run build`.
- `drive-hook <source> <payload-json> [run-id]` — runs `irisport-hook` in isolated `/tmp/irisport-verify-<run-id>` and saves transcripts + inbox JSON to `/tmp/irisport-proof-<run-id>/`.
- `cleanup <run-id>` — removes `/tmp/irisport-verify-<run-id>` while preserving `/tmp/irisport-proof-<run-id>/`.
