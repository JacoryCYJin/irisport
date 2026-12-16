<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  isPermissionGranted,
  onAction,
  registerActionTypes,
  sendNotification,
} from "@tauri-apps/plugin-notification";
import AppIcon from "./components/AppIcon.vue";
import QuotaStrip from "./components/QuotaStrip.vue";
import SessionRow from "./components/SessionRow.vue";
import ToastHost from "./components/ToastHost.vue";
import {
  api,
  applyDocumentTheme,
  type Locale,
  type Preferences,
  type QuotaItem,
  type SessionView,
} from "./lib/api";
import { t, translateWindowLabel } from "./lib/i18n";
import { pushToast } from "./lib/toast";

const sessions = ref<SessionView[]>([]);
const quotas = ref<QuotaItem[]>([]);
const preferences = ref<Preferences | null>(null);
const busy = ref(false);
const panelRef = ref<HTMLElement | null>(null);
const quotaStripRef = ref<{ resetHover: () => void } | null>(null);
const now = ref(Date.now());
const locale = computed<Locale>(() => preferences.value?.locale ?? "zh-CN");
const isCompactPanel = computed(() => Boolean(preferences.value?.compact_panel));
const hiddenSources = computed(() => preferences.value?.hidden_panel_sources ?? []);
const visibleCompactSessions = computed(() =>
  sessions.value.filter((session) => !hiddenSources.value.includes(session.source)),
);
const showQuotaStrip = computed(
  () => quotas.value.length > 0 || (isCompactPanel.value && visibleCompactSessions.value.length > 0),
);
const showSessionList = computed(() =>
  isCompactPanel.value
    ? !showQuotaStrip.value
    : sessions.value.length > 0 || quotas.value.length === 0,
);

let unlisteners: UnlistenFn[] = [];
let notificationListener: { unregister: () => Promise<void> } | null = null;
let clockTimer: ReturnType<typeof setInterval> | null = null;
let quotaTimer: ReturnType<typeof setInterval> | null = null;

function startClock() {
  if (clockTimer) return;
  now.value = Date.now();
  clockTimer = setInterval(() => {
    now.value = Date.now();
  }, 1000);
}

function stopClock() {
  if (!clockTimer) return;
  clearInterval(clockTimer);
  clockTimer = null;
}
let quotaInitialized = false;
const lastQuotaSnapshot = new Map<string, { remaining: number; resetsAt: number | null }>();
const notifiedQuotaResets = new Set<string>();

async function refreshSessions() {
  try {
    sessions.value = await api.listSessions();
  } catch (error) {
    pushToast(t(locale.value, "err_read_sessions", { err: String(error) }), "error");
  }
}

async function notifyQuotaReset(item: QuotaItem, winLabel: string, remaining: number) {
  try {
    const prefs = preferences.value;
    if (!prefs?.notifications_enabled || prefs.dnd_enabled || !(await isPermissionGranted())) return;
    sendNotification({
      title: t(locale.value, "notif_quota_reset_title", {
        source: item.label,
        window: translateWindowLabel(locale.value, winLabel),
      }),
      body: t(locale.value, "notif_quota_reset_body", {
        percent: Math.round(remaining),
      }),
      sound: prefs.notification_sound ? "Ping" : undefined,
    });
  } catch {}
}

function checkQuotaResets(items: QuotaItem[]) {
  const firstPass = !quotaInitialized;
  quotaInitialized = true;
  for (const item of items) {
    const windows = [item.inner, item.outer].filter(
      (win): win is NonNullable<typeof win> => Boolean(win),
    );
    for (const win of windows) {
      const key = `${item.source}:${win.label}`;
      const prev = lastQuotaSnapshot.get(key);
      const curr = { remaining: win.remaining_percent, resetsAt: win.resets_at };
      lastQuotaSnapshot.set(key, curr);
      if (firstPass || !prev) continue;
      const rolledToNewCycle =
        prev.resetsAt !== null &&
        curr.resetsAt !== null &&
        curr.resetsAt > prev.resetsAt + 60_000 &&
        curr.remaining > prev.remaining;
      const restoredFull = prev.remaining < 99 && curr.remaining >= 99;
      if (restoredFull || rolledToNewCycle) {
        const dedupeKey = `${key}:${curr.resetsAt ?? "full"}`;
        if (!notifiedQuotaResets.has(dedupeKey)) {
          notifiedQuotaResets.add(dedupeKey);
          void notifyQuotaReset(item, win.label, curr.remaining);
        }
      }
    }
  }
}

async function refreshQuotas() {
  try {
    const next = await api.listQuotas();
    quotas.value = next;
    checkQuotaResets(next);
  } catch {}
}

async function refreshPreferences() {
  try {
    preferences.value = await api.preferences();
    applyDocumentTheme(preferences.value.theme);
  } catch (error) {
    pushToast(t(locale.value, "err_read_prefs", { err: String(error) }), "error");
  }
}

