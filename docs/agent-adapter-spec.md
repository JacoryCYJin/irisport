# Irisport 多 Agent 来源接入规范（Agent Adapter Spec）

本文档是 Irisport 接入或修改任意 AI Agent 来源的唯一架构契约。所有来源适配器（Codex、Kimi Code、WorkBuddy、Antigravity、Qoder、Claude 以及后续新增的 Cursor、Gemini CLI 等）都必须通过能力声明与防挂死边界清单接入核心，不允许在核心状态机或前端组件中硬编码来源名称。

---

## 1. 正交能力模型（`SourceCapabilities`）

Irisport 不再把来源简单二分为“可回跳 / 不可回跳”，而是在 `src-tauri/src/sources.rs` 中为每个来源声明三组正交能力：

### 1.1 回跳能力（`JumpMode`）
- `DeepLink`：原应用提供可打开具体会话的 URI Scheme（如 `codex://threads/<id>`）。面板行可点击回跳；通知点击优先尝试回跳，失败时唤起面板。
- `FocusApp`：原应用无法按会话 ID 定位，但支持通过 App 唤醒（如 `open -a <App>`）或聚焦终端/窗口。
- `None`：不提供原会话回跳（如 Kimi Code、WorkBuddy、Antigravity 或无统一窗口句柄的 CLI 工具）。面板行不触发跳转，通知点击改为打开 Irisport 面板。

### 1.2 已读同步模式（`ReadSyncMode`）
- `ExternalReceipt`：原应用数据库提供真实已读回执（如 Codex `thread_read_receipts.first_unread_turn IS NULL`）。
- `ExternalViewTimestamp`：原应用记录用户最后查看时间（如 Antigravity `annotations/<id>.pbtxt` 的 `last_user_view_time >= last_result_at`）。
- `ObservedUnreadTransition`：原应用仅提供布尔未读标记（如 Kimi Code LevelDB、WorkBuddy SQLite）。必须先观察到“未读”，再观察到“已读”，才清除提醒；默认已读状态不得自动消除提醒。
- `ManualOnly`：适用于无桌面未读库的 CLI / 无外部已读信号的来源（如 Claude Code CLI、Gemini CLI）。完成后保持未读展示，允许用户在面板中显式点击清除。
- `Unsupported`：尚未打通可信已读信号且不接收生产事件（如暂处于验证/待定阶段的来源）。

### 1.3 生命周期与探活标记
- `has_real_turn_id: bool`：来源 Hook 是否提供可跨开始/结束匹配的真实轮次 ID。为 `true` 时，核心严格校验 `active_turn_id == turn_id` 防迟到覆盖；为 `false` 时，核心允许同会话的任意 `Stop` / `Interrupt` / `StopFailure` 结束当前运行轮次（不可用程序生成的时间戳伪造拦截）。
- `preserve_start_on_running_prompt: bool`：同一轮运行期内是否会多次触发开始 Hook（如 Antigravity 的 `PreInvocation`）。为 `true` 时，运行中再次收到开始事件保留首次 `last_prompt_at` 不重置计时。
- `defer_unread_until_external_observed: bool`：是否延迟到外部状态库明确观测到未读后才把面板项标记为 `unread = 1`（适用于 `ObservedUnreadTransition` 来源，避免在原应用当前聚焦会话里误弹未读）。
- `host_process_markers: &'static [&'static str]`：用于在 `process_watchdog` 中识别宿主应用/进程是否存活的命令行子串集合；为空数组时跳过进程探活。

---

## 2. 强制 6 条防挂死边界清单（Boundary Checklist）

任何来源在接入或修改时，都必须逐项落实以下 6 条边界；若某条因原应用限制无法从外部库补偿，必须明确说明并由核心通用兜底机制（进程探活 + 人工清除）兜住：

1. **启动幂等、计时保持与旧未读清零**
   - `hook/src/main.rs` 标准化开始事件；同轮多次触发（如 `PreInvocation`）须按 `preserve_start_on_running_prompt` 保留初始 `last_prompt_at`。
   - 有 `has_real_turn_id` 的来源必须带真实 `turn_id`，防止上一轮迟到事件覆盖新轮次。
   - **新提问清旧未读 & 进行中绝不亮灯**：同一会话再次收到开始事件时，`store.rs` 必须立刻置 `unread = 0, opened_at = NULL`，且 `count_unread()` 与面板未读查询必须排除 `state = 'running'`，保证任务进行中菜单栏图标保持暗色，仅在真正完成后才亮灯。
2. **正常完成与漏 `Stop` 外部补偿**
   - 主路径由 Hook 的 `Stop` / `AfterAgent` 触发。
   - 若原应用有本地状态库（SQLite / JSON / LevelDB），对应的 `*_state.rs` 轮询器应在超过宽限后识别外部明确的完成状态并调用 `store.complete_running_session_from_external`。
