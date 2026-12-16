<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { disable, enable, isEnabled } from "@tauri-apps/plugin-autostart";
import {
  isPermissionGranted,
  requestPermission,
  sendNotification,
} from "@tauri-apps/plugin-notification";
import AppIcon, { type IconName } from "./components/AppIcon.vue";
import SourceIcon from "./components/SourceIcon.vue";
import ToastHost from "./components/ToastHost.vue";
import ToggleRow from "./components/ToggleRow.vue";
import {
  api,
  applyDocumentTheme,
  type AppStatus,
  type BooleanPreferenceKey,
  type Locale,
  type Preferences,
  type QuotaColumns,
  type QuotaHoverMode,
  type SettingsSection,
  type SourceStatus,
  type ThemeMode,
  type UpdateCheckResult,
} from "./lib/api";
import { t, type MessageKey } from "./lib/i18n";
import { formatRelative } from "./lib/time";
import { pushToast } from "./lib/toast";

const tabs = computed<{ id: SettingsSection; label: string; icon: IconName }[]>(() => [
  { id: "general", label: t(locale.value, "tab_general"), icon: "gear" },
  { id: "notifications", label: t(locale.value, "tab_notifications"), icon: "bell" },
  { id: "sources", label: t(locale.value, "tab_sources"), icon: "sources" },
]);

const initialSection = new URLSearchParams(window.location.search).get("section");
const validSections: SettingsSection[] = ["general", "notifications", "sources"];
const section = ref<SettingsSection>(
  validSections.includes(initialSection as SettingsSection)
    ? (initialSection as SettingsSection)
    : "general",
);
const status = ref<AppStatus | null>(null);
const preferences = ref<Preferences>({
  show_unread_count: false,
  notifications_enabled: false,
  notification_sound: false,
  show_excerpt_in_notification: true,
  compact_panel: false,
  global_shortcut_enabled: true,
  dnd_enabled: false,
  theme: "system",
  locale: "zh-CN",
  quota_hover_mode: "inline",
  quota_columns: 4,
  hidden_panel_sources: [],
  quota_source_order: [],
});
const locale = computed<Locale>(() => preferences.value.locale);
const themeOptions = computed<{ id: ThemeMode; label: string }[]>(() => [
  { id: "system", label: t(locale.value, "theme_system") },
  { id: "light", label: t(locale.value, "theme_light") },
  { id: "dark", label: t(locale.value, "theme_dark") },
]);
const hoverOptions = computed<{ id: QuotaHoverMode; label: string }[]>(() => [
  { id: "inline", label: t(locale.value, "hover_inline") },
  { id: "popover", label: t(locale.value, "hover_popover") },
]);
const columnOptions = computed<{ id: QuotaColumns; label: string }[]>(() =>
  ([3, 4, 5] as QuotaColumns[]).map((count) => ({
    id: count,
    label: t(locale.value, "quota_columns_option", { count }),
  })),
);
const localeOptions: { id: Locale; label: string }[] = [
  { id: "zh-CN", label: "简体中文" },
  { id: "zh-TW", label: "繁體中文" },
  { id: "en-US", label: "English" },
];
const autostartEnabled = ref(false);
const selectedSource = ref<string | null>(null);
const showAddMenu = ref(false);
const showBatchConnectModal = ref(false);
const selectedBatchSources = ref<string[]>([]);
const checkingUpdates = ref(false);
const updateInfo = ref<UpdateCheckResult | null>(null);
const busy = ref(false);

let unlisteners: UnlistenFn[] = [];

const sources = computed(() => status.value?.sources ?? []);
const enabledSources = computed(() => sources.value.filter((source) => source.enabled));
const availableSources = computed(() => sources.value.filter((source) => !source.enabled));
const connectableInstalledSources = computed(() =>
  sources.value.filter(
    (source) => source.installed && !source.configured && source.supports_completion,
  ),
);
const allBatchSelected = computed(
  () =>
    connectableInstalledSources.value.length > 0 &&
    connectableInstalledSources.value.every((source) =>
      selectedBatchSources.value.includes(source.source),
    ),
);
const activeSource = computed(() =>
  sources.value.find((source) => source.source === selectedSource.value),
);