function targetPanelWidth(): number {
  const cols = preferences.value?.quota_columns ?? 4;
  const visibleSources = new Set(quotas.value.map((item) => item.source));
  if (isCompactPanel.value) {
    for (const session of visibleCompactSessions.value) {
      visibleSources.add(session.source);
    }
  }
  const cardCount = visibleSources.size;
  const effectiveCols = cardCount > 0 ? Math.min(cardCount, cols) : cols;
  const stripWidth =
    effectiveCols * 58 + Math.max(0, effectiveCols - 1) * 5 + 20;
  const rounded = Math.ceil(stripWidth / 2) * 2;
  return showSessionList.value
    ? Math.max(248, rounded)
    : Math.max(140, rounded);
}

async function fitPanelHeight() {
  await nextTick();
  const panel = panelRef.value;
  if (!panel) return;
  const content = panel.querySelector<HTMLElement>(".list-content");
  const quotaStrip = panel.querySelector<HTMLElement>(".quota-strip-wrap");
  const footer = panel.querySelector<HTMLElement>(".panel-footer");
  if (!footer) return;
  const listHeight = content ? content.scrollHeight + 16 : 0;
  const target =
    listHeight +
    (quotaStrip?.offsetHeight ?? 0) +
    footer.offsetHeight +
    2;
  try {
    await api.setPanelHeight(
      Math.round(Math.min(680, Math.max(96, target))),
      targetPanelWidth(),
    );
  } catch {}
}

watch([sessions, quotas, preferences], () => {
  void fitPanelHeight();
});

async function openSession(session: SessionView) {
  if (busy.value) return;
  busy.value = true;
  try {
    const result = await api.openSession(session);
    if (!result.ok) {
      pushToast(result.message || t(locale.value, "err_open_failed_kept"), "warning");
    }
    await refreshSessions();
  } catch (error) {
    pushToast(t(locale.value, "err_open_failed_detail", { err: String(error) }), "error");
  } finally {
    busy.value = false;
  }
}

async function dismissSession(session: SessionView) {
  if (busy.value) return;
  busy.value = true;
  try {
    await api.dismissSession(session);
    await refreshSessions();
  } catch (error) {
    pushToast(t(locale.value, "err_dismiss_failed", { err: String(error) }), "error");
  } finally {
    busy.value = false;
  }
}

async function openSettings() {
  try {
    await api.openSettings();
    await api.hidePanel();
  } catch (error) {
    pushToast(t(locale.value, "err_open_settings", { err: String(error) }), "error");
  }
}

async function saveQuotaOrder(nextOrder: string[]) {
  const prevQuotas = [...quotas.value];
  const prevOrder = preferences.value?.quota_source_order
    ? [...preferences.value.quota_source_order]
    : [];
  const rank = new Map(nextOrder.map((source, idx) => [source, idx]));
  quotas.value = [...quotas.value].sort(
    (a, b) => (rank.get(a.source) ?? Number.MAX_SAFE_INTEGER) - (rank.get(b.source) ?? Number.MAX_SAFE_INTEGER),
  );
  if (preferences.value) {
    preferences.value.quota_source_order = [...nextOrder];
  }
  try {
    await api.setQuotaSourceOrder(nextOrder);
  } catch (error) {
    quotas.value = prevQuotas;
    if (preferences.value) {
      preferences.value.quota_source_order = prevOrder;
    }
    pushToast(t(locale.value, "msg_save_order_failed", { err: String(error) }), "error");
  }
}

async function hide() {
  await api.hidePanel();
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    void hide();
    return;
  }
  if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
  const rows = Array.from(document.querySelectorAll<HTMLButtonElement>(".session"));
  if (rows.length === 0) return;
  event.preventDefault();
  const current = rows.indexOf(document.activeElement as HTMLButtonElement);
  const direction = event.key === "ArrowDown" ? 1 : -1;
  const next = current < 0 ? (direction > 0 ? 0 : rows.length - 1) : (current + direction + rows.length) % rows.length;
  rows[next]?.focus();
}

async function notifyWaiting(session: SessionView) {
  try {
    const prefs = preferences.value;
    if (!prefs?.notifications_enabled || prefs.dnd_enabled || !(await isPermissionGranted())) return;
    const title =
      session.session_title?.trim() ||
      session.prompt_excerpt?.trim() ||
      t(locale.value, "notif_waiting_fallback_body");
    sendNotification({
      title: t(locale.value, "notif_waiting_title", { source: session.source_label }),
      body: prefs.show_excerpt_in_notification
        ? title
        : t(locale.value, "notif_waiting_body_hidden"),
      sound: prefs.notification_sound ? "Ping" : undefined,
      actionTypeId: "agent-result",
      extra: { source: session.source, sessionId: session.session_id },
    });
  } catch {}
}

