import { invoke } from "@tauri-apps/api/core";

export interface SessionView {
  session_id: string;
  source: string;
  source_label: string;
  session_title: string | null;
  prompt_excerpt: string | null;
  last_prompt_at: number | null;
  last_result_at: number | null;
  result_seq: number;
  unread: boolean;
  pending: boolean;
  supports_open: boolean;
  can_dismiss: boolean;
  state: "running" | "waiting" | "completed" | "failed" | "interrupted";
  updated_at: number;
}

export interface SourceStatus {
  source: string;
  label: string;
  description: string;
  brand_color: string;
  enabled: boolean;
  installed: boolean;
  configured: boolean;
  update_available: boolean;
  access_verified: boolean;
  verified_current: boolean;
  runtime_ready: boolean;
  issue: string | null;
  checked_at: number;
  supports_completion: boolean;
  supports_open: boolean;
  supports_auto_read: boolean;
  experimental: boolean;
  visible_in_panel: boolean;
  last_event_at: number | null;
  rejected_count: number;
  config_path: string;
}

export interface AppStatus {
  sources: SourceStatus[];
  data_path: string;
  version: string;
}

export type BooleanPreferenceKey =
  | "show_unread_count"
  | "notifications_enabled"
  | "notification_sound"
  | "show_excerpt_in_notification"
  | "compact_panel"
  | "global_shortcut_enabled"
  | "dnd_enabled";

export type ThemeMode = "system" | "light" | "dark";
export type Locale = "zh-CN" | "zh-TW" | "en-US";
export type QuotaHoverMode = "inline" | "popover";
export type QuotaColumns = 3 | 4 | 5;

export interface Preferences {
  show_unread_count: boolean;
  notifications_enabled: boolean;
  notification_sound: boolean;
  show_excerpt_in_notification: boolean;
  compact_panel: boolean;
  global_shortcut_enabled: boolean;
  dnd_enabled: boolean;
  theme: ThemeMode;
  locale: Locale;
  quota_hover_mode: QuotaHoverMode;
  quota_columns: QuotaColumns;
  hidden_panel_sources: string[];
  quota_source_order: string[];
}

export interface UpdateCheckResult {
  current_version: string;
  latest_version: string | null;
  has_update: boolean;
  release_url: string;
}

let activeThemeMode: ThemeMode = "system";
let systemThemeQuery: MediaQueryList | null = null;

function resolveTheme(theme: ThemeMode): "light" | "dark" {
  if (theme === "dark" || theme === "light") return theme;
  return systemThemeQuery?.matches ? "dark" : "light";
}

export function applyDocumentTheme(theme: ThemeMode) {
  activeThemeMode = theme;
  if (!systemThemeQuery && typeof window !== "undefined" && window.matchMedia) {
    systemThemeQuery = window.matchMedia("(prefers-color-scheme: dark)");
    systemThemeQuery.addEventListener("change", () => {
      if (activeThemeMode === "system") {
        document.documentElement.dataset.theme = resolveTheme("system");
      }
    });
  }
  document.documentElement.dataset.theme = resolveTheme(theme);
}

export type SettingsSection = "general" | "notifications" | "sources";

export interface OpenResult {
  ok: boolean;
  message: string | null;
}

export interface QuotaWindow {
  label: string;
  remaining_percent: number;
  resets_at: number | null;
}

export interface QuotaExtraGroup {
  label: string;
  windows: QuotaWindow[];
}

export interface QuotaItem {
  source: string;
  label: string;
  brand_color: string;
  mode: "dual_ring" | "single_ring" | "usage_counter";
  inner: QuotaWindow | null;
  outer: QuotaWindow | null;
  usage_label: string | null;
  detail: string | null;
  extra_groups: QuotaExtraGroup[];
  updated_at: number;
}

export const api = {
  listSessions: () => invoke<SessionView[]>("list_sessions"),
  openSession: (session: Pick<SessionView, "source" | "session_id">) =>
    invoke<OpenResult>("open_session", {
      source: session.source,
      sessionId: session.session_id,
    }),
  dismissSession: (session: Pick<SessionView, "source" | "session_id">) =>
    invoke<boolean>("dismiss_session", {
      source: session.source,
      sessionId: session.session_id,
    }),
  dismissAllSessions: () => invoke<number>("dismiss_all_sessions"),
  installSource: (source: string) =>
    invoke<AppStatus>("install_source", { source }),
  uninstallSource: (source: string) =>
    invoke<AppStatus>("uninstall_source", { source }),
  enableSource: (source: string) =>
    invoke<AppStatus>("enable_source", { source }),
  disableSource: (source: string) =>
    invoke<AppStatus>("disable_source", { source }),
  setSourcePanelVisible: (source: string, visible: boolean) =>
    invoke<AppStatus>("set_source_panel_visible", { source, visible }),
  listQuotas: () => invoke<QuotaItem[]>("list_quotas"),
  appStatus: () => invoke<AppStatus>("app_status"),
  preferences: () => invoke<Preferences>("preferences"),
  setPreference: (key: BooleanPreferenceKey, value: boolean) =>
    invoke<void>("set_preference", { key, value }),
  setTheme: (theme: ThemeMode) => invoke<void>("set_theme", { theme }),
  setLocale: (locale: Locale) => invoke<void>("set_locale", { locale }),
  setQuotaHoverMode: (mode: QuotaHoverMode) =>
    invoke<void>("set_quota_hover_mode", { mode }),
  setQuotaColumns: (columns: QuotaColumns) =>
    invoke<void>("set_quota_columns", { columns }),
  setQuotaSourceOrder: (sources: string[]) =>
    invoke<void>("set_quota_source_order", { sources }),
  hidePanel: () => invoke<void>("hide_panel"),
  showPanel: () => invoke<void>("show_panel"),
  setPanelHeight: (height: number, width?: number) =>
    invoke<void>("set_panel_height", { height, width }),
  openSettings: (section?: SettingsSection) =>
    invoke<void>("open_settings", { section }),
  openSource: (source: string) => invoke<void>("open_source", { source }),
  revealPath: (
    target:
      | "app-data"
      | "codex-hooks"
      | "kimi-config"
      | "workbuddy-hooks"
      | "antigravity-hooks"
      | "qoder-hooks"
      | "claude-hooks"
      | "cursor-hooks"
      | "windsurf-hooks"
      | "gemini-cli-hooks"
      | "copilot-hooks"
      | "opencode-hooks"
      | "pi-hooks",
  ) => invoke<void>("reveal_path", { target }),
  checkForUpdates: () => invoke<UpdateCheckResult>("check_for_updates"),
  openExternalUrl: (url: string) => invoke<void>("open_external_url", { url }),
};
