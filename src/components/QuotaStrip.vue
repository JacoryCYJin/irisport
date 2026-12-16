<script setup lang="ts">
import { computed, nextTick, onUnmounted, ref, type ComponentPublicInstance } from "vue";
import type {
  Locale,
  QuotaColumns,
  QuotaHoverMode,
  QuotaItem,
  QuotaWindow,
  SessionView,
} from "../lib/api";
import { t, translateWindowLabel } from "../lib/i18n";
import { formatCountdown, formatDuration } from "../lib/time";
import QuotaTileBody from "./QuotaTileBody.vue";

const props = withDefaults(
  defineProps<{
    items: QuotaItem[];
    sessions?: SessionView[];
    now: number;
    compact?: boolean;
    compactPanel?: boolean;
    hoverMode?: QuotaHoverMode;
    columns?: QuotaColumns;
    hiddenSources?: string[];
    sourceOrder?: string[];
    locale?: Locale;
  }>(),
  {
    sessions: () => [],
    compact: false,
    compactPanel: false,
    hoverMode: "inline",
    columns: 4,
    hiddenSources: () => [],
    sourceOrder: () => [],
    locale: "zh-CN",
  },
);

const emit = defineEmits<{
  "open-source-session": [session: SessionView];
  reorder: [sources: string[]];
}>();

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

