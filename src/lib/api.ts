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
  state: "running" | "completed" | "failed" | "interrupted";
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
  | "show_excerpt_in_notification";

export type ThemeMode = "system" | "light" | "dark";

export interface Preferences {
  show_unread_count: boolean;
  notifications_enabled: boolean;
  notification_sound: boolean;
  show_excerpt_in_notification: boolean;
  theme: ThemeMode;
}

export function applyDocumentTheme(theme: ThemeMode) {
  document.documentElement.dataset.theme = theme;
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

export interface QuotaItem {
  source: string;
  label: string;
  brand_color: string;
  mode: "dual_ring" | "single_ring" | "usage_counter";
  inner: QuotaWindow | null;
  outer: QuotaWindow | null;
  usage_label: string | null;
  detail: string | null;
  extra_lines: string[];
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
  installSource: (source: string) =>
    invoke<AppStatus>("install_source", { source }),
  uninstallSource: (source: string) =>
    invoke<AppStatus>("uninstall_source", { source }),
  enableSource: (source: string) =>
    invoke<AppStatus>("enable_source", { source }),
  disableSource: (source: string) =>
    invoke<AppStatus>("disable_source", { source }),
  listQuotas: () => invoke<QuotaItem[]>("list_quotas"),
  appStatus: () => invoke<AppStatus>("app_status"),
  preferences: () => invoke<Preferences>("preferences"),
  setPreference: (key: BooleanPreferenceKey, value: boolean) =>
    invoke<void>("set_preference", { key, value }),
  setTheme: (theme: ThemeMode) => invoke<void>("set_theme", { theme }),
  hidePanel: () => invoke<void>("hide_panel"),
  showPanel: () => invoke<void>("show_panel"),
  setPanelHeight: (height: number) =>
    invoke<void>("set_panel_height", { height }),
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
      | "claude-hooks",
  ) => invoke<void>("reveal_path", { target }),
};