async function notifyResult(session: SessionView) {
  try {
    const prefs = preferences.value;
    if (!prefs?.notifications_enabled || prefs.dnd_enabled || !(await isPermissionGranted())) return;
    const title =
      session.session_title?.trim() ||
      session.prompt_excerpt?.trim() ||
      t(locale.value, "notif_done_fallback_title");
    sendNotification({
      title: `${session.source_label} · ${title}`,
      body: prefs.show_excerpt_in_notification
        ? session.prompt_excerpt?.trim() || t(locale.value, "notif_done_body_default")
        : t(locale.value, "notif_done_body_default"),
      sound: prefs.notification_sound ? "Ping" : undefined,
      actionTypeId: "agent-result",
      extra: { source: session.source, sessionId: session.session_id },
    });
  } catch {}
}

async function setupNotifications() {
  try {
    await registerActionTypes([
      {
        id: "agent-result",
        actions: [{ id: "open", title: t(locale.value, "notif_action_open") }],
      },
    ]);
    notificationListener = await onAction((event) => {
      void (async () => {
        const source = event.notification?.extra.source;
        const sessionId = event.notification?.extra.sessionId;
        if (typeof source === "string" && typeof sessionId === "string") {
          const matched = sessions.value.find(
            (item) => item.source === source && item.session_id === sessionId,
          );
          const result = await api.openSession({ source, session_id: sessionId });
          if (!result.ok) {
            if (matched?.supports_open) {
              pushToast(result.message || t(locale.value, "err_open_failed_kept"), "warning");
            }
            await api.showPanel();
          }
          await refreshSessions();
        } else {
          await api.showPanel();
        }
      })();
    });
  } catch {}
}

onMounted(async () => {
  await Promise.all([refreshSessions(), refreshQuotas(), refreshPreferences()]);
  await fitPanelHeight();
  unlisteners.push(
    await listen("sessions-updated", () => {
      void refreshSessions();
    }),
  );
  unlisteners.push(await listen("source-status-updated", refreshQuotas));
  unlisteners.push(await listen("preferences-updated", refreshPreferences));
  unlisteners.push(await listen<SessionView>("task-completed", (event) => {
    void notifyResult(event.payload);
  }));
  unlisteners.push(await listen<SessionView>("task-waiting", (event) => {
    void notifyWaiting(event.payload);
  }));
  unlisteners.push(
    await listen("panel-opened", async () => {
      quotaStripRef.value?.resetHover();
      startClock();
      await Promise.all([refreshSessions(), refreshQuotas(), refreshPreferences()]);
      await fitPanelHeight();
    }),
  );
  unlisteners.push(
    await listen("panel-closed", () => {
      quotaStripRef.value?.resetHover();
      (document.activeElement as HTMLElement | null)?.blur?.();
      stopClock();
    }),
  );
  await setupNotifications();
  quotaTimer = setInterval(() => {
    void refreshQuotas();
  }, 60_000);
  window.addEventListener("keydown", onKeydown);
});

onUnmounted(() => {
  unlisteners.forEach((unlisten) => unlisten());
  unlisteners = [];
  if (notificationListener) void notificationListener.unregister();
  stopClock();
  if (quotaTimer) clearInterval(quotaTimer);
  window.removeEventListener("keydown", onKeydown);
});
</script>

<template>
  <main ref="panelRef" class="panel">
    <QuotaStrip
      v-if="showQuotaStrip"
      ref="quotaStripRef"
      :items="quotas"
      :sessions="sessions"
      :now="now"
      :compact="isCompactPanel || sessions.length === 0"
      :compact-panel="isCompactPanel"
      :hover-mode="preferences?.quota_hover_mode ?? 'inline'"
      :columns="preferences?.quota_columns ?? 4"
      :hidden-sources="hiddenSources"
      :source-order="preferences?.quota_source_order ?? []"
      :locale="locale"
      @open-source-session="openSession"
      @reorder="saveQuotaOrder"
    />

    <section
      v-if="showSessionList"
      class="list"
      :aria-label="t(locale, 'panel_aria_list')"
    >
      <div class="list-content">
        <div v-if="sessions.length === 0" class="empty">
          <p class="empty-title">{{ t(locale, "panel_empty") }}</p>
        </div>
        <SessionRow
          v-for="session in sessions"
          v-else
          :key="`${session.source}:${session.session_id}`"
          :session="session"
          :busy="busy"
          :now="now"
          :locale="locale"
          @open="openSession"
          @dismiss="dismissSession"
        />
      </div>
    </section>

    <footer class="panel-footer">
      <button class="settings-row" type="button" @click="openSettings">
        <AppIcon class="gear" name="gear" />
        <span>{{ t(locale, "panel_settings") }}</span>
      </button>
    </footer>

    <ToastHost placement="panel" />
  </main>
</template>
