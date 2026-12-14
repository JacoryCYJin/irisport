# Irisport

常驻 macOS 菜单栏的 AI 任务状态、额度监控与结果提醒工具。接入 Codex、Kimi Code、WorkBuddy、Antigravity、Qoder 与 Claude，使用官方 hooks 与本机状态记录进行中状态、工作时间、额度状态与完成结果。

本仓库是 `jacory-space` 工作区中的独立子仓库。外层规则见工作区 `AGENTS.md`；本项目规则优先于外层通用规则。

## 范围

- 当前支持 macOS 及 6 个来源：Codex（ChatGPT 桌面端）、Kimi Code、WorkBuddy、Antigravity（桌面端 / VS Code 插件形态）、Qoder（含 Qoder CN）与 Claude（Claude Code CLI / Code 标签页，不含 Claude Desktop 普通 Chat）。ChatGPT 网页、Command Code 仍处于评估阶段。
- 完整对话和回复正文留在原应用。Irisport 只保存会话标识、请求短摘录、更新时间和提醒状态。
- 界面包括菜单栏图标、Popover（顶部额度环 + 任务列表 + 底部设置入口）与设置窗口（通用 / 通知 / 来源，含按需 `+ 添加` 来源列表与跟随系统 / 浅色 / 深色外观切换）。

## 来源适配器

- 新增或修改任何 Agent 来源前，必须先阅读并满足 [agent-adapter-spec.md](docs/agent-adapter-spec.md) 中的正交能力模型与 6 条防挂死边界清单。
- 核心只负责提醒生命周期：会话标识、轮次标识、结果版本、未读/已读、7 天 / 50 条保留、面板和菜单栏。
- 轮次校验、重复开始计时保持、延迟未读与宿主进程探活标记全部由 `src-tauri/src/sources.rs` 的 `SourceCapabilities` 声明驱动；核心 `store.rs` 和前端组件不得按来源名称硬编码分支（例如直接判断 `source == "codex"` 或 `source == "antigravity"`）。
- Codex 的完成、失败和取消必须匹配真实轮次 ID；迟到事件不得结束新任务。Kimi 当前 Hook 不提供可用于此校验的真实轮次 ID，程序生成的时间戳不得拦截其正常结束；Kimi `Notification/task.completed` 只表示后台任务完成，不得改变主对话状态。WorkBuddy 与 Antigravity 没有来源轮次 ID，不能伪造该校验。
- `src-tauri/src/sources.rs` 负责来源显示名、能力声明、已读模式与回跳目标；核心和面板不得直接拼 `codex://` 或读取某个来源的状态库。
- 已读能力分为可信、推断、手动、暂不支持、待定；没有可信信号时不得假装自动已读。
- 当前：Codex 使用可信已读回执与 `codex://` 原会话回跳；Kimi Code、WorkBuddy、Antigravity、Qoder 各自使用可信未读/查看时间同步（含 Antigravity 前台驻留已读边界）；Claude（无桌面未读库）使用 `ManualOnly` 显式清除。无 `DeepLink` 的来源不伪造原会话跳转。
- 所有来源均接入统一宿主进程探活（`process_watchdog`，须覆盖 IDE 插件与国内版进程特征）、新提问清旧未读（`running` 不点亮菜单栏图标）与外部终态补偿，并在面板任务行提供显式人工清除（`×`）作为挂起任务的最后一道兜底。
- 各来源使用官方开始、完成及中断/失败 hooks 展示任务状态；蓝点表示进行中，绿点表示已完成。Codex 额外使用 `PreModelRequest` 与 `PostModelRequest` 补足额度/API 失败没有 `Stop` 的缺口，失败信号经过 5 秒重试宽限才结束任务；Kimi Code 额外只读 `session_index.jsonl` 与对应 `state.json` 的 `lastTurnReason` / `updatedAt`；WorkBuddy 额外只读 `workbuddy.db` 中明确的完成、失败、取消与暂停状态；Antigravity 使用 `~/.gemini/config/hooks.json` 中的 `PreInvocation` 与 `Stop`（过滤子会话，同轮多次 `PreInvocation` 不重置计时，stdout 输出 `{}`）并结合 `conversation_summaries.db`、`annotations/*.pbtxt` 与前台 Bundle ID 补偿状态；Qoder 优先探测 `~/.qoder-cn/settings.json` 与 `com.qodercn.app.stable/main.sqlite`；Claude 管理 `~/.claude/settings.json` 中的 `UserPromptSubmit` / `Stop` / `StopFailure` / `SessionEnd`。
- 每条任务右侧显示工作时间：进行中逐秒增长，完成后固定为本轮总耗时；不显示“工作中”或“总用时”等说明文字。
- 不提供侧边预览，不读取 `wire.jsonl`，不展示或跟踪思考、待办、工具参数及执行结果。
- 进行中任务始终保留在面板；点击或 Codex 回跳都不会收起、完成或已读，完成后才进入对应来源的可信已读流程（用户主动点击行内清除按钮 `×` 除外）。
- Command Code 的完成事件已验证，但已读与回跳未解决；ChatGPT 网页等待官方允许信号。