3. **额度耗尽 / API 失败 / 断网收敛**
   - 优先接入官方失败 Hook（如 `StopFailure`、`PostModelRequest(status=failed/cancelled)`、`Stop` 的错误终止原因）。
   - 对只发请求错误而不发 `Stop` 的来源，通过 `PreModelRequest` + `ModelRequestFailed` 写入 `model_failure_pending:{source}:{session_id}`，经过 5 秒重试宽限由核心 `finalize_model_failures` 自动结束为 `failed`；若 5 秒内发生重试（`PreModelRequest`）或正常 `Stop`，则取消该待决失败。
   - 外部状态补偿器须同步识别明确错误态（如 `ERROR`、`FAILED`），防止异常断连后永久 `running`。
4. **手动暂停 / 取消 / 等待审批**
   - 取消事件（`Interrupt`、`USER_CANCELED`、`aborted`）统一映射为 `Interrupt` 结束运行态。
   - 外部状态补偿器须识别外部取消、错误或明确暂停态（如 `killed=1`、`cancelled`、`paused`、`aborted`、`error`、`failed`）并在宽限后收敛。
   - 对非终态的中间停顿（如等待审批 / `fullyIdle=false`），不得放行错误 `Stop` 假装已完成，同时允许用户通过第 6 条人工兜底解除挂起。
5. **宿主进程崩溃 / 强退探活（`process_watchdog.rs`）**
   - 当存在 `running` 会话时，`process_watchdog` 每 5 秒读取一次 `/bin/ps` 命令行列表。
   - 若任务已处于 `running` 超过 `HOST_DEAD_GRACE_MS`（15 秒），且 `capabilities.host_process_markers` 非空但在当前进程列表中均未命中，自动调用 `store.mark_interrupted_session` 将挂起任务收敛为 `interrupted`。
   - **实测覆盖非 `.app` 形态与多版本路径**：填写 `host_process_markers` 前必须通过 `ps -ww -axo command` 实测真实运行形态，必须覆盖 IDE 插件/守护进程（例如 VS Code 中的 Antigravity 实际运行 `/.gemini/bin/agy --hub ... --app_data_dir=antigravity`，而非 `/Applications/Antigravity.app/`）及国内版/多版本路径（如 `/Applications/Qoder CN.app/`、`qodercli`），避免 15 秒后误杀并导致计时反复重置。
6. **已读清理、前台驻留边界与人工兜底（Escape Hatch）**
   - 自动已读严格遵从各来源的 `ReadSyncMode`；打开面板或点击回跳均不得绕过可信已读规则。
   - **前台驻留已读边界**：对于仅在切换会话时刷新查看时间戳的来源（如 Antigravity 的 `last_user_view_time`），用户一直停留在当前对话中看回复完成（或切回该宿主窗口时当前打开的仍是该会话）可能不会写入新的查看时间戳；须结合「宿主应用处于 macOS 前台（如 `NSWorkspace.frontmostApplication` 匹配宿主 Bundle ID）」与「该会话是最近一次打开的会话」判定已读，同时避免误清后台其他未打开会话的提醒。
   - 作为最后一道防挂死安全阀，面板每一条任务行都保留显式的单条清除入口（悬停/聚焦显示 `×` 按钮，调用 `dismiss_session`）：
     - 若任务仍处于 `running`，标记为 `interrupted`、`unread = 0`，并清理待决模型失败标记；
     - 若任务已完成且 `unread = 1`，执行已读清理并记录 `handled_turns`，避免旧 Hook 事件反复复活。

---

## 3. 新增 Agent 来源标准接入步骤

以接入 `Claude Code`、`Cursor`、`Gemini CLI` 等新来源为例，按以下顺序实施：

1. **定义能力声明（`src-tauri/src/sources.rs`）**
   - 在 `SourceKind`、`ALL`、常量标识、`label`、`description` 中登记新来源。
   - 在 `capabilities()` 中显式填写 `JumpMode`、`ReadSyncMode`、`has_real_turn_id`、`preserve_start_on_running_prompt`、`defer_unread_until_external_observed` 与 `host_process_markers`。
   - 如支持 `DeepLink`，在 `open_url()` 中实现编码后的跳转 URL。
