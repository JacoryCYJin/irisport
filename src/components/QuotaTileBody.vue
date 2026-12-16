<script setup lang="ts">
import type { Locale, QuotaItem } from "../lib/api";
import { t } from "../lib/i18n";
import { formatCountdown } from "../lib/time";
import QuotaGlyph from "./QuotaGlyph.vue";

const props = withDefaults(
  defineProps<{
    item: QuotaItem;
    now: number;
    locale: Locale;
    working: boolean;
    inlinePercentVisible: boolean;
    showInlineMetrics: boolean;
    badge?: { count: number; tone: "waiting" | "done" | "running" } | null;
    gradSuffix?: string;
  }>(),
  {
    badge: null,
    gradSuffix: "",
  },
);

const RING_R = 22.5;
const WARN_THRESHOLD = 30;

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

function singleWindowPercent(item: QuotaItem): number {
  const win = item.outer ?? item.inner;
  return win ? clampPercent(win.remaining_percent) : 0;
}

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

function metricColor(item: QuotaItem, percent: number): string | undefined {
  if (clampPercent(percent) <= WARN_THRESHOLD) {
    return arcStroke(item, percent);
  }
  return undefined;
}

function weeklyResetCaption(item: QuotaItem): string | null {
  const target =
    item.outer?.resets_at && item.outer.resets_at > props.now
      ? item.outer.resets_at
      : null;
  if (!target) return null;
  return formatCountdown(target, props.now, props.locale);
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
  if (!props.working || item.mode === "usage_counter") return specs;
  const suffix = props.gradSuffix;
  if (item.inner && item.outer) {
    const innerPct = clampPercent(item.inner.remaining_percent);
    if (innerPct > 0) {
      specs.push({
        key: "inner",
        id: `tip-grad-${item.source}-inner${suffix}`,
        percent: innerPct,
        pace: "fast",
        geom: tipGeometry(-48, -84, innerPct, 22),
      });
    }
    const outerPct = clampPercent(item.outer.remaining_percent);
    if (outerPct > 0) {
      specs.push({
        key: "outer",
        id: `tip-grad-${item.source}-outer${suffix}`,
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
        id: `tip-grad-${item.source}-single${suffix}`,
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
</script>

<template>
  <div class="quota-ring">
    <span
      v-if="item.mode === 'usage_counter'"
      class="quota-badge-disc"
      :class="{ working }"
      :style="{ '--badge-accent': ringColor(item) }"
      aria-hidden="true"
    />
    <svg v-else class="quota-ring-svg" viewBox="0 0 54 54" aria-hidden="true">
      <defs v-if="working">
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
      :class="{ hidden: inlinePercentVisible }"
      :source="item.source"
    />
    <span
      v-if="showInlineMetrics && item.mode !== 'usage_counter'"
      class="quota-center-metrics"
      :class="{
        visible: inlinePercentVisible,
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
      v-if="badge?.count"
      class="quota-badge"
      :class="badge.tone"
    >
      {{ badge.count > 9 ? "9+" : badge.count }}
    </span>
    <span
      v-else-if="badge?.tone === 'running'"
      class="quota-badge-dot"
    />
  </div>
  <span
    v-if="item.mode !== 'usage_counter'"
    class="quota-reset"
    :class="{ muted: !weeklyResetCaption(item) }"
  >
    {{ weeklyResetCaption(item) ?? t(locale, "quota_full") }}
  </span>
  <span v-else class="quota-reset muted">
    {{ item.label }}
  </span>
</template>
