<script setup lang="ts">
import { computed, ref } from "vue";
import type { QuotaItem, QuotaWindow } from "../lib/api";
import { formatCountdown } from "../lib/time";
import QuotaGlyph from "./QuotaGlyph.vue";

const props = defineProps<{
  items: QuotaItem[];
  now: number;
  compact?: boolean;
}>();

const RING_R = 22.5;

function polarToCartesian(deg: number, r = RING_R): { x: number; y: number } {
  const rad = (deg * Math.PI) / 180;
  return {
    x: Number((27 + r * Math.cos(rad)).toFixed(3)),
    y: Number((27 + r * Math.sin(rad)).toFixed(3)),
  };
}

function arcPath(
  startDeg: number,
  endDeg: number,
  sweepFlag: 0 | 1,
  largeArc: 0 | 1,
  r = RING_R,
): string {
  const start = polarToCartesian(startDeg, r);
  const end = polarToCartesian(endDeg, r);
  return `M ${start.x} ${start.y} A ${r} ${r} 0 ${largeArc} ${sweepFlag} ${end.x} ${end.y}`;
}

const TOP_ARC_PATH = arcPath(-48, -132, 0, 0);
const MAIN_ARC_PATH = arcPath(-30, 210, 1, 1);

function clampPercent(percent: number): number {
  return Math.max(0, Math.min(100, percent));
}

const hoveredSource = ref<string | null>(null);
const hoveredIndex = ref<number | null>(null);

const hoveredItem = computed(() =>
  props.items.find((item) => item.source === hoveredSource.value) ?? null,
);

const popoverAlignClass = computed(() => {
  const idx = hoveredIndex.value;
  const count = props.items.length;
  if (idx === null || count <= 1) return "align-center";
  if (idx === 0) return "align-left";
  if (idx === count - 1) return "align-right";
  return "align-center";
});

function setHover(item: QuotaItem | null, index: number | null) {
  hoveredSource.value = item?.source ?? null;
  hoveredIndex.value = index;
}

function clearHover(source: string) {
  if (hoveredSource.value === source) {
    hoveredSource.value = null;
    hoveredIndex.value = null;
  }
}

function singleWindowPercent(item: QuotaItem): number {
  const win = item.outer ?? item.inner;
  return win ? clampPercent(win.remaining_percent) : 0;
}

function windowValue(window: QuotaWindow): string {
  const pct = `${Math.round(window.remaining_percent)}%`;
  if (window.resets_at && window.resets_at > props.now) {
    return `${pct} · ${formatCountdown(window.resets_at, props.now)}`;
  }
  return pct;
}

function weeklyResetCaption(item: QuotaItem): string | null {
  const target =
    item.outer?.resets_at && item.outer.resets_at > props.now
      ? item.outer.resets_at
      : null;
  if (!target) return null;
  return formatCountdown(target, props.now);
}

function splitExtraLine(line: string): { label: string; value: string } {
  const idx = line.indexOf("|");
  if (idx < 0) return { label: "", value: line };
  return {
    label: line.slice(0, idx),
    value: line.slice(idx + 1),
  };
}

const RING_VAR_MAP: Record<string, string> = {
  codex: "var(--ring-codex)",
  antigravity: "var(--ring-antigravity)",
  workbuddy: "var(--ring-workbuddy)",
  qoder: "var(--ring-qoder)",
  "kimi-code": "var(--ring-kimi-code)",
  claude: "var(--ring-claude)",
};

const WARN_THRESHOLD = 30;

function ringColor(item: QuotaItem): string {
  return RING_VAR_MAP[item.source] ?? item.brand_color;
}

function arcStroke(item: QuotaItem, percent: number): string {
  const clamped = clampPercent(percent);
  if (clamped <= WARN_THRESHOLD) {
    const redRatio = Math.round(((WARN_THRESHOLD - clamped) / WARN_THRESHOLD) * 100);
    return `color-mix(in srgb, var(--ring-crit) ${redRatio}%, var(--ring-warn))`;
  }
  return ringColor(item);
}
</script>

