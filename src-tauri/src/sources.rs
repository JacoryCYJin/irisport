#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Codex,
    KimiCode,
    WorkBuddy,
    Antigravity,
    Qoder,
    Claude,
    Cursor,
    Windsurf,
    GeminiCli,
    Copilot,
    OpenCode,
    Pi,
    CommandCode,
    ChatGptWeb,
    Unknown,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadSignal {
    Trusted,
    Inferred,
    Unsupported,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JumpMode {
    DeepLink,
    FocusApp,
    None,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadSyncMode {
    ExternalReceipt,
    ExternalViewTimestamp,
    ObservedUnreadTransition,
    ManualOnly,
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceCapabilities {
    pub has_real_turn_id: bool,
    pub preserve_start_on_running_prompt: bool,
    pub defer_unread_until_external_observed: bool,
    pub jump_mode: JumpMode,
    pub read_sync_mode: ReadSyncMode,
    pub host_process_markers: &'static [&'static str],
}

pub const CODEX: &str = "codex";
pub const KIMI_CODE: &str = "kimi-code";
pub const WORKBUDDY: &str = "workbuddy";
pub const ANTIGRAVITY: &str = "antigravity";
pub const QODER: &str = "qoder";
pub const CLAUDE: &str = "claude";
pub const CURSOR: &str = "cursor";
pub const WINDSURF: &str = "windsurf";
pub const GEMINI_CLI: &str = "gemini-cli";
pub const COPILOT: &str = "copilot";
pub const OPENCODE: &str = "opencode";
pub const PI: &str = "pi";
pub const ALL: [&str; 12] = [
    CODEX,
    KIMI_CODE,
    WORKBUDDY,
    ANTIGRAVITY,
    QODER,
    CLAUDE,
    CURSOR,
    WINDSURF,
    GEMINI_CLI,
    COPILOT,
    OPENCODE,
    PI,
];

const CODEX_MARKERS: [&str; 1] = ["/Applications/ChatGPT.app/"];
const KIMI_MARKERS: [&str; 3] = ["/Applications/Kimi Code.app/", "kimi-code", "/kimi"];
const WORKBUDDY_MARKERS: [&str; 1] = ["/Applications/WorkBuddy.app/"];
const ANTIGRAVITY_MARKERS: [&str; 3] = [
    "/Applications/Antigravity.app/",
    "/.gemini/bin/agy",
    "--app_data_dir=antigravity",
];
const QODER_MARKERS: [&str; 3] = ["/Applications/Qoder CN.app/", "/Applications/Qoder.app/", "qodercli"];
const CLAUDE_MARKERS: [&str; 3] = ["/Applications/Claude.app/", "/claude", "claude-code"];
const CURSOR_MARKERS: [&str; 2] = ["/Applications/Cursor.app/", "cursor-agent"];
const WINDSURF_MARKERS: [&str; 2] = ["/Applications/Windsurf.app/", "windsurf"];
const GEMINI_CLI_MARKERS: [&str; 3] = ["@google/gemini-cli", "/bin/gemini", "gemini-cli"];
const COPILOT_MARKERS: [&str; 3] = ["github-copilot", "/copilot", "copilot-cli"];
const OPENCODE_MARKERS: [&str; 2] = ["/opencode", "opencode "];
const PI_MARKERS: [&str; 2] = ["pi-coding-agent", "/bin/pi"];
const NO_MARKERS: [&str; 0] = [];

pub fn capabilities(source: &str) -> SourceCapabilities {
    match kind(source) {
        SourceKind::Codex => SourceCapabilities {
            has_real_turn_id: true,
            preserve_start_on_running_prompt: false,
            defer_unread_until_external_observed: false,
            jump_mode: JumpMode::DeepLink,
            read_sync_mode: ReadSyncMode::ExternalReceipt,
            host_process_markers: &CODEX_MARKERS,
        },
        SourceKind::KimiCode => SourceCapabilities {
            has_real_turn_id: false,
            preserve_start_on_running_prompt: false,
            defer_unread_until_external_observed: true,
            jump_mode: JumpMode::FocusApp,
            read_sync_mode: ReadSyncMode::ObservedUnreadTransition,
            host_process_markers: &KIMI_MARKERS,
        },
        SourceKind::WorkBuddy => SourceCapabilities {
            has_real_turn_id: false,
            preserve_start_on_running_prompt: false,
            defer_unread_until_external_observed: true,
            jump_mode: JumpMode::FocusApp,
            read_sync_mode: ReadSyncMode::ObservedUnreadTransition,
            host_process_markers: &WORKBUDDY_MARKERS,
        },
        SourceKind::Antigravity => SourceCapabilities {
            has_real_turn_id: false,
            preserve_start_on_running_prompt: true,
            defer_unread_until_external_observed: false,
            jump_mode: JumpMode::FocusApp,
            read_sync_mode: ReadSyncMode::ExternalViewTimestamp,
            host_process_markers: &ANTIGRAVITY_MARKERS,
        },
        SourceKind::Qoder => SourceCapabilities {
            has_real_turn_id: false,
            preserve_start_on_running_prompt: false,
            defer_unread_until_external_observed: true,
            jump_mode: JumpMode::FocusApp,
            read_sync_mode: ReadSyncMode::ObservedUnreadTransition,
            host_process_markers: &QODER_MARKERS,
        },
        SourceKind::Claude => SourceCapabilities {
            has_real_turn_id: false,
            preserve_start_on_running_prompt: false,
            defer_unread_until_external_observed: false,
            jump_mode: JumpMode::FocusApp,
            read_sync_mode: ReadSyncMode::ManualOnly,
            host_process_markers: &CLAUDE_MARKERS,
        },
        SourceKind::Cursor => SourceCapabilities {
            has_real_turn_id: false,
            preserve_start_on_running_prompt: false,
            defer_unread_until_external_observed: false,
            jump_mode: JumpMode::FocusApp,
            read_sync_mode: ReadSyncMode::ManualOnly,
            host_process_markers: &CURSOR_MARKERS,
        },
        SourceKind::Windsurf => SourceCapabilities {
            has_real_turn_id: false,
            preserve_start_on_running_prompt: false,
            defer_unread_until_external_observed: false,
            jump_mode: JumpMode::FocusApp,
            read_sync_mode: ReadSyncMode::ManualOnly,
            host_process_markers: &WINDSURF_MARKERS,
        },
        SourceKind::GeminiCli => SourceCapabilities {
            has_real_turn_id: false,
            preserve_start_on_running_prompt: false,
            defer_unread_until_external_observed: false,
            jump_mode: JumpMode::FocusApp,
            read_sync_mode: ReadSyncMode::ManualOnly,
            host_process_markers: &GEMINI_CLI_MARKERS,
        },
        SourceKind::Copilot => SourceCapabilities {
            has_real_turn_id: false,
            preserve_start_on_running_prompt: false,
            defer_unread_until_external_observed: false,
            jump_mode: JumpMode::FocusApp,
            read_sync_mode: ReadSyncMode::ManualOnly,
            host_process_markers: &COPILOT_MARKERS,
        },
        SourceKind::OpenCode => SourceCapabilities {
            has_real_turn_id: false,
            preserve_start_on_running_prompt: false,
            defer_unread_until_external_observed: false,
            jump_mode: JumpMode::FocusApp,
            read_sync_mode: ReadSyncMode::ManualOnly,
            host_process_markers: &OPENCODE_MARKERS,
        },
        SourceKind::Pi => SourceCapabilities {
            has_real_turn_id: false,
            preserve_start_on_running_prompt: false,
            defer_unread_until_external_observed: false,
            jump_mode: JumpMode::FocusApp,
            read_sync_mode: ReadSyncMode::ManualOnly,
            host_process_markers: &PI_MARKERS,
        },
        SourceKind::CommandCode | SourceKind::ChatGptWeb | SourceKind::Unknown => {
            SourceCapabilities {
                has_real_turn_id: false,
                preserve_start_on_running_prompt: false,
                defer_unread_until_external_observed: false,
                jump_mode: JumpMode::None,
                read_sync_mode: ReadSyncMode::Unsupported,
                host_process_markers: &NO_MARKERS,
            }
        }
    }
}

pub fn brand_color(source: &str) -> &'static str {
    match kind(source) {
        SourceKind::Codex => "#10A37F",
        SourceKind::KimiCode => "#4F7FE8",
        SourceKind::WorkBuddy => "#1EA866",
        SourceKind::Antigravity => "#4B83E8",
        SourceKind::Qoder => "#1DB96A",
        SourceKind::Claude => "#D37A5A",
        SourceKind::Cursor => "#3D6CE8",
        SourceKind::Windsurf => "#09B6A2",
        SourceKind::GeminiCli => "#6750E8",
        SourceKind::Copilot => "#6E40C9",
        SourceKind::OpenCode => "#525866",
        SourceKind::Pi => "#C04A6E",
        _ => "#007AFF",
    }
}

pub fn kind(source: &str) -> SourceKind {
    match source {
        "desktop" | "codex" => SourceKind::Codex,
        KIMI_CODE => SourceKind::KimiCode,
        WORKBUDDY => SourceKind::WorkBuddy,
        ANTIGRAVITY => SourceKind::Antigravity,
        QODER => SourceKind::Qoder,
        CLAUDE => SourceKind::Claude,
        CURSOR => SourceKind::Cursor,
        WINDSURF => SourceKind::Windsurf,
        GEMINI_CLI => SourceKind::GeminiCli,
        COPILOT => SourceKind::Copilot,
        OPENCODE => SourceKind::OpenCode,
        PI => SourceKind::Pi,
        "command-code" => SourceKind::CommandCode,
        "chatgpt-web" => SourceKind::ChatGptWeb,
        _ => SourceKind::Unknown,
    }
}

pub fn canonical(source: &str) -> &str {
    match kind(source) {
        SourceKind::Codex => CODEX,
        SourceKind::KimiCode => KIMI_CODE,
        SourceKind::WorkBuddy => WORKBUDDY,
        SourceKind::Antigravity => ANTIGRAVITY,
        SourceKind::Qoder => QODER,
        SourceKind::Claude => CLAUDE,
        SourceKind::Cursor => CURSOR,
        SourceKind::Windsurf => WINDSURF,
        SourceKind::GeminiCli => GEMINI_CLI,
        SourceKind::Copilot => COPILOT,
        SourceKind::OpenCode => OPENCODE,
        SourceKind::Pi => PI,
        _ => source,
    }
}

pub fn label(source: &str) -> &'static str {
    match kind(source) {
        SourceKind::Codex => "ChatGPT",
        SourceKind::KimiCode => "Kimi Code",
        SourceKind::WorkBuddy => "WorkBuddy",
        SourceKind::Antigravity => "Antigravity",
        SourceKind::Qoder => "Qoder",
        SourceKind::Claude => "Claude",
        SourceKind::Cursor => "Cursor",
        SourceKind::Windsurf => "Windsurf",
        SourceKind::GeminiCli => "Gemini CLI",
        SourceKind::Copilot => "GitHub Copilot",
        SourceKind::OpenCode => "OpenCode",
        SourceKind::Pi => "Pi Agent",
        SourceKind::CommandCode => "Command Code",
        SourceKind::ChatGptWeb => "ChatGPT",
        SourceKind::Unknown => "Unknown",
    }
}