function navigate(value: SettingsSection) {
  section.value = value;
  showAddMenu.value = false;
  if (value !== "sources") selectedSource.value = null;
}

function connectionLabel(source: SourceStatus) {
  const l = locale.value;
  if (!source.supports_completion) {
    return t(l, source.installed ? "state_installed" : "state_not_installed");
  }
  if (!source.installed) return t(l, "state_not_installed");
  if (source.issue) return t(l, "state_issue");
  if (!source.configured) return t(l, "state_unconfigured");
  if (source.update_available) return t(l, "state_update");
  if (!source.verified_current) return t(l, "state_pending_verify");
  return t(l, "state_verified");
}

function connectionTone(source: SourceStatus) {
  if (
    source.configured &&
    source.verified_current &&
    !source.update_available &&
    !source.issue &&
    source.supports_completion
  ) return "ok";
  if (source.configured || source.installed) return "wait";
  return "idle";
}

function lastEvent(source: SourceStatus) {
  return source.last_event_at
    ? formatRelative(source.last_event_at, locale.value)
    : t(locale.value, "status_last_event_none");
}

async function refresh() {
  try {
    status.value = await api.appStatus();
  } catch (error) {
    pushToast(t(locale.value, "msg_read_sources_failed", { err: String(error) }), "error");
  }
}

async function checkSources() {
  busy.value = true;
  try {
    status.value = await api.appStatus();
    pushToast(t(locale.value, "msg_check_done"), "success");
  } catch (error) {
    pushToast(t(locale.value, "msg_check_failed", { err: String(error) }), "error");
  } finally {
    busy.value = false;
  }
}

async function refreshPreferences() {
  try {
    preferences.value = await api.preferences();
    applyDocumentTheme(preferences.value.theme);
  } catch (error) {
    pushToast(t(locale.value, "err_read_prefs", { err: String(error) }), "error");
  }
}

const installMessageKey: Record<string, MessageKey> = {
  codex: "msg_install_codex",
  workbuddy: "msg_install_workbuddy",
  antigravity: "msg_install_antigravity",
  qoder: "msg_install_qoder",
  claude: "msg_install_claude",
  "kimi-code": "msg_install_kimi",
};

function openBatchConnectModal() {
  showAddMenu.value = false;
  selectedBatchSources.value = [];
  showBatchConnectModal.value = true;
}

function closeBatchConnectModal() {
  if (busy.value) return;
  showBatchConnectModal.value = false;
}

function toggleAllBatchSources() {
  if (allBatchSelected.value) {
    selectedBatchSources.value = [];
  } else {
    selectedBatchSources.value = connectableInstalledSources.value.map(
      (source) => source.source,
    );
  }
}

async function confirmBatchConnect() {
  const targets = connectableInstalledSources.value.filter((source) =>
    selectedBatchSources.value.includes(source.source),
  );
  if (targets.length === 0) return;
  busy.value = true;
  let ok = 0;
  const failed: string[] = [];
  try {
    for (const source of targets) {
      try {
        status.value = await api.installSource(source.source);
        ok += 1;
      } catch {
        failed.push(source.label);
      }
    }
    showBatchConnectModal.value = false;
    if (failed.length === 0) {
      pushToast(t(locale.value, "msg_connect_all_done", { count: ok }), "success");
    } else {
      pushToast(
        t(locale.value, "msg_connect_all_partial", {
          ok,
          fail: failed.length,
          names: failed.join(", "),
        }),
        "warning",
      );
    }
  } finally {
    busy.value = false;
  }
}

async function install(source: SourceStatus) {
  busy.value = true;
  try {
    status.value = await api.installSource(source.source);
    const key = installMessageKey[source.source];
    const message = key
      ? t(locale.value, key)
      : t(locale.value, "msg_install_generic", { label: source.label });
    pushToast(message, "success");
  } catch (error) {
    pushToast(t(locale.value, "msg_connect_failed", { err: String(error) }), "error");
  } finally {
    busy.value = false;
  }
}

async function uninstall(source: SourceStatus) {
  busy.value = true;
  try {
    status.value = await api.uninstallSource(source.source);
    pushToast(t(locale.value, "msg_disconnected", { label: source.label }), "success");
  } catch (error) {
    pushToast(t(locale.value, "msg_disconnect_failed", { err: String(error) }), "error");
  } finally {
    busy.value = false;
  }
}

