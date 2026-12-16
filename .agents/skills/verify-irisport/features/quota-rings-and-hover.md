# Quota Rings and Hover

Enabled sources render in a 4-column top strip showing either dual-window/single-window quota arcs with low-quota warning interpolation or soft status-only discs, with in-ring numeric hover by default.

## Sub-features

- `QR-01` Dual-ring (`5h` top short arc + weekly main arc) for Codex and Antigravity; monochrome status discs (`usage_counter`) for status-only and BYOK agents without fabricated limits.
- `QR-02` Smooth amber-to-red (`<= 30%`) color interpolation and calm tip breathing animation when a source has a `running` session.
- `QR-03` Hover display mode: default `inline` cross-fades the center glyph into pure numbers (small `5h` above, large weekly below, no `%` sign); `popover` shows detail card without Antigravity `Claude & GPT` extra groups.

## How to get to it (user POV)

- Open the Irisport popover and hover or focus (`tabindex="0"`) any agent icon in `.quota-strip` (`aria-label="模型额度状态"`).
- Toggle `悬停展示` (`环内百分比` / `详情浮窗`) and `精简面板` under Settings → General (`通用`).

## Driving it with verify-irisport.sh

Preconditions: `verify-irisport.sh doctor` passes and Vite/Cargo toolchains are available.

- **Quota JSON/SQLite/rollout parsing tests:**
  `PATH="$HOME/.cargo/bin:$PATH" cargo test --manifest-path src-tauri/Cargo.toml -- quota::tests`
  Observable proof: `codex_rollout_parses_dual_ring_remaining_percent`, `antigravity_usage_json_parses_gemini_dual_ring_and_extra_group`, and `workbuddy_usage_summarizes_tokens_and_credits` pass.
- **Frontend template & asset bundle verification:**
  `npm run build`
  Observable proof: Vite transforms all 53 modules (`QuotaStrip.vue`, `QuotaGlyph.vue`, `SourceIcon.vue`, source PNG assets) with exit code `0`.

## Gotchas

- Hover transitions, spacing between dual numbers, and `prefers-color-scheme` dark/light vibrancy cannot be proved by `npm run build` alone; inspect visually in the running app when changing CSS or SVG geometry.
- Clear hover state on `panel-closed` / `panel-opened` via `resetHover()` to prevent stale tooltips on reopen.