pub fn description(source: &str) -> &'static str {
    match kind(source) {
        SourceKind::Codex => "通过本地 hooks 接收 ChatGPT 桌面端的进行中状态、工作时间和完成结果。",
        SourceKind::KimiCode => "接收 Kimi Code 的任务状态、工作时间和完成结果；在原应用查看后通过真实未读状态清除提醒。",
        SourceKind::WorkBuddy => "接收 WorkBuddy 的任务状态、工作时间和完成结果；在原应用查看后通过真实未读状态清除提醒。",
        SourceKind::Antigravity => "接收 Antigravity 桌面端的任务状态、工作时间和完成结果；在原应用查看后通过真实查看时间清除提醒。",
        SourceKind::Qoder => "接收 Qoder 的任务状态、工作时间和完成结果；在原应用查看后通过真实未读状态清除提醒。",
        SourceKind::Claude => "通过 Claude hooks 接收进行中状态、完成结果、限额失败和会话结束事件。",
        SourceKind::Cursor => "通过 Cursor hooks 接收对话开始、完成、报错与取消事件。",
        SourceKind::Windsurf => "通过 Windsurf Cascade hooks 接收提问开始与回复完成事件。",
        SourceKind::GeminiCli => "通过 Gemini CLI hooks 接收会话进行中与完成事件。",
        SourceKind::Copilot => "通过 GitHub Copilot hooks 接收提问开始、停止与会话结束事件。",
        SourceKind::OpenCode => "通过 OpenCode 本地事件插件接收运行中、空闲完成与错误事件。",
        SourceKind::Pi => "通过 Pi Agent 本地扩展接收轮次开始与结束事件。",
        SourceKind::CommandCode => "Command Code 完成事件仍处于验证阶段。",
        SourceKind::ChatGptWeb => "ChatGPT 网页来源仍处于评估阶段。",
        SourceKind::Unknown => "未知来源。",
    }
}

