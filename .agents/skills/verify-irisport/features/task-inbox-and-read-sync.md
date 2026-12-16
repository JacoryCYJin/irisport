# Task Inbox and Read Sync

Irisport keeps running tasks visible without lighting the tray, highlights waiting/completed tasks, reconciles unread state strictly from trusted host signals, and provides per-row manual dismiss as an anti-stuck escape hatch.

## Sub-features

- `TI-01` Starting a new turn clears stale unread markers on the same session and keeps `running` sessions unlit in tray count.
- `TI-02` Completion transitions (`Stop`), approval waits (`Waiting`), delayed model failure finalization (5s grace), and host process crash convergence (`process_watchdog`).
- `TI-03` Source-specific read sync (`ExternalReceipt`, `ExternalViewTimestamp` + foreground host check, `ObservedUnreadTransition`, `ManualOnly`) plus explicit row dismiss (`dismiss_session`).

## How to get to it (user POV)

- Click the Irisport icon in the macOS menu bar or press `⌥I` to open the popover panel (`aria-label="Agent 任务与待查看结果"`).
- Click a `DeepLink` or `FocusApp` row to jump back to the host app; hover a row and click `×` (`aria-label` from `dismiss_one`) to dismiss manually.

## Driving it with verify-irisport.sh

Preconditions: `verify-irisport.sh doctor` passes and `cargo` is on `PATH`.

- **Core SQLite state machine & read-sync transitions:**
  `PATH="$HOME/.cargo/bin:$PATH" cargo test --manifest-path src-tauri/Cargo.toml -- store::tests`
  Observable proof: all `store::tests` cases pass (prompt clears old unread, duplicate stop ignored, delayed failure grace, manual dismiss).
- **External reconcilers & process watchdog:**
  `PATH="$HOME/.cargo/bin:$PATH" cargo test --manifest-path src-tauri/Cargo.toml -- _state::tests process_watchdog::tests`
  Observable proof: `antigravity_state`, `codex_state`, `kimi_code_state`, `qoder_state`, `workbuddy_state`, and `process_watchdog` suites pass (`0 failed`).

## Gotchas

- `store.rs` ignores unknown event strings; lifecycle ends like `SessionEnd` MUST be normalized to `Interrupt` in `hook/src/main.rs`.
- Live desktop click/jump behavior (`open_session` opening external macOS apps) is only verified when interacting with a running desktop instance; do not claim `open_session` GUI focus succeeded solely from unit tests.