function ringColor(item: QuotaItem): string {
  return RING_VAR_MAP[item.source] ?? item.brand_color;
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

const cols = computed(() => props.columns ?? 4);
const stripRef = ref<{ $el?: HTMLElement | null } | HTMLElement | null>(null);
const liveOrder = ref<string[] | null>(null);
const draggingSource = ref<string | null>(null);
const dragSettling = ref(false);
let ghostEl: HTMLElement | null = null;
let ghostX = 0;
let ghostY = 0;
let ghostScale = 1.09;

const baseItems = computed<QuotaItem[]>(() => {
  const list = [...props.items];
  if (props.compactPanel) {
    const present = new Set(list.map((item) => item.source));
    const hidden = new Set(props.hiddenSources);
    for (const session of props.sessions) {
      if (present.has(session.source) || hidden.has(session.source)) continue;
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
  }
  const configuredOrder = props.sourceOrder;
  if (configuredOrder.length === 0) return list;
  const rank = new Map(configuredOrder.map((source, idx) => [source, idx]));
  return list.sort(
    (a, b) =>
      (rank.get(a.source) ?? Number.MAX_SAFE_INTEGER) -
      (rank.get(b.source) ?? Number.MAX_SAFE_INTEGER),
  );
});

const displayItems = computed<QuotaItem[]>(() => {
  const list = baseItems.value;
  if (!liveOrder.value) return list;
  const rank = new Map(liveOrder.value.map((source, idx) => [source, idx]));
  return [...list].sort(
    (a, b) =>
      (rank.get(a.source) ?? Number.MAX_SAFE_INTEGER) -
      (rank.get(b.source) ?? Number.MAX_SAFE_INTEGER),
  );
});

const draggingItem = computed<QuotaItem | null>(() => {
  const source = draggingSource.value;
  if (!source) return null;
  return displayItems.value.find((item) => item.source === source) ?? null;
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

interface SlotBox {
  source: string;
  left: number;
  top: number;
  width: number;
  height: number;
  cx: number;
  cy: number;
}

let suppressClick = false;
let settleTimer: ReturnType<typeof setTimeout> | null = null;
let pendingReorder: { initialOrder: string[]; nextOrder: string[] } | null = null;
let dragSession: {
  source: string;
  startX: number;
  startY: number;
  offsetX: number;
  offsetY: number;
  active: boolean;
  initialOrder: string[];
  slots: SlotBox[];
  lastReorderAt: number;
} | null = null;

function applyGhostTransform() {
  if (ghostEl) {
    ghostEl.style.transform = `translate3d(${ghostX}px, ${ghostY}px, 0) scale(${ghostScale})`;
  }
}

function bindGhostEl(el: Element | ComponentPublicInstance | null) {
  ghostEl = el instanceof HTMLElement ? el : null;
  if (ghostEl) {
    applyGhostTransform();
  }
}

function stripElement(): HTMLElement | null {
  const value = stripRef.value;
  if (!value) return null;
  if (value instanceof HTMLElement) return value;
  return value.$el instanceof HTMLElement ? value.$el : null;
}

function captureSlots(): SlotBox[] {
  const el = stripElement();
  if (!el) return [];
  const items = Array.from(el.querySelectorAll<HTMLElement>(".quota-item[data-source]"));
  return items.map((node) => {
    const rect = node.getBoundingClientRect();
    return {
      source: node.dataset.source ?? "",
      left: rect.left,
      top: rect.top,
      width: rect.width,
      height: rect.height,
      cx: rect.left + rect.width / 2,
      cy: rect.top + rect.height / 2,
    };
  });
}

const HIT_RADIUS_SQ = 24 * 24;
const HYSTERESIS_RATIO = 0.65;
const REORDER_COOLDOWN_MS = 120;

function pickReorderTargetIndex(
  slots: SlotBox[],
  currentIdx: number,
  cx: number,
  cy: number,
): number | null {
  if (currentIdx < 0 || currentIdx >= slots.length) return null;
  let bestIdx = currentIdx;
  let bestDist = Number.POSITIVE_INFINITY;
  for (let i = 0; i < slots.length; i += 1) {
    const dx = cx - slots[i].cx;
    const dy = cy - slots[i].cy;
    const dist = dx * dx + dy * dy;
    if (dist < bestDist) {
      bestDist = dist;
      bestIdx = i;
    }
  }
  if (bestIdx === currentIdx || bestDist > HIT_RADIUS_SQ) return null;
  const curDx = cx - slots[currentIdx].cx;
  const curDy = cy - slots[currentIdx].cy;
  const curDist = curDx * curDx + curDy * curDy;
  return bestDist < curDist * HYSTERESIS_RATIO ? bestIdx : null;
}

function finalizeSettle() {
  if (settleTimer) {
    clearTimeout(settleTimer);
    settleTimer = null;
  }
  const pending = pendingReorder;
  pendingReorder = null;
  dragSettling.value = false;
  draggingSource.value = null;
  liveOrder.value = null;
  if (pending && pending.nextOrder.join("\0") !== pending.initialOrder.join("\0")) {
    emit("reorder", pending.nextOrder);
  }
}

function onPointerMove(event: PointerEvent) {
  if (!dragSession) return;
  if (!dragSession.active) {
    const dx = event.clientX - dragSession.startX;
    const dy = event.clientY - dragSession.startY;
    if (dx * dx + dy * dy < 36) return;
    const slots = captureSlots();
    const originSlot = slots.find((s) => s.source === dragSession!.source);
    if (!originSlot) return;
    dragSession.active = true;
    dragSession.slots = slots;
    dragSession.offsetX = dragSession.startX - originSlot.left;
    dragSession.offsetY = dragSession.startY - originSlot.top;
    ghostX = event.clientX - dragSession.offsetX;
    ghostY = event.clientY - dragSession.offsetY;
    ghostScale = 1.09;
    dragSettling.value = false;
    liveOrder.value = [...dragSession.initialOrder];
    draggingSource.value = dragSession.source;
    resetHover();
    return;
  }

  if (!liveOrder.value || dragSession.slots.length === 0) return;
  ghostX = event.clientX - dragSession.offsetX;
  ghostY = event.clientY - dragSession.offsetY;
  ghostScale = 1.09;
  applyGhostTransform();

  const nowTs = performance.now();
  if (nowTs - dragSession.lastReorderAt < REORDER_COOLDOWN_MS) return;

  const ghostCx = ghostX + dragSession.slots[0].width / 2;
  const ghostCy = ghostY + dragSession.slots[0].height / 2;
  const currentIdx = liveOrder.value.indexOf(dragSession.source);
  const targetIdx = pickReorderTargetIndex(dragSession.slots, currentIdx, ghostCx, ghostCy);
  if (targetIdx !== null && targetIdx !== currentIdx) {
    dragSession.lastReorderAt = nowTs;
    const next = [...liveOrder.value];
    const [moved] = next.splice(currentIdx, 1);
    next.splice(targetIdx, 0, moved);
    liveOrder.value = next;
  }
}

function cleanupDragListeners() {
  window.removeEventListener("pointermove", onPointerMove);
  window.removeEventListener("pointerup", onPointerUp);
  window.removeEventListener("pointercancel", onPointerCancel);
}

function onPointerUp() {
  cleanupDragListeners();
  if (!dragSession) return;
  const session = dragSession;
  dragSession = null;
  if (!session.active) return;

  suppressClick = true;
  setTimeout(() => {
    suppressClick = false;
  }, 0);

  const nextOrder = liveOrder.value ? [...liveOrder.value] : [...session.initialOrder];
  const finalIdx = Math.max(0, nextOrder.indexOf(session.source));
  const destSlot = session.slots[finalIdx];

  if (!destSlot) {
    dragSettling.value = false;
    draggingSource.value = null;
    liveOrder.value = null;
    if (nextOrder.join("\0") !== session.initialOrder.join("\0")) {
      emit("reorder", nextOrder);
    }
    return;
  }

  pendingReorder = {
    initialOrder: session.initialOrder,
    nextOrder,
  };
  dragSettling.value = true;
  void nextTick(() => {
    if (ghostEl) {
      void ghostEl.offsetWidth;
      ghostX = destSlot.left;
      ghostY = destSlot.top;
      ghostScale = 1;
      applyGhostTransform();
    }
  });
  settleTimer = setTimeout(finalizeSettle, 185);
}

function onPointerCancel() {
  cleanupDragListeners();
  if (settleTimer) {
    clearTimeout(settleTimer);
    settleTimer = null;
  }
  dragSession = null;
  pendingReorder = null;
  dragSettling.value = false;
  draggingSource.value = null;
  liveOrder.value = null;
}

function onItemPointerDown(event: PointerEvent, source: string) {
  if (event.button !== 0 || displayItems.value.length <= 1) return;
  if (settleTimer) {
    finalizeSettle();
  }
  cleanupDragListeners();
  dragSession = {
    source,
    startX: event.clientX,
    startY: event.clientY,
    offsetX: 0,
    offsetY: 0,
    active: false,
    initialOrder: displayItems.value.map((item) => item.source),
    slots: [],
    lastReorderAt: 0,
  };
  window.addEventListener("pointermove", onPointerMove);
  window.addEventListener("pointerup", onPointerUp);
  window.addEventListener("pointercancel", onPointerCancel);
}

onUnmounted(() => {
  onPointerCancel();
});

function handleItemClick(source: string) {
  if (suppressClick) return;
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
  const limit = cols.value;
  const rowCols = total > limit ? limit : total;
  if (idx === null || rowCols <= 1) return "align-center";
  const col = total > limit ? idx % limit : idx;
  if (col === 0) return "align-left";
  if (col === rowCols - 1) return "align-right";
  return "align-center";
});

function setHover(item: QuotaItem | null, index: number | null) {
  if (draggingSource.value) return;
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

function resetAll() {
  resetHover();
  onPointerCancel();
}

function onItemFocus(event: FocusEvent, item: QuotaItem, index: number) {
  const el = event.currentTarget as HTMLElement | null;
  if (el?.matches(":focus-visible")) {
    setHover(item, index);
  }
}

defineExpose({ resetHover: resetAll });

function windowValue(window: QuotaWindow): string {
  const pct = `${Math.round(window.remaining_percent)}%`;
  if (window.resets_at && window.resets_at > props.now) {
    return `${pct} · ${formatCountdown(window.resets_at, props.now, props.locale)}`;
  }
  return pct;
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

function isInlinePercentVisible(item: QuotaItem): boolean {
  return (
    props.hoverMode === "inline" &&
    item.mode !== "usage_counter" &&
    hoveredSource.value === item.source
  );
}
</script>

<template>
  <div class="quota-strip-wrap" :class="{ 'no-list': compact }">
    <TransitionGroup
      ref="stripRef"
      name="quota-reorder"
      tag="section"
      class="quota-strip"
      :class="{
        centered: displayItems.length <= cols,
        grid: displayItems.length > cols,
        dragging: Boolean(draggingSource),
      }"
      :style="{ '--quota-cols': String(cols) }"
      :aria-label="t(locale, 'quota_aria_label')"
      @mouseleave="resetHover"
    >
      <div
        v-for="(item, index) in displayItems"
        :key="item.source"
        :data-source="item.source"
        class="quota-item"
        :class="{
          clickable: compactPanel && Boolean(primarySession(item.source)),
          'is-placeholder': draggingSource === item.source,
        }"
        tabindex="0"
        :aria-label="item.label"
        @pointerdown="onItemPointerDown($event, item.source)"
        @click="handleItemClick(item.source)"
        @keydown.enter="handleItemClick(item.source)"
        @mouseenter="setHover(item, index)"
        @mouseleave="clearHover(item.source)"
        @focus="onItemFocus($event, item, index)"
        @blur="clearHover(item.source)"
      >
        <div
          v-if="draggingSource === item.source"
          class="quota-slot-placeholder"
          aria-hidden="true"
        />
        <QuotaTileBody
          v-else
          :item="item"
          :now="now"
          :locale="locale"
          :working="isWorking(item.source)"
          :inline-percent-visible="isInlinePercentVisible(item)"
          :show-inline-metrics="hoverMode === 'inline'"
          :badge="badgeFor(item.source)"
        />
      </div>
    </TransitionGroup>

    <div
      v-if="draggingSource && draggingItem"
      :ref="bindGhostEl"
      class="quota-drag-ghost"
      :class="{ settling: dragSettling }"
      aria-hidden="true"
    >
      <QuotaTileBody
        :item="draggingItem"
        :now="now"
        :locale="locale"
        :working="isWorking(draggingItem.source)"
        :inline-percent-visible="false"
        :show-inline-metrics="false"
        :badge="badgeFor(draggingItem.source)"
        grad-suffix="-ghost"
      />
    </div>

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
