<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { disable, enable, isEnabled } from "@tauri-apps/plugin-autostart";
import {
  isPermissionGranted,
  requestPermission,
} from "@tauri-apps/plugin-notification";
import AppIcon, { type IconName } from "./components/AppIcon.vue";
import SourceIcon from "./components/SourceIcon.vue";
import ToggleRow from "./components/ToggleRow.vue";
import {
  api,
  applyDocumentTheme,
  type AppStatus,
  type BooleanPreferenceKey,
  type Preferences,
  type SettingsSection,
  type SourceStatus,
  type ThemeMode,
} from "./lib/api";
import { formatRelative } from "./lib/time";

const tabs: { id: SettingsSection; label: string; icon: IconName }[] = [
  { id: "general", label: "通用", icon: "gear" },
  { id: "notifications", label: "通知", icon: "bell" },
  { id: "sources", label: "来源", icon: "sources" },
];

const initialSection = new URLSearchParams(window.location.search).get("section");
const section = ref<SettingsSection>(
  tabs.some((tab) => tab.id === initialSection)
    ? (initialSection as SettingsSection)
    : "general",
);
const status = ref<AppStatus | null>(null);
const preferences = ref<Preferences>({
  show_unread_count: false,
  notifications_enabled: false,
  notification_sound: false,
  show_excerpt_in_notification: true,
  theme: "system",
});
const themeOptions: { id: ThemeMode; label: string }[] = [
  { id: "system", label: "跟随系统" },
  { id: "light", label: "浅色" },
  { id: "dark", label: "深色" },
];
const autostartEnabled = ref(false);
const selectedSource = ref<string | null>(null);
const showAddMenu = ref(false);
const busy = ref(false);
const message = ref("");
const messageTone = ref<"info" | "error">("info");

let unlisteners: UnlistenFn[] = [];

const sources = computed(() => status.value?.sources ?? []);
const enabledSources = computed(() => sources.value.filter((source) => source.enabled));
const availableSources = computed(() => sources.value.filter((source) => !source.enabled));
const activeSource = computed(() =>
  sources.value.find((source) => source.source === selectedSource.value),
);

function setMessage(value: string, tone: "info" | "error" = "info") {
  message.value = value;
  messageTone.value = tone;
}

function navigate(value: SettingsSection) {
  section.value = value;
  showAddMenu.value = false;
  if (value !== "sources") selectedSource.value = null;
  setMessage("");
}

function connectionLabel(source: SourceStatus) {
  if (!source.supports_completion) return source.installed ? "已安装" : "未安装";
  if (!source.installed) return "未安装";
  if (source.issue) return "需要处理";
  if (!source.configured) return "未连接";
  if (source.update_available) return "可更新";
  if (!source.verified_current) return "等待验证";
  return "已验证";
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
  return source.last_event_at ? formatRelative(source.last_event_at) : "暂无";
}

async function refresh() {
  try {
    status.value = await api.appStatus();
  } catch (error) {
    setMessage(`读取来源状态失败：${String(error)}`, "error");
  }
}

async function checkSources() {
  busy.value = true;
  setMessage("");
  try {
    status.value = await api.appStatus();
    setMessage("来源健康检查已完成。");
  } catch (error) {
    setMessage(`来源检查失败：${String(error)}`, "error");
  } finally {
    busy.value = false;
  }
}

async function refreshPreferences() {
  try {
    preferences.value = await api.preferences();
    applyDocumentTheme(preferences.value.theme);
  } catch (error) {
    setMessage(`读取偏好失败：${String(error)}`, "error");
  }
}

