<script setup lang="ts">
import { dismissToast, pauseToast, resumeToast, useToasts } from "../lib/toast";

withDefaults(
  defineProps<{
    placement?: "settings" | "panel";
  }>(),
  {
    placement: "settings",
  },
);

const toasts = useToasts();
</script>

<template>
  <TransitionGroup
    name="toast"
    tag="div"
    class="toast-stack"
    :class="`placement-${placement}`"
    aria-live="polite"
    aria-atomic="false"
  >
    <div
      v-for="item in toasts"
      :key="item.id"
      class="toast-card"
      :class="`tone-${item.tone}`"
      :role="item.tone === 'error' || item.tone === 'warning' ? 'alert' : 'status'"
      @mouseenter="pauseToast(item.id)"
      @mouseleave="resumeToast(item.id)"
    >
      <span class="toast-icon" aria-hidden="true">
        <svg v-if="item.tone === 'success'" viewBox="0 0 16 16" fill="none">
          <circle cx="8" cy="8" r="6.5" stroke="currentColor" stroke-width="1.35" />
          <path
            d="M5.2 8.2L7.1 10.1L10.9 6.1"
            stroke="currentColor"
            stroke-width="1.45"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </svg>
        <svg v-else-if="item.tone === 'warning'" viewBox="0 0 16 16" fill="none">
          <path
            d="M7.15 2.75a.98.98 0 0 1 1.7 0l5.15 8.95a.98.98 0 0 1-.85 1.47H2.85a.98.98 0 0 1-.85-1.47l5.15-8.95Z"
            stroke="currentColor"
            stroke-width="1.3"
            stroke-linejoin="round"
          />
          <path
            d="M8 6.1v3.1M8 11.2h.01"
            stroke="currentColor"
            stroke-width="1.45"
            stroke-linecap="round"
          />
        </svg>
        <svg v-else-if="item.tone === 'error'" viewBox="0 0 16 16" fill="none">
          <circle cx="8" cy="8" r="6.5" stroke="currentColor" stroke-width="1.35" />
          <path
            d="M5.8 5.8L10.2 10.2M10.2 5.8L5.8 10.2"
            stroke="currentColor"
            stroke-width="1.45"
            stroke-linecap="round"
          />
        </svg>
        <svg v-else viewBox="0 0 16 16" fill="none">
          <circle cx="8" cy="8" r="6.5" stroke="currentColor" stroke-width="1.35" />
          <path
            d="M8 7.3v3.5M8 5.2h.01"
            stroke="currentColor"
            stroke-width="1.45"
            stroke-linecap="round"
          />
        </svg>
      </span>
      <span class="toast-text">{{ item.message }}</span>
      <button
        class="toast-close"
        type="button"
        aria-label="Close"
        @click="dismissToast(item.id)"
      >
        <svg viewBox="0 0 12 12" aria-hidden="true">
          <path
            d="M3 3L9 9M9 3L3 9"
            fill="none"
            stroke="currentColor"
            stroke-width="1.35"
            stroke-linecap="round"
          />
        </svg>
      </button>
    </div>
  </TransitionGroup>
</template>