async function addSource(source: SourceStatus) {
  busy.value = true;
  try {
    status.value = await api.enableSource(source.source);
    showAddMenu.value = false;
    selectedSource.value = source.source;
  } catch (error) {
    pushToast(t(locale.value, "msg_add_failed", { err: String(error) }), "error");
  } finally {
    busy.value = false;
  }
}

async function removeSource(source: SourceStatus) {
  busy.value = true;
  try {
    status.value = await api.disableSource(source.source);
    selectedSource.value = null;
    pushToast(t(locale.value, "msg_removed", { label: source.label }), "info");
  } catch (error) {
    pushToast(t(locale.value, "msg_remove_failed", { err: String(error) }), "error");
  } finally {
    busy.value = false;
  }
}

async function setPanelVisible(source: SourceStatus, visible: boolean) {
  busy.value = true;
  try {
    status.value = await api.setSourcePanelVisible(source.source, visible);
  } catch (error) {
    pushToast(t(locale.value, "msg_toggle_panel_visible_failed", { err: String(error) }), "error");
  } finally {
    busy.value = false;
  }
}

async function openSource(source: SourceStatus) {
  try {
    await api.openSource(source.source);
  } catch (error) {
    pushToast(
      t(locale.value, "msg_open_source_failed", {
        label: source.label,
        err: String(error),
      }),
      "warning",
    );
  }
}

type RevealTarget =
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
  | "pi-hooks";

const sourceRevealTargets: Record<string, RevealTarget> = {
  codex: "codex-hooks",
  "kimi-code": "kimi-config",
  workbuddy: "workbuddy-hooks",
  antigravity: "antigravity-hooks",
  qoder: "qoder-hooks",
  claude: "claude-hooks",
  cursor: "cursor-hooks",
  windsurf: "windsurf-hooks",
  "gemini-cli": "gemini-cli-hooks",
  copilot: "copilot-hooks",
  opencode: "opencode-hooks",
  pi: "pi-hooks",
};

function revealTarget(source: string): RevealTarget | null {
  return sourceRevealTargets[source] ?? null;
}

async function reveal(target: RevealTarget) {
  try {
    await api.revealPath(target);
  } catch (error) {
    pushToast(t(locale.value, "msg_reveal_failed", { err: String(error) }), "error");
  }
}

async function revealSourceConfig(source: string) {
  const target = revealTarget(source);
  if (target) await reveal(target);
}

async function savePreference(key: BooleanPreferenceKey, value: boolean) {
  const previous = preferences.value[key];
  preferences.value[key] = value;
  try {
    await api.setPreference(key, value);
  } catch (error) {
    preferences.value[key] = previous;
    pushToast(t(locale.value, "msg_save_pref_failed", { err: String(error) }), "error");
  }
}

async function saveTheme(theme: ThemeMode) {
  const previous = preferences.value.theme;
  preferences.value.theme = theme;
  applyDocumentTheme(theme);
  try {
    await api.setTheme(theme);
  } catch (error) {
    preferences.value.theme = previous;
    applyDocumentTheme(previous);
    pushToast(t(locale.value, "msg_save_theme_failed", { err: String(error) }), "error");
  }
}

async function saveLocale(nextLocale: Locale) {
  const previous = preferences.value.locale;
  preferences.value.locale = nextLocale;
  try {
    await api.setLocale(nextLocale);
  } catch (error) {
    preferences.value.locale = previous;
    pushToast(t(locale.value, "msg_save_locale_failed", { err: String(error) }), "error");
  }
}

async function saveHoverMode(mode: QuotaHoverMode) {
  const previous = preferences.value.quota_hover_mode;
  preferences.value.quota_hover_mode = mode;
  try {
    await api.setQuotaHoverMode(mode);
  } catch (error) {
    preferences.value.quota_hover_mode = previous;
    pushToast(t(locale.value, "msg_save_hover_failed", { err: String(error) }), "error");
  }
}

async function saveQuotaColumns(columns: QuotaColumns) {
  const previous = preferences.value.quota_columns;
  preferences.value.quota_columns = columns;
  try {
    await api.setQuotaColumns(columns);
  } catch (error) {
    preferences.value.quota_columns = previous;
    pushToast(t(locale.value, "msg_save_columns_failed", { err: String(error) }), "error");
  }
}

