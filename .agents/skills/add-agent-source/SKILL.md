---
name: add-agent-source
description: Guide for adding or updating an AI agent source adapter in Irisport. Use when integrating Claude Code, Cursor, Gemini CLI, or updating hook normalization, state reconciliation, and stuck-task boundaries.
---

# Add or Update an Agent Source in Irisport

Before writing code, read the single source of truth:
- `docs/agent-adapter-spec.md`
- `AGENTS.md`

## Implementation Checklist

1. **Declare orthogonal capabilities** in `src-tauri/src/sources.rs`:
   - `JumpMode` (`DeepLink` | `FocusApp` | `None`)
   - `ReadSyncMode` (`ExternalReceipt` | `ExternalViewTimestamp` | `ObservedUnreadTransition` | `ManualOnly` | `Unsupported`)
   - Lifecycle & watchdog flags (`has_real_turn_id`, `preserve_start_on_running_prompt`, `defer_unread_until_external_observed`)
   - Verify `host_process_markers` against real `ps -ww -axo command` output (include IDE plugin hosts, daemons, CLI binaries, and CN/regional variants such as `/.gemini/bin/agy`, `--app_data_dir=antigravity`, `/Applications/Qoder CN.app/`).
2. **Verify all 6 anti-stuck & unread boundaries** in `docs/agent-adapter-spec.md`:
   - Start idempotency / real `turn_id` handling; new prompts on an existing session must clear `unread = 0, opened_at = NULL`, and `count_unread()` must exclude `state = 'running'` so running tasks never light up the tray icon
   - Completion + missed-`Stop` external reconciliation
   - Quota / API / network failure convergence (`StopFailure` or `ModelRequestFailed` + grace)
   - Cancel / pause / waiting-input state handling
   - Host process crash watchdog (`host_process_markers`)
   - Foreground-open read boundary (combine frontmost host bundle ID + latest viewed session when external timestamps don't refresh on already-open chats), read-sync compliance, and UI dismiss escape hatch (`can_dismiss`)
3. **Wire hook normalizer & safe config installer**:
   - Confirm which client surface actually fires official hooks (e.g., Claude Code CLI / Code tab vs Claude Desktop regular chat) and document any unsupported surface
   - `hook/src/main.rs` (`SourceArg`, `normalize_*_event`, filter child/non-target sessions)
   - `src-tauri/src/<source>.rs` (backup before write, preserve unrelated config/comments, atomic rename)
   - `src-tauri/src/paths.rs` (probe CN/regional and multi-edition config & DB directories such as `~/.qoder-cn` and `com.qodercn.app.stable` before falling back)
   - `src-tauri/src/commands.rs`, `src-tauri/src/main.rs`
4. **Update frontend assets & quota rules via capability flags**:
   - Extract transparent no-box PNG icons from official app assets into `src/assets/sources/` (and monochrome silhouettes in `src/assets/glyphs/` if quota rings apply); never hand-draw brand SVGs or keep black/white card boxes
   - Register icon in `src/components/SourceIcon.vue`, `revealTarget` in `Settings.vue`, and `--ring-*` CSS variables in `src/styles.css` (passing WCAG ≥ 3:1 in both light and dark modes)
   - Keep `SessionRow.vue` and `App.vue` driven by `supports_open` / `can_dismiss` (do not hardcode source names)
5. **Verify**:
   - Run `bash scripts/prepare-hook.sh` whenever `hook/src/main.rs` changed so `src-tauri/bin/irisport-hook` is rebuilt
   - Add unit tests in `hook/src/main.rs`, `sources.rs`, `<source>.rs`, and `<source>_state.rs`
   - Run `cargo test --manifest-path src-tauri/Cargo.toml`
   - Run `cargo test --manifest-path hook/Cargo.toml`
   - Run `npm run build`