2. **标准化 Hook 入口（`hook/src/main.rs`）**
   - 接入前先核对官方 Hook 实际生效端与限制，区分官方 CLI / Code 标签与普通聊天窗（例如 `~/.claude/settings.json` 仅对 Claude Code CLI / Code 标签页生效，不对 Claude Desktop 普通 Chat 生效）。
   - 在 `SourceArg` 增加 `--source <name>` 分支。
   - 实现 `normalize_<source>_event`，提取标准字段：`event`（`UserPromptSubmit` / `Stop` / `StopFailure` / `Interrupt` / `PreModelRequest` / `ModelRequestFailed`）、`session_id`、`turn_id`、`prompt` 摘录、`cwd`、`client_type`。
   - 过滤子 Agent / 后台任务或非目标端事件（如区分桌面端与 CLI/IDE）。
   - 如原应用要求特定 stdout（如 `{}`），在 `hook/src/main.rs` 的 `run()` 中统一处理。
   - **同步二进制**：修改 `hook/src/main.rs` 后必须执行 `bash scripts/prepare-hook.sh` 重建 `src-tauri/bin/irisport-hook`；仅跑 `cargo test` 不会更新桌面端打包拷贝的运行期 Hook 二进制。
3. **安全配置安装器（`src-tauri/src/<source>.rs` + `paths.rs` + `commands.rs`）**
   - 读取原应用配置路径与数据库路径（支持环境变量覆写如 `*_HOME`），必须优先探测本机真实存在的国内版/多版本目录（如 Qoder CN 实际使用 `~/.qoder-cn/settings.json` 与 `com.qodercn.app.stable/main.sqlite`），不要写死单一国际版路径。
   - 修改前先备份原文件；仅增删带 `irisport-hook.sh` 标识的规则，保留用户现有配置、注释和其他 hooks；用临时文件 + 原子 rename 写入并保留文件权限。
   - 在 `commands.rs` 的 `install_source`、`uninstall_source`、`disable_source`、`refresh_hook_binary`、`current_configured_sources`、`build_status`、`open_source`、`reveal_path` 中接线。
4. **外部状态补偿器（可选：`src-tauri/src/<source>_state.rs`）**
   - 若原应用有本地状态库/文件，按 6 条边界清单实现只读轮询补偿（完成、取消、错误、已读信号）。
   - 在 `src-tauri/src/main.rs` 启动对应后台线程。
5. **前端资源与设置页接线（`src/`）**
   - 在 `src/components/SourceIcon.vue` 增加来源图标（SVG 或 PNG 资源，禁用 emoji）。
   - `SessionRow.vue` 与 `App.vue` 通过 `session.supports_open` 与 `session.can_dismiss` 驱动行为，不再按来源名写分支。
   - 如设置页需要安装引导文案或“在 Finder 中显示”路径，同步补全 `Settings.vue` 与 `api.ts`。
6. **补齐单元测试并执行全量验证**
   - `hook/src/main.rs`：正常开始/结束、失败/取消映射、子会话或无效字段过滤。
   - `src-tauri/src/sources.rs`：能力声明、回跳支持、已读信号校验。
   - `src-tauri/src/<source>.rs`：幂等安装、保留已有配置、精准卸载、非法配置拒改。
   - `src-tauri/src/<source>_state.rs`（若有）：漏 `Stop` 补偿、错误/取消/暂停态收敛、已读转换。
   - 运行验证：
     ```bash
     bash scripts/prepare-hook.sh
     cargo test --manifest-path src-tauri/Cargo.toml
     cargo test --manifest-path hook/Cargo.toml
     npm run build
     ```

---

## 4. 额度与视觉接入规范

1. **真实额度数据边界（`src-tauri/src/quota.rs`）**
   - 额度圆环只消费官方 CLI（如 Antigravity `agy usage --json`）或可信本机消费记录（如 Codex `rollout-*.jsonl` 的 `rate_limits`），严禁为仅计次/计积分且无真实剩余余额的来源（如 WorkBuddy、Qoder）伪造额度上限；不显示无法核实的数据。
2. **官方透明图标与中心剪影（`src/assets/sources/` & `src/assets/glyphs/`）**
   - 所有来源图标与圆环中心剪影必须从官方 `.app` 资源或官方文档图标提取透明无底 PNG（剥离黑/白圆角背景框与角标，留对称内边距），严禁手画品牌 SVG 或保留底框造成视觉不统一。
   - 圆环中心使用 CSS `mask-image` 渲染单色剪影以自动适配浅色与深色玻璃底。
3. **低额度预警配色与浅深主题对比度（`QuotaStrip.vue` & `styles.css`）**
   - 单粗环（`54×54`，`4.6px` 线宽）分单环与上下分段（顶部 `5h` 短弧 + 底部 `周` 主弧，统一左空右亮方向）。
   - 颜色语义：`> 30%` 保持品牌色；`≤ 30%` 按 `30% → 0%` 用 `color-mix` 连续插值从琥珀黄（`--ring-warn`）平滑过渡到警戒红（`--ring-crit`），禁止在空间渐变上直混红绿/红蓝导致发灰发泥；未亮轨道始终保留原品牌色以维持厂商识别。
   - 浅色、深色两套色板均须通过 WCAG ≥ 3:1 非文本边界对比度检查（正文 ≥ 4.5:1），并同步支持设置页「跟随系统 / 浅色 / 深色」实时切换。
