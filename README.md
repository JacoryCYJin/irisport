# Irisport

**macOS 菜单栏多 AI 编程 Agent 统一任务收件箱与额度状态面板。**

同时开着 ChatGPT / Codex、Antigravity、Claude Code、Kimi Code 等多个 Agent 时，不用来回切窗口盯进度：在菜单栏统一看清谁在运行、谁卡在确认、谁已完成，以及还剩多少可用额度。

`Iris` 来自希腊神话中的传信者伊里斯，`port` 是接收结果与回到原会话的入口。

---

## 核心特性

- **多 Agent 统一收件箱**：提问发出即以蓝点进入面板并实时计时；完成转为绿点固定总耗时；等待审批以橙点提示；失败或中断自动收敛。
- **额度与状态圆环（3/4/5 列自适应）**：
  - 真实额度圆环（5h + 周双弧分段，低于 30% 平滑预警变色，悬停直接展示环内纯数字，可选切换详请浮窗）；
  - 其余无官方余量接口或 BYOK Agent 展示柔和状态圆盘，不伪造额度上限；
  - 支持长按卡片拖拽排序、按来源切换「在面板显示」、以及精简面板模式（仅保留顶部圆环与角标）。
- **三语 & 浅深外观**：内置简体中文、繁體中文、English 切换，以及跟随系统 / 浅色 / 深色模式与全局快捷键 `⌥I`。
- **勾选连接与快速验证**：支持设置页弹窗勾选要连接的已检测应用，以及「发送测试提醒」，10 秒确认系统通知生效。

---

## 支持的 12 家来源

### 已深度验证（6 家）

| 来源 | 任务状态与完成提醒 | 原应用回跳 | 已读自动同步 | 面板展示 |
| --- | --- | --- | --- | --- |
| **ChatGPT / Codex** | 官方 Hooks + 模型失败补偿 | `codex://` 原会话直达 | 可信已读回执 | 5h + 周双弧额度环 |
| **Antigravity** | 官方 Hooks + 进程与日志补偿 | 聚焦宿主应用 | 原应用查看时间 + 前台边界 | 5h + 周双弧额度环 |
| **Kimi Code** | 官方 Hooks + `state.json` 补偿 | 聚焦应用 | 可信未读→已读转换 | 柔和状态圆盘 |
| **WorkBuddy** | 官方 Hooks + `workbuddy.db` 补偿 | 聚焦应用 | 可信未读→已读转换 | 柔和状态圆盘（含消耗统计） |
| **Qoder / Qoder CN** | 官方 Hooks + `main.sqlite` 补偿 | 聚焦应用 | 可信未读→已读转换 | 柔和状态圆盘 |
| **Claude (Code CLI)** | 官方 Hooks（含等待确认 `Waiting`） | 聚焦应用 | 面板手动清除 | 柔和状态圆盘 |

### 实验性接入 · Beta（6 家）

> 以下来源已完成 Hook / 事件插件协议对接与单元测试；其中 **OpenCode** 已在本机完成真实事件实测，其余 5 家待对应宿主环境真实运行回归，欢迎测试反馈：

| 来源 | 接入协议 | 回跳与已读 | 验证状态 |
| --- | --- | --- | --- |
| **OpenCode** `Beta` | `~/.config/opencode/plugins/irisport.js` | 聚焦终端宿主 / 点击回跳或手动清除 | 已实测真实事件 |
| **Cursor** `Beta` | `~/.cursor/hooks.json` | 聚焦应用 / 点击回跳或手动清除 | 协议已接入（待实测） |
| **Windsurf** `Beta` | `~/.codeium/windsurf/hooks.json` | 聚焦应用 / 点击回跳或手动清除 | 协议已接入（待实测） |
| **Gemini CLI** `Beta` | `~/.gemini/settings.json` | 聚焦终端宿主 / 点击回跳或手动清除 | 协议已接入（待实测） |
| **GitHub Copilot** `Beta` | `~/.copilot/hooks/irisport.json` | 聚焦终端宿主 / 点击回跳或手动清除 | 协议已接入（待实测） |
| **Pi Agent** `Beta` | `~/.pi/agent/settings.json` + 本地转发扩展 | 聚焦终端宿主 / 点击回跳或手动清除 | 协议已接入（待实测） |

---

## 隐私与本地配置边界

- **100% 本地运行**：仅版本检查时会请求 GitHub Releases API，不上传任何代码、会话或状态数据。
- **不读对话正文与凭据**：Irisport 只记录会话标识、问题短摘录、起止时间与提醒状态；绝不读取完整聊天记录、`wire.jsonl` 或用户 API Key（包括 Pi / OpenCode 的 `auth.json`）。
- **安全可逆的 Hook 写入**：所有配置均只在用户点击「连接」后才会写入，写入前自动备份原文件，仅增删带有 `irisport-hook.sh` 标识的条目，不覆盖你原有的其他 hooks 与注释。
- **本地数据目录**：统一保存在 `~/Library/Application Support/Irisport/`（`events/inbox/` 消费即删，已读记录保留最多 7 天或 50 条）。

---

## 安装与未签名说明

- **系统要求**：macOS 13.0+，当前预构建安装包面向 **Apple Silicon (arm64)**。
- **Homebrew 安装（推荐）**：

```bash
brew install --cask irisport/tap/irisport
```

- **手动安装**：从 [Releases](https://github.com/JacoryCYJin/irisport/releases) 下载 `.dmg` 后打开，将 `Irisport.app` 拖入 `/Applications`。
- **首次打开提示处理**：目前安装包尚未进行 Apple 开发者签名公证。如果拖入 `/Applications` 后 macOS 提示“已损坏”或“无法验证开发者”，在终端执行一次即可正常打开：

```bash
xattr -cr /Applications/Irisport.app
```

---

## 本地开发与验证

```bash
# 安装依赖与同步 hook 二进制
npm install
bash scripts/prepare-hook.sh

# 前端构建
npm run build

# 单元测试（主工程 + hook）
cargo test --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path hook/Cargo.toml

# 构建可打开的 macOS 开发版
npm run tauri:build
open src-tauri/target/release/bundle/macos/Irisport.app
```

---

## 许可

[MITNC-1.0](LICENSE)