## 数据与隐私

- 运行时数据统一放在 `~/Library/Application Support/Irisport/`，不写入仓库。
- 生产事件只保存请求短摘录、任务状态和计时；探针只保存事件类型、会话与轮次 ID、时间、来源判定和回跳结果。
- 已读与完成补偿判断只读 Codex 状态库、WorkBuddy 状态库、Kimi Code Local Storage、Qoder `main.sqlite` 与 Antigravity `annotations/<id>.pbtxt` / `conversation_summaries.db` 及 macOS 前台应用 Bundle ID；不读取对话内容、账号凭据或伪造无据额度。
- 新轮提问发出时立刻清空该会话旧未读状态；所有可信自动已读来源均仅在原应用实际查看后（或 Antigravity 宿主在前台且正停留在最新打开对话中时）清除提醒；Irisport 面板打开、聚焦或点击任务行不自动消除未读。
- 已读记录最多保留 7 天或 50 条；未读和进行中的请求不受限制。已消费事件处理完即删除，延迟日志最多 200 行。
- 不保存完整 hook JSON、请求正文、回复正文或 transcript 内容，也不读取 `wire.jsonl`。
- `~/.codex/hooks.json`、`~/.kimi-code/config.toml`、`~/.workbuddy/settings.json`、`~/.gemini/config/hooks.json`、`~/.qoder-cn/settings.json`（或 `~/.qoder/settings.json`）与 `~/.claude/settings.json` 只由用户显式操作安装或撤销；不得覆盖其他配置、注释或 hooks。Kimi Code 配置使用保留格式的 TOML 编辑。
- 来源健康检查只读应用、Hook 配置、执行文件、当前 wrapper 路径和真实事件记录；不得自动写配置或发送测试任务。无活动事件不等于断开；更新 Hook 后必须收到不早于 `hooks_installed_at` 的新事件，才恢复当前配置“已验证”。单个来源配置错误不得阻断其他来源状态。

## 开发

- 项目内开发命令写在 `scripts/dev.sh` 和 README，不依赖外层 `scripts/dev.sh` 登记。
- 构建前端：`npm run build`
- 检查 Rust：`cargo check --manifest-path src-tauri/Cargo.toml`
- 测试 Rust：`cargo test --manifest-path src-tauri/Cargo.toml`
- 测试 hook：`cargo test --manifest-path hook/Cargo.toml`
- 同步 hook 二进制（修改 `hook/` 后必跑）：`bash scripts/prepare-hook.sh`
- 构建 macOS 开发版：`npm run tauri:build`
- 修改 hook 解析、来源判定或提醒状态时，必须补充或更新对应单元测试。

## 视觉与语言

- 使用原生 macOS 菜单栏面板视觉：系统字体、Popover 材质、圆角、系统控件语义与系统强调色。
- 不使用工作区网站的 Personal Operating System 视觉系统，不使用等宽大写品牌标签、编辑式编号或细线档案风格。
- 不使用 emoji 图标；需要图标时使用 SVG 或系统图形。
- 界面默认维护三语：`zh-CN`（简体中文）、`zh-TW`（繁體中文）与 `en-US`（English）；后续所有新增或修改的界面文案、状态标签与通知都必须通过 `src/lib/i18n.ts` 同步补齐三语。

## Git

- 未经明确 Git 口令不提交、不推送、不创建 PR。
- 不提交运行时数据、事件日志、SQLite、构建产物或本地签名材料。