<template>
  <div class="quota-strip-wrap" :class="{ 'no-list': compact }">
    <section
      class="quota-strip"
      :class="{ centered: items.length <= 3 }"
      aria-label="模型额度状态"
    >
      <div
        v-for="(item, index) in items"
        :key="item.source"
        class="quota-item"
        tabindex="0"
        :aria-label="item.label"
        @mouseenter="setHover(item, index)"
        @mouseleave="clearHover(item.source)"
        @focus="setHover(item, index)"
        @blur="clearHover(item.source)"
      >
        <div class="quota-ring">
          <svg class="quota-ring-svg" viewBox="0 0 54 54" aria-hidden="true">
            <template v-if="item.mode === 'usage_counter'">
              <circle
                class="quota-track-counter"
                cx="27"
                cy="27"
                :r="RING_R"
                stroke-width="4.6"
                :stroke="ringColor(item)"
              />
            </template>
            <template v-else-if="item.inner && item.outer">
              <path
                class="quota-track"
                :d="TOP_ARC_PATH"
                stroke-width="4.6"
                :stroke="ringColor(item)"
              />
              <path
                v-if="clampPercent(item.inner.remaining_percent) > 0"
                class="quota-arc quota-arc-short"
                :d="TOP_ARC_PATH"
                pathLength="100"
                stroke-width="4.6"
                :stroke="arcStroke(item, item.inner.remaining_percent)"
                stroke-dasharray="100"
                :stroke-dashoffset="100 - clampPercent(item.inner.remaining_percent)"
              />
              <path
                class="quota-track"
                :d="MAIN_ARC_PATH"
                stroke-width="4.6"
                :stroke="ringColor(item)"
              />
              <path
                v-if="clampPercent(item.outer.remaining_percent) > 0"
                class="quota-arc"
                :d="MAIN_ARC_PATH"
                pathLength="100"
                stroke-width="4.6"
                :stroke="arcStroke(item, item.outer.remaining_percent)"
                stroke-dasharray="100"
                :stroke-dashoffset="100 - clampPercent(item.outer.remaining_percent)"
              />
            </template>
            <template v-else>
              <circle
                class="quota-track"
                cx="27"
                cy="27"
                :r="RING_R"
                stroke-width="4.6"
                :stroke="ringColor(item)"
              />
              <circle
                v-if="singleWindowPercent(item) > 0"
                class="quota-arc"
                cx="27"
                cy="27"
                :r="RING_R"
                pathLength="100"
                stroke-width="4.6"
                :stroke="arcStroke(item, singleWindowPercent(item))"
                stroke-dasharray="100"
                :stroke-dashoffset="100 - singleWindowPercent(item)"
                transform="rotate(-90 27 27)"
              />
            </template>
          </svg>
          <QuotaGlyph class="quota-center-glyph" :source="item.source" />
        </div>
        <span class="quota-reset" :class="{ muted: !weeklyResetCaption(item) }">
          {{ weeklyResetCaption(item) ?? "已满" }}
        </span>
      </div>
    </section>

    <div
      v-if="hoveredItem"
      class="quota-popover"
      :class="[popoverAlignClass, { compact }]"
      role="tooltip"
    >
      <div class="quota-popover-head">
        <span
          class="quota-popover-dot"
          :style="{ background: ringColor(hoveredItem) }"
        ></span>
        <span class="quota-popover-title">{{ hoveredItem.label }}</span>
      </div>
      <div v-if="hoveredItem.inner" class="quota-popover-row">
        <span class="quota-popover-key">{{ hoveredItem.inner.label }}</span>
        <span class="quota-popover-val">{{ windowValue(hoveredItem.inner) }}</span>
      </div>
      <div v-if="hoveredItem.outer" class="quota-popover-row">
        <span class="quota-popover-key">{{ hoveredItem.outer.label }}</span>
        <span class="quota-popover-val">{{ windowValue(hoveredItem.outer) }}</span>
      </div>
      <div
        v-for="line in hoveredItem.extra_lines"
        :key="line"
        class="quota-popover-row"
      >
        <span class="quota-popover-key">{{ splitExtraLine(line).label }}</span>
        <span class="quota-popover-val">{{ splitExtraLine(line).value }}</span>
      </div>
    </div>
  </div>
</template>