async function install(source: SourceStatus) {
  busy.value = true;
  setMessage("");
  try {
    status.value = await api.installSource(source.source);
    setMessage(
      source.source === "codex"
        ? "ChatGPT 配置已写入。如出现提示，请重新信任 Irisport hooks，然后发送一次任务。"
        : source.source === "workbuddy"
          ? "WorkBuddy 配置已写入。请开始一个新会话，并发送一次任务验证 hooks。"
          : source.source === "antigravity"
            ? "Antigravity 配置已写入。请开始一个新会话，并发送一次任务验证 hooks。"
            : source.source === "qoder"
              ? "Qoder 配置已写入。请开始一个新会话，并发送一次任务验证 hooks。"
              : source.source === "claude"
                ? "Claude 配置已写入。请开始一个新会话，并发送一次任务验证 hooks。"
                : "Kimi Code 配置已写入。请开始一个新会话，让 hooks 生效。",
    );
  } catch (error) {
    setMessage(`连接失败：${String(error)}`, "error");
  } finally {
    busy.value = false;
  }
}

async function uninstall(source: SourceStatus) {
  busy.value = true;
  setMessage("");
  try {
    status.value = await api.uninstallSource(source.source);
    setMessage(`已断开 ${source.label}，其他 hooks 未被修改。`);
  } catch (error) {
    setMessage(`断开失败：${String(error)}`, "error");
  } finally {
    busy.value = false;
  }
}

async function addSource(source: SourceStatus) {
  busy.value = true;
  setMessage("");
  try {
    status.value = await api.enableSource(source.source);
    showAddMenu.value = false;
    selectedSource.value = source.source;
  } catch (error) {
    setMessage(`添加失败：${String(error)}`, "error");
  } finally {
    busy.value = false;
  }
}

async function removeSource(source: SourceStatus) {
  busy.value = true;
  setMessage("");
  try {
    status.value = await api.disableSource(source.source);
    selectedSource.value = null;
    setMessage(`已从列表移除 ${source.label}，可在右上角「+ 添加」重新加入。`);
  } catch (error) {
    setMessage(`移除失败：${String(error)}`, "error");
  } finally {
    busy.value = false;
  }
}

async function openSource(source: SourceStatus) {
  try {
    await api.openSource(source.source);
  } catch (error) {
    setMessage(`无法打开 ${source.label}：${String(error)}`, "error");
  }
}

type RevealTarget =
  | "app-data"
  | "codex-hooks"
  | "kimi-config"
  | "workbuddy-hooks"
  | "antigravity-hooks"
  | "qoder-hooks"
  | "claude-hooks";

const sourceRevealTargets: Record<string, RevealTarget> = {
  codex: "codex-hooks",
  "kimi-code": "kimi-config",
  workbuddy: "workbuddy-hooks",
  antigravity: "antigravity-hooks",
  qoder: "qoder-hooks",
  claude: "claude-hooks",
};

function revealTarget(source: string): RevealTarget | null {
  return sourceRevealTargets[source] ?? null;
}

async function reveal(target: RevealTarget) {
  try {
    await api.revealPath(target);
  } catch (error) {
    setMessage(`无法在 Finder 中显示：${String(error)}`, "error");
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
    setMessage(`保存设置失败：${String(error)}`, "error");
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
    setMessage(`保存外观设置失败：${String(error)}`, "error");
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
    setMessage(`登录启动设置失败：${String(error)}`, "error");
  } finally {
    busy.value = false;
  }
}

async function setNotifications(value: boolean) {
  try {
    if (value) {
      let granted = await isPermissionGranted();
      if (!granted) {
        granted = (await requestPermission()) === "granted";
      }
      if (!granted) {
        setMessage("系统通知权限未开启。可在 macOS 设置 → 通知 → Irisport 中允许。", "error");
        return;
      }
    }
    await savePreference("notifications_enabled", value);
  } catch (error) {
    setMessage(`系统通知设置失败：${String(error)}`, "error");
  }
}

onMounted(async () => {
  await Promise.all([refresh(), refreshPreferences()]);
  try {
    autostartEnabled.value = await isEnabled();
  } catch (error) {
    setMessage(`读取登录启动状态失败：${String(error)}`, "error");
  }
  unlisteners.push(await listen("source-status-updated", refresh));
  unlisteners.push(await listen("preferences-updated", refreshPreferences));
  unlisteners.push(
    await listen<string>("settings-navigate", (event) => {
      if (tabs.some((tab) => tab.id === event.payload)) {
        navigate(event.payload as SettingsSection);
      }
    }),
  );
});

