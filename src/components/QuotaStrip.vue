<script setup lang="ts">
import { computed, ref } from "vue";
import type { Locale, QuotaHoverMode, QuotaItem, QuotaWindow, SessionView } from "../lib/api";
import { t, translateWindowLabel } from "../lib/i18n";
import { formatCountdown, formatDuration } from "../lib/time";
import QuotaGlyph from "./QuotaGlyph.vue";

const props = withDefaults(
  defineProps<{
    items: QuotaItem[];
    sessions?: SessionView[];
    now: number;
    compact?: boolean;
    compactPanel?: boolean;
    hoverMode?: QuotaHoverMode;
    locale?: Locale;
  }>(),
  {
    sessions: () => [],
    compact: false,
    compactPanel: false,
    hoverMode: "inline",
    locale: "zh-CN",
  },
);

const emit = defineEmits<{
  "open-source-session": [session: SessionView];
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

const sessionsBySource = computed(() => {
  const map = new Map<string, SessionView[]>();
  for (const session of props.sessions) {
    const bucket = map.get(session.source);
    if (bucket) {
      bucket.push(session);
    } else {
      map.set(session.source, [session]);
    }
  }
  return map;
});

const displayItems = computed<QuotaItem[]>(() => {
  const list = [...props.items];
  if (!props.compactPanel) return list;
  const present = new Set(list.map((item) => item.source));
  for (const session of props.sessions) {
    if (present.has(session.source)) continue;
    present.add(session.source);
    list.push({
      source: session.source,
      label: session.source_label,
      brand_color: "#8E8E93",
      mode: "usage_counter",
      inner: null,
      outer: null,
      usage_label: null,
      detail: null,
      extra_groups: [],
      updated_at: session.updated_at,
    });
  }
  return list;
});

type BadgeInfo = {
  count: number;
  tone: "waiting" | "done" | "running";
} | null;

function badgeFor(source: string): BadgeInfo {
  if (!props.compactPanel) return null;
  const list = sessionsBySource.value.get(source);
  if (!list || list.length === 0) return null;
  let waitingCount = 0;
  let unreadCount = 0;
  let runningCount = 0;
  for (const session of list) {
    if (session.state === "waiting") waitingCount += 1;
    else if (session.unread && session.state !== "running") unreadCount += 1;
    else if (session.state === "running") runningCount += 1;
  }
  const alertCount = waitingCount + unreadCount;
  if (alertCount > 0) {
    return { count: alertCount, tone: waitingCount > 0 ? "waiting" : "done" };
  }
  if (runningCount > 0) {
    return { count: 0, tone: "running" };
  }
  return null;
}

function primarySession(source: string): SessionView | null {
  const list = sessionsBySource.value.get(source);
  if (!list || list.length === 0) return null;
  return (
    list.find((s) => s.state === "waiting") ??
    list.find((s) => s.unread && s.state !== "running") ??
    list.find((s) => s.state === "running") ??
    list[0]
  );
}

function handleItemClick(source: string) {
  if (!props.compactPanel) return;
  const target = primarySession(source);
  if (target) emit("open-source-session", target);
}

function sessionTitle(session: SessionView): string {
  return (
    session.session_title?.trim() ||
    session.prompt_excerpt?.trim() ||
    t(props.locale, "task_fallback_title")
  );
}

function sessionDuration(session: SessionView): string {
  const start = session.last_prompt_at ?? session.updated_at;
  const end = session.pending
    ? props.now
    : session.last_result_at ?? session.updated_at;
  return formatDuration(end - start);
}

const hoveredSource = ref<string | null>(null);
const hoveredIndex = ref<number | null>(null);

const hoveredItem = computed(
  () =>
    displayItems.value.find((item) => item.source === hoveredSource.value) ??
    null,
);

const hoveredSessions = computed(() => {
  if (!props.compactPanel || !hoveredItem.value) return [];
  return (sessionsBySource.value.get(hoveredItem.value.source) ?? []).slice(0, 2);
});

const popoverAlignClass = computed(() => {
  const idx = hoveredIndex.value;
  const total = displayItems.value.length;
  const cols = total > 4 ? 4 : total;
  if (idx === null || cols <= 1) return "align-center";
  const col = total > 4 ? idx % 4 : idx;
  if (col === 0) return "align-left";
  if (col === cols - 1) return "align-right";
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

function resetHover() {
  hoveredSource.value = null;
  hoveredIndex.value = null;
}

function onItemFocus(event: FocusEvent, item: QuotaItem, index: number) {
  const el = event.currentTarget as HTMLElement | null;
  if (el?.matches(":focus-visible")) {
    setHover(item, index);
  }
}

defineExpose({ resetHover });

function singleWindowPercent(item: QuotaItem): number {
  const win = item.outer ?? item.inner;
  return win ? clampPercent(win.remaining_percent) : 0;
}

function windowValue(window: QuotaWindow): string {
  const pct = `${Math.round(window.remaining_percent)}%`;
  if (window.resets_at && window.resets_at > props.now) {
    return `${pct} · ${formatCountdown(window.resets_at, props.now, props.locale)}`;
  }
  return pct;
}

function weeklyResetCaption(item: QuotaItem): string | null {
  const target =
    item.outer?.resets_at && item.outer.resets_at > props.now
      ? item.outer.resets_at
      : null;
  if (!target) return null;
  return formatCountdown(target, props.now, props.locale);
}

function isQuotaBacked(item: QuotaItem): boolean {
  return item.mode !== "usage_counter";
}

function usageCaption(item: QuotaItem): string {
  if (item.usage_label) {
    if (item.detail === "credits_30d") {
      return t(props.locale, "quota_credits_val", { value: item.usage_label });
    }
    return item.usage_label;
  }
  return item.label;
}

function usageDetailLabel(item: QuotaItem): string | null {
  if (item.detail === "credits_30d") return t(props.locale, "quota_window_30d");
  if (item.detail === "tokens_24h") return t(props.locale, "quota_window_24h");
  return null;
}

function isWorking(source: string): boolean {
  return (sessionsBySource.value.get(source) ?? []).some((s) => s.state === "running");
}

function tipGeometry(startDeg: number, spanDeg: number, percent: number, maxLen: number) {
  const clamped = clampPercent(percent);
  const len = Math.min(maxLen, clamped);
  const gStart = startDeg + ((clamped - len) / 100) * spanDeg;
  const gEnd = startDeg + (clamped / 100) * spanDeg;
  const p1 = polarToCartesian(gStart);
  const p2 = polarToCartesian(gEnd);
  return {
    len,
    dashArray: `${len} 100`,
    dashOffset: len - clamped,
    x1: p1.x,
    y1: p1.y,
    x2: p2.x,
    y2: p2.y,
  };
}

function tipSoftTint(item: QuotaItem, percent: number, whiteWeight: number): string {
  return `color-mix(in srgb, #ffffff ${whiteWeight}%, ${arcStroke(item, percent)})`;
}

function tipSpecsFor(item: QuotaItem) {
  const specs: Array<{
    key: "inner" | "outer" | "single";
    id: string;
    percent: number;
    pace: "fast" | "slow";
    geom: ReturnType<typeof tipGeometry>;
  }> = [];
  if (!isWorking(item.source) || item.mode === "usage_counter") return specs;
  if (item.inner && item.outer) {
    const innerPct = clampPercent(item.inner.remaining_percent);
    if (innerPct > 0) {
      specs.push({
        key: "inner",
        id: `tip-grad-${item.source}-inner`,
        percent: innerPct,
        pace: "fast",
        geom: tipGeometry(-48, -84, innerPct, 22),
      });
    }
    const outerPct = clampPercent(item.outer.remaining_percent);
    if (outerPct > 0) {
      specs.push({
        key: "outer",
        id: `tip-grad-${item.source}-outer`,
        percent: outerPct,
        pace: "slow",
        geom: tipGeometry(-30, 240, outerPct, 5),
      });
    }
  } else {
    const singlePct = singleWindowPercent(item);
    if (singlePct > 0) {
      specs.push({
        key: "single",
        id: `tip-grad-${item.source}-single`,
        percent: singlePct,
        pace: "fast",
        geom: tipGeometry(0, 360, singlePct, 7),
      });
    }
  }
  return specs;
}

function findTipSpec(item: QuotaItem, key: "inner" | "outer" | "single") {
  return tipSpecsFor(item).find((spec) => spec.key === key) ?? null;
}

const RING_VAR_MAP: Record<string, string> = {
  codex: "var(--ring-codex)",
  antigravity: "var(--ring-antigravity)",
  workbuddy: "var(--ring-workbuddy)",
  qoder: "var(--ring-qoder)",
  "kimi-code": "var(--ring-kimi-code)",
  claude: "var(--ring-claude)",
  cursor: "var(--ring-cursor)",
  windsurf: "var(--ring-windsurf)",
  "gemini-cli": "var(--ring-gemini-cli)",
  copilot: "var(--ring-copilot)",
  opencode: "var(--ring-opencode)",
  pi: "var(--ring-pi)",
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

function isInlinePercentVisible(item: QuotaItem): boolean {
  return (
    props.hoverMode === "inline" &&
    item.mode !== "usage_counter" &&
    hoveredSource.value === item.source
  );
}

function metricColor(item: QuotaItem, percent: number): string | undefined {
  if (clampPercent(percent) <= WARN_THRESHOLD) {
    return arcStroke(item, percent);
  }
  return undefined;
}
</script>

<template>
  <div class="quota-strip-wrap" :class="{ 'no-list': compact }">
    <section
      class="quota-strip"
      :class="{ centered: displayItems.length <= 4, grid: displayItems.length > 4 }"
      :aria-label="t(locale, 'quota_aria_label')"
      @mouseleave="resetHover"
    >
      <div
        v-for="(item, index) in displayItems"
        :key="item.source"
        class="quota-item"
        :class="{ clickable: compactPanel && Boolean(primarySession(item.source)) }"
        tabindex="0"
        :aria-label="item.label"
        @click="handleItemClick(item.source)"
        @keydown.enter="handleItemClick(item.source)"
        @mouseenter="setHover(item, index)"
        @mouseleave="clearHover(item.source)"
        @focus="onItemFocus($event, item, index)"
        @blur="clearHover(item.source)"
      >
        <div class="quota-ring">
          <span
            v-if="item.mode === 'usage_counter'"
            class="quota-badge-disc"
            :class="{ working: isWorking(item.source) }"
            :style="{ '--badge-accent': ringColor(item) }"
            aria-hidden="true"
          />
          <svg v-else class="quota-ring-svg" viewBox="0 0 54 54" aria-hidden="true">
            <defs v-if="isWorking(item.source)">
              <linearGradient
                v-for="spec in tipSpecsFor(item)"
                :id="spec.id"
                :key="spec.id"
                gradientUnits="userSpaceOnUse"
                :x1="spec.geom.x1"
                :y1="spec.geom.y1"
                :x2="spec.geom.x2"
                :y2="spec.geom.y2"
              >
                <stop offset="0%" :stop-color="arcStroke(item, spec.percent)" stop-opacity="0" />
                <stop offset="60%" :stop-color="tipSoftTint(item, spec.percent, 52)" stop-opacity="0.55" />
                <stop offset="100%" :stop-color="tipSoftTint(item, spec.percent, 74)" stop-opacity="0.92" />
              </linearGradient>
            </defs>
            <template v-if="item.inner && item.outer">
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
                v-if="findTipSpec(item, 'inner')"
                class="quota-arc-tip"
                :class="findTipSpec(item, 'inner')!.pace"
                :d="TOP_ARC_PATH"
                pathLength="100"
                stroke-width="4.6"
                :stroke="`url(#${findTipSpec(item, 'inner')!.id})`"
                :stroke-dasharray="findTipSpec(item, 'inner')!.geom.dashArray"
                :stroke-dashoffset="findTipSpec(item, 'inner')!.geom.dashOffset"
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
              <path
                v-if="findTipSpec(item, 'outer')"
                class="quota-arc-tip"
                :class="findTipSpec(item, 'outer')!.pace"
                :d="MAIN_ARC_PATH"
                pathLength="100"
                stroke-width="4.6"
                :stroke="`url(#${findTipSpec(item, 'outer')!.id})`"
                :stroke-dasharray="findTipSpec(item, 'outer')!.geom.dashArray"
                :stroke-dashoffset="findTipSpec(item, 'outer')!.geom.dashOffset"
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
              <circle
                v-if="findTipSpec(item, 'single')"
                class="quota-arc-tip"
                :class="findTipSpec(item, 'single')!.pace"
                cx="27"
                cy="27"
                :r="RING_R"
                pathLength="100"
                stroke-width="4.6"
                :stroke="`url(#${findTipSpec(item, 'single')!.id})`"
                :stroke-dasharray="findTipSpec(item, 'single')!.geom.dashArray"
                :stroke-dashoffset="findTipSpec(item, 'single')!.geom.dashOffset"
                transform="rotate(-90 27 27)"
              />
            </template>
          </svg>
          <QuotaGlyph
            class="quota-center-glyph"
            :class="{ hidden: isInlinePercentVisible(item) }"
            :source="item.source"
          />
          <span
            v-if="hoverMode === 'inline' && item.mode !== 'usage_counter'"
            class="quota-center-metrics"
            :class="{
              visible: isInlinePercentVisible(item),
              dual: Boolean(item.inner && item.outer),
            }"
            aria-hidden="true"
          >
            <template v-if="item.inner && item.outer">
              <span
                class="quota-metric-sub"
                :style="{ color: metricColor(item, item.inner.remaining_percent) }"
              >
                {{ Math.round(clampPercent(item.inner.remaining_percent)) }}
              </span>
              <span
                class="quota-metric-main"
                :style="{ color: metricColor(item, item.outer.remaining_percent) }"
              >
                {{ Math.round(clampPercent(item.outer.remaining_percent)) }}
              </span>
            </template>
            <span
              v-else
              class="quota-metric-main"
              :style="{ color: metricColor(item, singleWindowPercent(item)) }"
            >
              {{ Math.round(singleWindowPercent(item)) }}
            </span>
          </span>
          <span
            v-if="badgeFor(item.source)?.count"
            class="quota-badge"
            :class="badgeFor(item.source)?.tone"
          >
            {{ badgeFor(item.source)!.count > 9 ? "9+" : badgeFor(item.source)!.count }}
          </span>
          <span
            v-else-if="badgeFor(item.source)?.tone === 'running'"
            class="quota-badge-dot"
          />
        </div>
        <span
          v-if="isQuotaBacked(item)"
          class="quota-reset"
          :class="{ muted: !weeklyResetCaption(item) }"
        >
          {{ weeklyResetCaption(item) ?? t(locale, "quota_full") }}
        </span>
        <span v-else class="quota-reset muted">
          {{ item.label }}
        </span>
      </div>
    </section>

    <Transition name="quota-pop">
      <div
        v-if="hoverMode === 'popover' && hoveredItem"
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
          <span class="quota-popover-key">{{ translateWindowLabel(locale, hoveredItem.inner.label) }}</span>
          <span class="quota-popover-val">{{ windowValue(hoveredItem.inner) }}</span>
        </div>
        <div v-if="hoveredItem.outer" class="quota-popover-row">
          <span class="quota-popover-key">{{ translateWindowLabel(locale, hoveredItem.outer.label) }}</span>
          <span class="quota-popover-val">{{ windowValue(hoveredItem.outer) }}</span>
        </div>
        <div
          v-if="hoveredItem.mode === 'usage_counter' && hoveredItem.usage_label && usageDetailLabel(hoveredItem)"
          class="quota-popover-row"
        >
          <span class="quota-popover-key">{{ usageDetailLabel(hoveredItem) }}</span>
          <span class="quota-popover-val">{{ usageCaption(hoveredItem) }}</span>
        </div>
        <div v-if="hoveredSessions.length > 0" class="quota-popover-tasks">
          <div
            v-for="session in hoveredSessions"
            :key="`${session.source}:${session.session_id}`"
            class="quota-popover-task"
          >
            <span
              class="unread-dot"
              :class="{
                pending: session.pending,
                waiting: session.state === 'waiting',
                done: session.state === 'completed',
              }"
            />
            <span class="quota-popover-task-title">{{ sessionTitle(session) }}</span>
            <span class="quota-popover-task-time">{{ sessionDuration(session) }}</span>
          </div>
        </div>
      </div>
    </Transition>
  </div>
</template>
