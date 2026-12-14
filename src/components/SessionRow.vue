<script setup lang="ts">
import { computed } from "vue";
import type { Locale, SessionView } from "../lib/api";
import { t } from "../lib/i18n";
import { formatDuration } from "../lib/time";
import SourceIcon from "./SourceIcon.vue";

const props = withDefaults(
  defineProps<{
    session: SessionView;
    busy: boolean;
    now: number;
    locale?: Locale;
  }>(),
  {
    locale: "zh-CN",
  },
);

const emit = defineEmits<{
  open: [session: SessionView];
  dismiss: [session: SessionView];
}>();

const title = computed(() => {
  const sessionTitle = props.session.session_title?.trim();
  if (sessionTitle) return sessionTitle;
  const excerpt = props.session.prompt_excerpt?.trim();
  return excerpt || t(props.locale, "task_fallback_title");
});

const workTime = computed(() => {
  const start = props.session.last_prompt_at ?? props.session.updated_at;
  const end = props.session.pending
    ? props.now
    : props.session.last_result_at ?? props.session.updated_at;
  return formatDuration(end - start);
});

const dotClass = computed(() => ({
  pending: props.session.pending,
  waiting: props.session.state === "waiting",
  done: props.session.state === "completed",
  failed: props.session.state === "failed",
  interrupted: props.session.state === "interrupted",
}));

const canOpen = computed(() => props.session.supports_open);
const actionLabel = computed(() =>
  props.session.pending
    ? t(props.locale, "action_focus_app")
    : t(props.locale, "action_open_result"),
);
</script>

<template>
  <div class="session-row">
    <component
      :is="canOpen ? 'button' : 'div'"
      class="session"
      :class="{ unread: session.unread, busy, pending: session.pending, static: !canOpen }"
      :type="canOpen ? 'button' : undefined"
      :disabled="canOpen ? busy : undefined"
      :aria-label="canOpen ? `${actionLabel}：${session.source_label}，${title}，工作时间 ${workTime}` : undefined"
      @click="canOpen && emit('open', session)"
    >
      <SourceIcon :source="session.source" />
      <span class="session-main">
        <span class="session-top">
          <span class="source">
            <span
              v-if="session.unread || session.pending"
              class="unread-dot"
              :class="dotClass"
            ></span>
            {{ session.source_label }}
          </span>
          <span class="work-time">{{ workTime }}</span>
        </span>
        <span class="session-title">{{ title }}</span>
      </span>
    </component>
    <button
      v-if="session.can_dismiss"
      class="session-dismiss"
      type="button"
      :disabled="busy"
      :aria-label="t(locale, 'dismiss_one')"
      :title="t(locale, 'dismiss_one')"
      @click.stop="emit('dismiss', session)"
    >
      <svg viewBox="0 0 12 12" fill="none" aria-hidden="true">
        <path
          d="M3 3L9 9M9 3L3 9"
          stroke="currentColor"
          stroke-width="1.4"
          stroke-linecap="round"
        />
      </svg>
    </button>
  </div>
</template>
