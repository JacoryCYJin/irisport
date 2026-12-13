<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, ref, watch } from "vue";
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
import {
  api,
  applyDocumentTheme,
  type Preferences,
  type QuotaItem,
  type SessionView,
} from "./lib/api";

const sessions = ref<SessionView[]>([]);
const quotas = ref<QuotaItem[]>([]);
const preferences = ref<Preferences | null>(null);
const busy = ref(false);
const message = ref("");
const messageTone = ref<"info" | "error">("info");
const panelRef = ref<HTMLElement | null>(null);
const now = ref(Date.now());

let unlisteners: UnlistenFn[] = [];
let notificationListener: { unregister: () => Promise<void> } | null = null;
let clockTimer: ReturnType<typeof setInterval> | null = null;
let quotaTimer: ReturnType<typeof setInterval> | null = null;

async function refreshSessions() {
  try {
    sessions.value = await api.listSessions();
  } catch (error) {
    setMessage(`读取列表失败：${String(error)}`, "error");
  }
}

async function refreshQuotas() {
  try {
    quotas.value = await api.listQuotas();
  } catch {}
}

async function refreshPreferences() {
  try {
    preferences.value = await api.preferences();
    applyDocumentTheme(preferences.value.theme);
  } catch (error) {
    setMessage(`读取偏好失败：${String(error)}`, "error");
  }
}

function setMessage(value: string, tone: "info" | "error" = "info") {
  message.value = value;
  messageTone.value = tone;
}

async function fitPanelHeight() {
  await nextTick();
  const panel = panelRef.value;
  if (!panel) return;
  const content = panel.querySelector<HTMLElement>(".list-content");
  const quotaStrip = panel.querySelector<HTMLElement>(".quota-strip-wrap");
  const footer = panel.querySelector<HTMLElement>(".panel-footer");
  const statusMessage = panel.querySelector<HTMLElement>(".message");
  if (!footer) return;
  const listHeight = content ? content.scrollHeight + 16 : 0;
  const target =
    listHeight +
    (quotaStrip?.offsetHeight ?? 0) +
    footer.offsetHeight +
    (statusMessage?.offsetHeight ?? 0) +
    2;
  try {
    await api.setPanelHeight(Math.round(Math.min(520, Math.max(96, target))));
  } catch {}
}

watch([sessions, quotas, message], () => {
  void fitPanelHeight();
});

async function openSession(session: SessionView) {
  if (busy.value) return;
  busy.value = true;
  try {
    const result = await api.openSession(session);
    if (!result.ok) {
      setMessage(result.message || "打开失败，提醒已保留。", "error");
    } else {
      setMessage("");
    }
    await refreshSessions();
  } catch (error) {
    setMessage(`打开失败，提醒已保留：${String(error)}`, "error");
  } finally {
    busy.value = false;
  }
}

async function dismissSession(session: SessionView) {
  if (busy.value) return;
  busy.value = true;
  try {
    await api.dismissSession(session);
    setMessage("");
    await refreshSessions();
  } catch (error) {
    setMessage(`清除任务失败：${String(error)}`, "error");
  } finally {
    busy.value = false;
  }
}

async function openSettings() {
  try {
    await api.openSettings();
    await api.hidePanel();
  } catch (error) {
    setMessage(`无法打开设置：${String(error)}`, "error");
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

async function notifyResult(session: SessionView) {
  try {
    const prefs = preferences.value;
    if (!prefs?.notifications_enabled || !(await isPermissionGranted())) return;
    const title = session.session_title?.trim() || session.prompt_excerpt?.trim() || "Agent 任务已完成";
    sendNotification({
      title: `${session.source_label} · ${title}`,
      body: prefs.show_excerpt_in_notification
        ? session.prompt_excerpt?.trim() || "新结果等待查看"
        : "新结果等待查看",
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
        actions: [{ id: "open", title: "查看结果" }],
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
              setMessage(result.message || "打开失败，提醒已保留。", "error");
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
      void Promise.all([refreshSessions(), refreshQuotas()]);
    }),
  );
  unlisteners.push(await listen("source-status-updated", refreshQuotas));
  unlisteners.push(await listen("preferences-updated", refreshPreferences));
  unlisteners.push(await listen<SessionView>("task-completed", (event) => {
    void notifyResult(event.payload);
  }));
  unlisteners.push(
    await listen("panel-opened", async () => {
      await Promise.all([refreshSessions(), refreshQuotas(), refreshPreferences()]);
      await fitPanelHeight();
    }),
  );
  await setupNotifications();
  clockTimer = setInterval(() => {
    now.value = Date.now();
  }, 1000);
  quotaTimer = setInterval(() => {
    void refreshQuotas();
  }, 60_000);
  window.addEventListener("keydown", onKeydown);
});

onUnmounted(() => {
  unlisteners.forEach((unlisten) => unlisten());
  unlisteners = [];
  if (notificationListener) void notificationListener.unregister();
  if (clockTimer) clearInterval(clockTimer);
  if (quotaTimer) clearInterval(quotaTimer);
  window.removeEventListener("keydown", onKeydown);
});
</script>

<template>
  <main ref="panelRef" class="panel">
    <QuotaStrip
      v-if="quotas.length > 0"
      :items="quotas"
      :now="now"
      :compact="sessions.length === 0"
    />

    <section
      v-if="sessions.length > 0 || quotas.length === 0"
      class="list"
      aria-label="Agent 任务与待查看结果"
    >
      <div class="list-content">
        <div v-if="sessions.length === 0" class="empty">
          <p class="empty-title">暂无待查看的结果</p>
        </div>
        <SessionRow
          v-for="session in sessions"
          v-else
          :key="`${session.source}:${session.session_id}`"
          :session="session"
          :busy="busy"
          :now="now"
          @open="openSession"
          @dismiss="dismissSession"
        />
      </div>
    </section>

    <p v-if="message" class="message" :class="messageTone" role="status">{{ message }}</p>

    <footer class="panel-footer">
      <button class="settings-row" type="button" @click="openSettings">
        <AppIcon class="gear" name="gear" />
        <span>设置</span>
      </button>
    </footer>
  </main>
</template>