pub fn read_signal(source: &str) -> ReadSignal {
    match capabilities(source).read_sync_mode {
        ReadSyncMode::ExternalReceipt
        | ReadSyncMode::ExternalViewTimestamp
        | ReadSyncMode::ObservedUnreadTransition => ReadSignal::Trusted,
        ReadSyncMode::ManualOnly => ReadSignal::Inferred,
        ReadSyncMode::Unsupported => ReadSignal::Unsupported,
    }
}

pub fn accepts_events(source: &str) -> bool {
    matches!(
        kind(source),
        SourceKind::Codex
            | SourceKind::KimiCode
            | SourceKind::WorkBuddy
            | SourceKind::Antigravity
            | SourceKind::Qoder
            | SourceKind::Claude
            | SourceKind::Cursor
            | SourceKind::Windsurf
            | SourceKind::GeminiCli
            | SourceKind::Copilot
            | SourceKind::OpenCode
            | SourceKind::Pi
    )
}

pub fn supports_open(source: &str) -> bool {
    matches!(
        capabilities(source).jump_mode,
        JumpMode::DeepLink | JumpMode::FocusApp
    )
}

pub fn is_experimental(source: &str) -> bool {
    matches!(
        kind(source),
        SourceKind::Cursor
            | SourceKind::Windsurf
            | SourceKind::GeminiCli
            | SourceKind::Copilot
            | SourceKind::OpenCode
            | SourceKind::Pi
    )
}