async function checkUpdates() {
  if (updateInfo.value?.has_update) {
    try {
      await api.openExternalUrl(updateInfo.value.release_url);
    } catch (error) {
      pushToast(t(locale.value, "msg_update_failed", { err: String(error) }), "error");
    }
    return;
  }
  checkingUpdates.value = true;
  try {
    updateInfo.value = await api.checkForUpdates();
  } catch (error) {
    pushToast(t(locale.value, "msg_update_failed", { err: String(error) }), "error");
  } finally {
    checkingUpdates.value = false;
  }
}

async function setAutostart(value: boolean) {
  busy.value = true;
  try {
    if (value) {
      await enable();
    } else {
      await disable();
    }
    autostartEnabled.value = await isEnabled();
  } catch (error) {
    pushToast(t(locale.value, "msg_autostart_failed", { err: String(error) }), "error");
  } finally {
    busy.value = false;
  }
}

async function ensureNotificationPermission(): Promise<boolean> {
  let granted = await isPermissionGranted();
  if (!granted) {
    granted = (await requestPermission()) === "granted";
  }
  if (!granted) {
    pushToast(t(locale.value, "notif_permission_denied"), "warning");
    return false;
  }
  return true;
}

async function setNotifications(value: boolean) {
  try {
    if (value && !(await ensureNotificationPermission())) {
      return;
    }
    await savePreference("notifications_enabled", value);
  } catch (error) {
    pushToast(t(locale.value, "msg_notif_failed", { err: String(error) }), "error");
  }
}

async function sendTestNotification() {
  busy.value = true;
  try {
    if (!(await ensureNotificationPermission())) return;
    sendNotification({
      title: t(locale.value, "notif_test_title"),
      body: t(locale.value, "notif_test_body"),
      sound: preferences.value.notification_sound ? "Ping" : undefined,
    });
    pushToast(t(locale.value, "msg_test_notif_sent"), "success");
  } catch (error) {
    pushToast(t(locale.value, "msg_test_notif_failed", { err: String(error) }), "error");
  } finally {
    busy.value = false;
  }
}

function onKeydown(event: KeyboardEvent) {
  if (event.key !== "Escape") return;
  if (showBatchConnectModal.value) {
    closeBatchConnectModal();
    return;
  }
  if (showAddMenu.value) {
    showAddMenu.value = false;
  }
}

onMounted(async () => {
  await Promise.all([refresh(), refreshPreferences()]);
  try {
    autostartEnabled.value = await isEnabled();
  } catch (error) {
    pushToast(t(locale.value, "msg_read_autostart_failed", { err: String(error) }), "error");
  }
  unlisteners.push(await listen("source-status-updated", refresh));
  unlisteners.push(await listen("preferences-updated", refreshPreferences));
  unlisteners.push(
    await listen<string>("settings-navigate", (event) => {
      if (validSections.includes(event.payload as SettingsSection)) {
        navigate(event.payload as SettingsSection);
      }
    }),
  );
  window.addEventListener("keydown", onKeydown);
});

onUnmounted(() => {
  unlisteners.forEach((unlisten) => unlisten());
  unlisteners = [];
  window.removeEventListener("keydown", onKeydown);
});
</script>

