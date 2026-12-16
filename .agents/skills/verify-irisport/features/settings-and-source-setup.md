# Settings and Source Setup

The Settings window manages preferences (theme, 3-language locale, hover display, compact panel, shortcut, autostart, updates), system notification testing, and safe per-source hook installation with Beta tier badges.

## Sub-features

- `SS-01` General tab switches `zh-CN` / `zh-TW` / `en-US`, `system` / `light` / `dark` theme, `quota_hover_mode`, `compact_panel`, `global_shortcut_enabled`, and `autostart`.
- `SS-02` Notifications tab toggles DND / enable / sound / excerpt and provides `发送测试` to trigger an immediate local macOS notification.
- `SS-03` Sources tab lists all 12 sources, tags experimental adapters (`Cursor`, `Windsurf`, `Gemini CLI`, `Copilot`, `OpenCode`, `Pi`) with `Beta`, and offers `一键连接已检测 (N)` when installed unconfigured sources exist.

## How to get to it (user POV)

- Open Settings from the popover footer button (`设置`) or tray right-click menu, then switch between tabs (`role="tab"` for `通用`, `通知`, `来源`).

## Driving it with verify-irisport.sh

Preconditions: `verify-irisport.sh doctor` passes; never point tests at real `$HOME/.cursor` or `$HOME/.gemini` without temp directory isolation.

- **All source installers & preservation tests:**
  `PATH="$HOME/.cargo/bin:$PATH" cargo test --manifest-path src-tauri/Cargo.toml -- hooks_config::tests kimi_code::tests workbuddy::tests antigravity::tests qoder::tests claude::tests cursor::tests windsurf::tests gemini_cli::tests copilot::tests opencode::tests pi::tests sources::tests`
  Observable proof: every installer test verifies idempotent install, preservation of user settings/hooks, invalid-JSON rejection, and clean uninstall (`0 failed`).
- **Frontend TypeScript/Vue compilation & preference bindings:**
  `npm run build && PATH="$HOME/.cargo/bin:$PATH" cargo test --manifest-path src-tauri/Cargo.toml -- commands::tests`
  Observable proof: both build and command helper tests exit `0`.

## Gotchas

- `~/.gemini` already exists when Antigravity is installed; Gemini CLI detection must check `gemini` binary or `~/.gemini/settings.json` file, never `~/.gemini` directory existence.
- Live macOS Notification Center permission prompts and `发送测试` banners require a signed/interactive GUI session; note native banner appearance as GUI-only if not interactively clicked.