pub fn open_url(source: &str, session_id: &str) -> Option<String> {
    match kind(source) {
        SourceKind::Codex => Some(format!("codex://threads/{}", encode_component(session_id))),
        _ => None,
    }
}

fn encode_component(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        let allowed = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if allowed {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_signals_match_source_capabilities() {
        assert_eq!(read_signal("desktop"), ReadSignal::Trusted);
        assert_eq!(read_signal("kimi-code"), ReadSignal::Trusted);
        assert_eq!(read_signal("workbuddy"), ReadSignal::Trusted);
        assert_eq!(read_signal("antigravity"), ReadSignal::Trusted);
        assert_eq!(read_signal("qoder"), ReadSignal::Trusted);
        assert_eq!(read_signal("command-code"), ReadSignal::Unsupported);
        assert_eq!(read_signal("other"), ReadSignal::Unsupported);
    }

    #[test]
    fn only_supported_sources_accept_events_and_open_results() {
        assert!(accepts_events("desktop"));
        assert!(accepts_events("kimi-code"));
        assert!(accepts_events("workbuddy"));
        assert!(accepts_events("antigravity"));
        assert!(accepts_events("qoder"));
        assert!(!accepts_events("command-code"));
        assert!(supports_open("codex"));
        assert!(supports_open("kimi-code"));
        assert!(supports_open("workbuddy"));
        assert!(supports_open("antigravity"));
        assert!(supports_open("qoder"));
        assert!(supports_open("claude"));
        assert!(!supports_open("command-code"));
    }

    #[test]
    fn codex_has_a_verified_open_target() {
        assert_eq!(
            open_url("desktop", "abc-123"),
            Some("codex://threads/abc-123".to_string())
        );
        assert_eq!(open_url("kimi-code", "abc-123"), None);
        assert_eq!(open_url("workbuddy", "abc-123"), None);
        assert_eq!(open_url("antigravity", "abc-123"), None);
        assert_eq!(open_url("qoder", "abc-123"), None);
        assert_eq!(open_url("command-code", "abc-123"), None);
    }

    #[test]
    fn labels_and_legacy_sources_are_normalized() {
        assert_eq!(label("desktop"), "ChatGPT");
        assert_eq!(canonical("desktop"), "codex");
        assert_eq!(label("kimi-code"), "Kimi Code");
        assert_eq!(label("workbuddy"), "WorkBuddy");
        assert_eq!(label("antigravity"), "Antigravity");
        assert_eq!(label("qoder"), "Qoder");
        assert_eq!(label("command-code"), "Command Code");
        assert_eq!(label("chatgpt-web"), "ChatGPT");
    }

    #[test]
    fn capabilities_capture_orthogonal_source_differences() {
        let codex = capabilities("desktop");
        assert!(codex.has_real_turn_id);
        assert!(!codex.preserve_start_on_running_prompt);
        assert!(!codex.defer_unread_until_external_observed);
        assert_eq!(codex.jump_mode, JumpMode::DeepLink);
        assert_eq!(codex.read_sync_mode, ReadSyncMode::ExternalReceipt);
        assert!(!codex.host_process_markers.is_empty());

        let kimi = capabilities("kimi-code");
        assert!(!kimi.has_real_turn_id);
        assert!(kimi.defer_unread_until_external_observed);
        assert_eq!(kimi.jump_mode, JumpMode::FocusApp);
        assert_eq!(kimi.read_sync_mode, ReadSyncMode::ObservedUnreadTransition);

        let wb = capabilities("workbuddy");
        assert!(!wb.has_real_turn_id);
        assert!(wb.defer_unread_until_external_observed);
        assert_eq!(wb.jump_mode, JumpMode::FocusApp);
        assert_eq!(wb.read_sync_mode, ReadSyncMode::ObservedUnreadTransition);

        let ag = capabilities("antigravity");
        assert!(!ag.has_real_turn_id);
        assert!(ag.preserve_start_on_running_prompt);
        assert!(!ag.defer_unread_until_external_observed);
        assert_eq!(ag.jump_mode, JumpMode::FocusApp);
        assert_eq!(ag.read_sync_mode, ReadSyncMode::ExternalViewTimestamp);
        assert!(ag.host_process_markers.contains(&"/.gemini/bin/agy"));
        assert!(ag
            .host_process_markers
            .contains(&"--app_data_dir=antigravity"));

        let qoder = capabilities("qoder");
        assert!(!qoder.has_real_turn_id);
        assert!(qoder.defer_unread_until_external_observed);
        assert_eq!(qoder.jump_mode, JumpMode::FocusApp);
        assert_eq!(qoder.read_sync_mode, ReadSyncMode::ObservedUnreadTransition);
        assert_eq!(brand_color("qoder"), "#1DB96A");

        let claude = capabilities("claude");
        assert!(!claude.has_real_turn_id);
        assert!(!claude.defer_unread_until_external_observed);
        assert_eq!(claude.jump_mode, JumpMode::FocusApp);
        assert_eq!(claude.read_sync_mode, ReadSyncMode::ManualOnly);
        assert_eq!(read_signal("claude"), ReadSignal::Inferred);
        assert!(accepts_events("claude"));
        assert_eq!(label("claude"), "Claude");
        assert_eq!(brand_color("claude"), "#D37A5A");

        for (id, expected_label, expected_open) in [
            ("cursor", "Cursor", true),
            ("windsurf", "Windsurf", true),
            ("gemini-cli", "Gemini CLI", true),
            ("copilot", "GitHub Copilot", true),
            ("opencode", "OpenCode", true),
            ("pi", "Pi Agent", true),
        ] {
            let caps = capabilities(id);
            assert!(!caps.has_real_turn_id);
            assert_eq!(caps.read_sync_mode, ReadSyncMode::ManualOnly);
            assert_eq!(read_signal(id), ReadSignal::Inferred);
            assert!(accepts_events(id));
            assert_eq!(supports_open(id), expected_open);
            assert_eq!(label(id), expected_label);
            assert!(is_experimental(id));
            assert!(!caps.host_process_markers.is_empty());
        }
        for verified_id in ["codex", "kimi-code", "workbuddy", "antigravity", "qoder", "claude"] {
            assert!(!is_experimental(verified_id));
        }
    }
}