onUnmounted(() => {
  unlisteners.forEach((unlisten) => unlisten());
  unlisteners = [];
});
</script>

<template>
  <main class="settings-page">
    <nav class="settings-tabs" aria-label="设置分类" role="tablist">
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
      <p v-if="message" class="settings-message" :class="messageTone" role="status">
        {{ message }}
      </p>

      <section v-if="section === 'general'" class="settings-section" role="tabpanel">
        <div class="settings-list">
          <div class="settings-item theme-row">
            <span class="toggle-label">外观</span>
            <div class="theme-segmented" role="radiogroup" aria-label="外观">
              <button
                v-for="opt in themeOptions"
                :key="opt.id"
                class="theme-option"
                :class="{ active: preferences.theme === opt.id }"
                type="button"
                role="radio"
                :aria-checked="preferences.theme === opt.id"
                @click="saveTheme(opt.id)"
              >
                {{ opt.label }}
              </button>
            </div>
          </div>
          <ToggleRow
            label="登录时启动"
            :model-value="autostartEnabled"
            :disabled="busy"
            @change="setAutostart"
          />
          <ToggleRow
            label="显示未读数量"
            :model-value="preferences.show_unread_count"
            @change="savePreference('show_unread_count', $event)"
          />
        </div>
        <div class="settings-list compact-list">
          <div class="settings-item">
            <span>运行平台</span>
            <span>macOS</span>
          </div>
          <div class="settings-item">
            <span>界面语言</span>
            <span>简体中文</span>
          </div>
          <div class="settings-item">
            <span>应用数据</span>
            <button class="button secondary" @click="reveal('app-data')">在 Finder 中显示</button>
          </div>
        </div>
      </section>

      <section v-else-if="section === 'notifications'" class="settings-section" role="tabpanel">
        <div class="settings-list">
          <ToggleRow
            label="完成时显示系统通知"
            :model-value="preferences.notifications_enabled"
            @change="setNotifications"
          />
          <ToggleRow
            label="播放通知声音"
            :model-value="preferences.notification_sound"
            :disabled="!preferences.notifications_enabled"
            @change="savePreference('notification_sound', $event)"
          />
          <ToggleRow
            label="在通知中显示任务摘录"
            :model-value="preferences.show_excerpt_in_notification"
            :disabled="!preferences.notifications_enabled"
            @change="savePreference('show_excerpt_in_notification', $event)"
          />
        </div>
      </section>

      <section v-else class="settings-section" role="tabpanel">
        <template v-if="!activeSource">
          <div v-if="availableSources.length > 0" class="sources-toolbar">
            <div class="add-source-wrap">
              <button
                class="button add-source-button"
                type="button"
                :disabled="busy"
                @click="showAddMenu = !showAddMenu"
              >
                <AppIcon name="plus" />
                <span>添加</span>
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
                    <span class="item-title">{{ source.label }}</span>
                    <span class="item-sub">{{ source.installed ? "本机已安装" : "未检测到应用" }}</span>
                  </span>
                </button>
              </div>
            </div>
          </div>
          <div v-if="enabledSources.length > 0" class="settings-list source-list">
            <button
              v-for="source in enabledSources"
              :key="source.source"
              class="source-row"
              type="button"
              @click="selectedSource = source.source; showAddMenu = false"
            >
              <SourceIcon :source="source.source" />
              <span class="source-copy">
                <span class="item-title">{{ source.label }}</span>
              </span>
              <span class="source-state" :class="connectionTone(source)">
                <span class="dot"></span>{{ connectionLabel(source) }}
              </span>
              <AppIcon class="row-chevron" name="chevron-right" />
            </button>
          </div>
          <div v-else class="settings-list empty-sources">
            <p class="empty-sources-text">暂无已启用的来源，点右上角「+ 添加」。</p>
          </div>
        </template>

        <template v-else>
          <button class="back-button" type="button" @click="selectedSource = null">
            <AppIcon name="chevron-left" />所有来源
          </button>
          <header class="source-detail-head">
            <SourceIcon :source="activeSource.source" />
            <div>
              <h1>{{ activeSource.label }}</h1>
              <span class="source-state" :class="connectionTone(activeSource)">
                <span class="dot"></span>{{ connectionLabel(activeSource) }}
              </span>
            </div>
          </header>

          <div class="settings-list compact-list">
            <div class="settings-item">
              <span>完成结果</span>
              <span>{{ activeSource.supports_completion ? "支持自动接收" : "等待官方事件接口" }}</span>
            </div>
            <div class="settings-item">
              <span>原会话回跳</span>
              <span>{{ activeSource.supports_open ? "支持" : "暂不支持" }}</span>
            </div>
            <div class="settings-item">
              <span>已读方式</span>
              <span>{{ activeSource.supports_auto_read ? "原应用已读状态" : "不可用" }}</span>
            </div>
          </div>

          <template v-if="activeSource.supports_completion">
            <h2 class="group-title">接入状态</h2>
            <div class="settings-list compact-list">
              <div class="settings-item"><span>配置</span><span>{{ activeSource.configured ? "已写入" : "未写入" }}</span></div>
              <div class="settings-item"><span>Hook 程序</span><span>{{ activeSource.runtime_ready ? "存在且可执行" : "缺失或不可执行" }}</span></div>
              <div class="settings-item"><span>接入验证</span><span>{{ activeSource.verified_current ? "当前配置已收到真实事件" : "等待当前配置的真实事件" }}</span></div>
              <div class="settings-item"><span>最近事件</span><span>{{ lastEvent(activeSource) }}</span></div>
              <div class="settings-item"><span>本次检查</span><span>{{ formatRelative(activeSource.checked_at) }}</span></div>
              <div class="settings-item"><span>未通过校验</span><span>{{ activeSource.rejected_count }}</span></div>
            </div>
          </template>

          <div class="source-detail-actions">
            <button
              v-if="activeSource.supports_completion"
              class="button"
              :disabled="busy"
              @click="checkSources"
            >
              重新检查
            </button>
            <button
              v-if="activeSource.supports_completion && !activeSource.configured"
              class="button primary"
              :disabled="busy || !activeSource.installed"
              @click="install(activeSource)"
            >
              连接 {{ activeSource.label }}
            </button>
            <button
              v-if="activeSource.update_available"
              class="button primary"
              :disabled="busy"
              @click="install(activeSource)"
            >
              更新 Hooks
            </button>
            <button
              v-if="activeSource.supports_completion && activeSource.configured"
              class="button"
              :disabled="busy"
              @click="uninstall(activeSource)"
            >
              断开连接
            </button>
            <button class="button" :disabled="!activeSource.installed" @click="openSource(activeSource)">
              {{ activeSource.source === 'codex' ? '打开 ChatGPT 设置' : `打开 ${activeSource.label}` }}
            </button>
            <button
              v-if="revealTarget(activeSource.source)"
              class="button"
              @click="revealSourceConfig(activeSource.source)"
            >
              显示配置
            </button>
            <button class="button secondary" :disabled="busy" @click="removeSource(activeSource)">
              从列表移除
            </button>
          </div>
          <p v-if="activeSource.issue" class="settings-note warn">
            {{ activeSource.issue }}
          </p>
          <p v-if="activeSource.update_available" class="settings-note">
            有新的任务状态规则，更新后请在原应用重新信任 hooks。
          </p>
          <p v-if="!activeSource.installed" class="settings-note warn">
            未检测到 {{ activeSource.label }} 应用。
          </p>
          <p v-else-if="activeSource.configured && !activeSource.verified_current" class="settings-note warn">
            尚未收到真实事件，请新开会话发送一次任务。
          </p>
        </template>
      </section>
    </div>

    <footer class="settings-footer">
      <span>Irisport {{ status?.version ?? "0.1.0" }}</span>
    </footer>
  </main>
</template>