<template>
  <main class="settings-page">
    <nav class="settings-tabs" :aria-label="t(locale, 'settings_tabs_aria')" role="tablist">
      <button
        v-for="tab in tabs"
        :key="tab.id"
        class="settings-tab"
        :class="{ active: section === tab.id }"
        type="button"
        role="tab"
        :aria-selected="section === tab.id"
        @click="navigate(tab.id)"
      >
        <AppIcon :name="tab.icon" />
        <span>{{ tab.label }}</span>
      </button>
    </nav>

    <div class="settings-content">
      <section v-if="section === 'general'" class="settings-section" role="tabpanel">
        <div class="settings-list">
          <div class="settings-item theme-row">
            <span class="toggle-label">{{ t(locale, "appearance") }}</span>
            <div class="settings-select-wrap">
              <select
                class="settings-select"
                :aria-label="t(locale, 'appearance')"
                :value="preferences.theme"
                @change="saveTheme(($event.target as HTMLSelectElement).value as ThemeMode)"
              >
                <option v-for="opt in themeOptions" :key="opt.id" :value="opt.id">
                  {{ opt.label }}
                </option>
              </select>
              <svg class="settings-select-chevron" viewBox="0 0 12 12" aria-hidden="true">
                <path
                  d="M3.5 4.75L6 2.25L8.5 4.75M3.5 7.25L6 9.75L8.5 7.25"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.35"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </svg>
            </div>
          </div>
          <div class="settings-item theme-row">
            <span class="toggle-label">{{ t(locale, "language") }}</span>
            <div class="settings-select-wrap">
              <select
                class="settings-select"
                :aria-label="t(locale, 'language')"
                :value="preferences.locale"
                @change="saveLocale(($event.target as HTMLSelectElement).value as Locale)"
              >
                <option v-for="opt in localeOptions" :key="opt.id" :value="opt.id">
                  {{ opt.label }}
                </option>
              </select>
              <svg class="settings-select-chevron" viewBox="0 0 12 12" aria-hidden="true">
                <path
                  d="M3.5 4.75L6 2.25L8.5 4.75M3.5 7.25L6 9.75L8.5 7.25"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.35"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </svg>
            </div>
          </div>
          <div class="settings-item theme-row">
            <span class="toggle-label">{{ t(locale, "hover_display") }}</span>
            <div class="settings-select-wrap">
              <select
                class="settings-select"
                :aria-label="t(locale, 'hover_display')"
                :value="preferences.quota_hover_mode"
                @change="saveHoverMode(($event.target as HTMLSelectElement).value as QuotaHoverMode)"
              >
                <option v-for="opt in hoverOptions" :key="opt.id" :value="opt.id">
                  {{ opt.label }}
                </option>
              </select>
              <svg class="settings-select-chevron" viewBox="0 0 12 12" aria-hidden="true">
                <path
                  d="M3.5 4.75L6 2.25L8.5 4.75M3.5 7.25L6 9.75L8.5 7.25"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.35"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </svg>
            </div>
          </div>
          <div class="settings-item theme-row">
            <span class="toggle-label">{{ t(locale, "quota_columns") }}</span>
            <div class="settings-select-wrap">
              <select
                class="settings-select"
                :aria-label="t(locale, 'quota_columns')"
                :value="preferences.quota_columns"
                @change="saveQuotaColumns(Number(($event.target as HTMLSelectElement).value) as QuotaColumns)"
              >
                <option v-for="opt in columnOptions" :key="opt.id" :value="opt.id">
                  {{ opt.label }}
                </option>
              </select>
              <svg class="settings-select-chevron" viewBox="0 0 12 12" aria-hidden="true">
                <path
                  d="M3.5 4.75L6 2.25L8.5 4.75M3.5 7.25L6 9.75L8.5 7.25"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.35"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </svg>
            </div>
          </div>
          <ToggleRow
            :label="t(locale, 'compact_panel')"
            :model-value="preferences.compact_panel"
            @change="savePreference('compact_panel', $event)"
          />
          <ToggleRow
            :label="t(locale, 'global_shortcut')"
            :model-value="preferences.global_shortcut_enabled"
            @change="savePreference('global_shortcut_enabled', $event)"
          />
          <ToggleRow
            :label="t(locale, 'launch_at_login')"
            :model-value="autostartEnabled"
            :disabled="busy"
            @change="setAutostart"
          />
          <ToggleRow
            :label="t(locale, 'show_unread_count')"
            :model-value="preferences.show_unread_count"
            @change="savePreference('show_unread_count', $event)"
          />
        </div>
        <div class="settings-list compact-list">
          <div class="settings-item">
            <span>{{ t(locale, "platform") }}</span>
            <span>macOS</span>
          </div>
          <div class="settings-item">
            <span>{{ t(locale, "app_data") }}</span>
            <button class="button secondary" @click="reveal('app-data')">
              {{ t(locale, "show_in_finder") }}
            </button>
          </div>
          <div class="settings-item">
            <span>{{ t(locale, "version") }}</span>
            <div class="version-actions">
              <span class="version-number">v{{ status?.version ?? "0.1.0" }}</span>
              <button
                class="button"
                :class="{ primary: updateInfo?.has_update, secondary: !updateInfo?.has_update }"
                type="button"
                :disabled="checkingUpdates"
                @click="checkUpdates"
              >
                <template v-if="checkingUpdates">{{ t(locale, "checking_updates") }}</template>
                <template v-else-if="updateInfo?.has_update">
                  {{ t(locale, "download_update", { version: updateInfo.latest_version ?? "" }) }}
                </template>
                <template v-else-if="updateInfo">{{ t(locale, "up_to_date") }}</template>
                <template v-else>{{ t(locale, "check_updates") }}</template>
              </button>
            </div>
          </div>
        </div>
      </section>

      <section v-else-if="section === 'notifications'" class="settings-section" role="tabpanel">
        <div class="settings-list">
          <ToggleRow
            :label="t(locale, 'notif_dnd')"
            :model-value="preferences.dnd_enabled"
            @change="savePreference('dnd_enabled', $event)"
          />
          <ToggleRow
            :label="t(locale, 'notif_enable')"
            :model-value="preferences.notifications_enabled"
            @change="setNotifications"
          />
          <ToggleRow
            :label="t(locale, 'notif_sound')"
            :model-value="preferences.notification_sound"
            :disabled="!preferences.notifications_enabled"
            @change="savePreference('notification_sound', $event)"
          />
          <ToggleRow
            :label="t(locale, 'notif_excerpt')"
            :model-value="preferences.show_excerpt_in_notification"
            :disabled="!preferences.notifications_enabled"
            @change="savePreference('show_excerpt_in_notification', $event)"
          />
          <div class="settings-item">
            <span>{{ t(locale, "notif_test_label") }}</span>
            <button
              class="button secondary"
              type="button"
              :disabled="busy"
              @click="sendTestNotification"
            >
              {{ t(locale, "notif_test_btn") }}
            </button>
          </div>
        </div>
      </section>

      <section v-else class="settings-section" role="tabpanel">
        <template v-if="!activeSource">
          <div v-if="availableSources.length > 0 || connectableInstalledSources.length > 0" class="sources-toolbar">
            <button
              v-if="connectableInstalledSources.length > 0"
              class="button primary"
              type="button"
              :disabled="busy"
              @click="openBatchConnectModal"
            >
              {{ t(locale, "connect_all_installed", { count: connectableInstalledSources.length }) }}
            </button>
            <div v-if="availableSources.length > 0" class="add-source-wrap">
              <button
                class="button add-source-button"
                type="button"
                :disabled="busy"
                @click="showAddMenu = !showAddMenu"
              >
                <AppIcon name="plus" />
                <span>{{ t(locale, "add_source") }}</span>
              </button>
              <div v-if="showAddMenu" class="add-source-menu" role="menu">
                <button
                  v-for="source in availableSources"
                  :key="source.source"
                  class="add-source-item"
                  type="button"
                  role="menuitem"
                  :disabled="busy"
                  @click="addSource(source)"
                >
                  <SourceIcon :source="source.source" />
                  <span class="add-source-copy">
                    <span class="item-title">
                      {{ source.label }}<span v-if="source.experimental" class="beta-badge">{{ t(locale, "source_beta") }}</span>
                    </span>
                    <span class="item-sub">
                      {{ t(locale, source.installed ? "source_installed" : "source_not_installed") }}
                    </span>
                  </span>
                </button>
              </div>
            </div>
          </div>
          <div v-if="enabledSources.length > 0" class="settings-list source-list">
            <div
              v-for="source in enabledSources"
              :key="source.source"
              class="source-row"
              @click="selectedSource = source.source; showAddMenu = false"
            >
              <button
                class="source-row-main"
                type="button"
                @click.stop="selectedSource = source.source; showAddMenu = false"
              >
                <SourceIcon :source="source.source" />
                <span class="source-copy">
                  <span class="item-title">
                    {{ source.label }}<span v-if="source.experimental" class="beta-badge">{{ t(locale, "source_beta") }}</span>
                  </span>
                </span>
                <span class="source-state" :class="connectionTone(source)">
                  <span class="dot"></span>{{ connectionLabel(source) }}
                </span>
              </button>
              <button
                class="switch switch-sm"
                :class="{ on: source.visible_in_panel }"
                type="button"
                role="switch"
                :aria-checked="source.visible_in_panel"
                :aria-label="`${t(locale, 'source_show_in_panel')} · ${source.label}`"
                :title="t(locale, 'source_show_in_panel')"
                :disabled="busy"
                @click.stop="setPanelVisible(source, !source.visible_in_panel)"
              >
                <span class="switch-thumb"></span>
              </button>
              <AppIcon class="row-chevron" name="chevron-right" />
            </div>
          </div>
          <div v-else class="settings-list empty-sources">
            <p class="empty-sources-text">{{ t(locale, "sources_empty") }}</p>
          </div>
        </template>

        <template v-else>
          <button class="back-button" type="button" @click="selectedSource = null">
            <AppIcon name="chevron-left" />{{ t(locale, "sources_back") }}
          </button>
          <header class="source-detail-head">
            <SourceIcon :source="activeSource.source" />
            <div>
              <h1>
                {{ activeSource.label }}<span v-if="activeSource.experimental" class="beta-badge">{{ t(locale, "source_beta") }}</span>
              </h1>
              <span class="source-state" :class="connectionTone(activeSource)">
                <span class="dot"></span>{{ connectionLabel(activeSource) }}
              </span>
            </div>
          </header>

          <div class="settings-list compact-list">
            <ToggleRow
              :label="t(locale, 'source_show_in_panel')"
              :description="t(locale, 'source_show_in_panel_desc')"
              :model-value="activeSource.visible_in_panel"
              :disabled="busy"
              @change="setPanelVisible(activeSource, $event)"
            />
          </div>

          <div class="settings-list compact-list">
            <div class="settings-item">
              <span>{{ t(locale, "cap_completion") }}</span>
              <span>{{ t(locale, activeSource.supports_completion ? "cap_completion_yes" : "cap_completion_no") }}</span>
            </div>
            <div class="settings-item">
              <span>{{ t(locale, "cap_jump") }}</span>
              <span>{{ t(locale, activeSource.supports_open ? "cap_jump_yes" : "cap_jump_no") }}</span>
            </div>
            <div class="settings-item">
              <span>{{ t(locale, "cap_read_sync") }}</span>
              <span>{{ t(locale, activeSource.supports_auto_read ? "cap_read_sync_yes" : "cap_read_sync_no") }}</span>
            </div>
          </div>

          <template v-if="activeSource.supports_completion">
            <h2 class="group-title">{{ t(locale, "status_group_title") }}</h2>
            <div class="settings-list compact-list">
              <div class="settings-item">
                <span>{{ t(locale, "status_config") }}</span>
                <span>{{ t(locale, activeSource.configured ? "status_config_yes" : "status_config_no") }}</span>
              </div>
              <div class="settings-item">
                <span>{{ t(locale, "status_hook") }}</span>
                <span>{{ t(locale, activeSource.runtime_ready ? "status_hook_yes" : "status_hook_no") }}</span>
              </div>
              <div class="settings-item">
                <span>{{ t(locale, "status_verified") }}</span>
                <span>{{ t(locale, activeSource.verified_current ? "status_verified_yes" : "status_verified_no") }}</span>
              </div>
              <div class="settings-item">
                <span>{{ t(locale, "status_last_event") }}</span>
                <span>{{ lastEvent(activeSource) }}</span>
              </div>
              <div class="settings-item">
                <span>{{ t(locale, "status_checked_at") }}</span>
                <span>{{ formatRelative(activeSource.checked_at, locale) }}</span>
              </div>
              <div class="settings-item">
                <span>{{ t(locale, "status_rejected") }}</span>
                <span>{{ activeSource.rejected_count }}</span>
              </div>
            </div>
          </template>

          <div class="source-detail-actions">
            <button
              v-if="activeSource.supports_completion"
              class="button"
              :disabled="busy"
              @click="checkSources"
            >
              {{ t(locale, "btn_recheck") }}
            </button>
            <button
              v-if="activeSource.supports_completion && !activeSource.configured"
              class="button primary"
              :disabled="busy || !activeSource.installed"
              @click="install(activeSource)"
            >
              {{ t(locale, "btn_connect", { label: activeSource.label }) }}
            </button>
            <button
              v-if="activeSource.update_available"
              class="button primary"
              :disabled="busy"
              @click="install(activeSource)"
            >
              {{ t(locale, "btn_update_hooks") }}
            </button>
            <button
              v-if="activeSource.supports_completion && activeSource.configured"
              class="button"
              :disabled="busy"
              @click="uninstall(activeSource)"
            >
              {{ t(locale, "btn_disconnect") }}
            </button>
            <button class="button" :disabled="!activeSource.installed" @click="openSource(activeSource)">
              {{ activeSource.source === 'codex' ? t(locale, 'btn_open_codex_settings') : t(locale, 'btn_open_source', { label: activeSource.label }) }}
            </button>
            <button
              v-if="revealTarget(activeSource.source)"
              class="button"
              @click="revealSourceConfig(activeSource.source)"
            >
              {{ t(locale, "btn_reveal_config") }}
            </button>
            <button class="button secondary" :disabled="busy" @click="removeSource(activeSource)">
              {{ t(locale, "btn_remove_source") }}
            </button>
          </div>
          <p v-if="activeSource.issue" class="settings-note warn">
            {{ activeSource.issue }}
          </p>
          <p v-if="activeSource.update_available" class="settings-note">
            {{ t(locale, "note_update_hooks") }}
          </p>
          <p v-if="!activeSource.installed" class="settings-note warn">
            {{ t(locale, "note_not_installed", { label: activeSource.label }) }}
          </p>
          <p v-else-if="activeSource.configured && !activeSource.verified_current" class="settings-note warn">
            {{ t(locale, "note_unverified") }}
          </p>
        </template>
      </section>
    </div>

    <footer class="settings-footer">
      <span>Irisport {{ status?.version ?? "0.1.0" }}</span>
    </footer>

    <div
      v-if="showBatchConnectModal"
      class="modal-backdrop"
      @click.self="closeBatchConnectModal"
    >
      <div
        class="modal-dialog"
        role="dialog"
        aria-modal="true"
        :aria-label="t(locale, 'batch_connect_title')"
      >
        <header class="modal-head">
          <h2 class="modal-title">{{ t(locale, "batch_connect_title") }}</h2>
          <button
            class="modal-close"
            type="button"
            :aria-label="t(locale, 'batch_cancel')"
            :disabled="busy"
            @click="closeBatchConnectModal"
          >
            <svg viewBox="0 0 12 12" aria-hidden="true">
              <path
                d="M2.5 2.5L9.5 9.5M9.5 2.5L2.5 9.5"
                fill="none"
                stroke="currentColor"
                stroke-width="1.5"
                stroke-linecap="round"
              />
            </svg>
          </button>
        </header>
        <div class="modal-subbar">
          <p class="modal-desc">{{ t(locale, "batch_connect_desc") }}</p>
          <button
            class="modal-link-btn"
            type="button"
            :disabled="busy"
            @click="toggleAllBatchSources"
          >
            {{ t(locale, allBatchSelected ? "batch_deselect_all" : "batch_select_all") }}
          </button>
        </div>
        <div class="batch-list">
          <label
            v-for="source in connectableInstalledSources"
            :key="source.source"
            class="batch-item"
          >
            <input
              v-model="selectedBatchSources"
              type="checkbox"
              :value="source.source"
              :disabled="busy"
            />
            <SourceIcon :source="source.source" />
            <span class="item-title">
              {{ source.label }}<span v-if="source.experimental" class="beta-badge">{{ t(locale, "source_beta") }}</span>
            </span>
          </label>
        </div>
        <footer class="modal-footer">
          <button
            class="button"
            type="button"
            :disabled="busy"
            @click="closeBatchConnectModal"
          >
            {{ t(locale, "batch_cancel") }}
          </button>
          <button
            class="button primary"
            type="button"
            :disabled="busy || selectedBatchSources.length === 0"
            @click="confirmBatchConnect"
          >
            {{ t(locale, "batch_confirm", { count: selectedBatchSources.length }) }}
          </button>
        </footer>
      </div>
    </div>

    <ToastHost placement="settings" />
  </main>
</template>
