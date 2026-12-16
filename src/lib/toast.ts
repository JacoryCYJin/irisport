import { readonly, ref } from "vue";

export type ToastTone = "success" | "info" | "warning" | "error";

export interface ToastItem {
  id: number;
  message: string;
  tone: ToastTone;
  duration: number;
}

const DEFAULT_DURATIONS: Record<ToastTone, number> = {
  success: 2800,
  info: 3000,
  warning: 4000,
  error: 4500,
};

const MAX_TOASTS = 3;

interface TimerState {
  timer: ReturnType<typeof setTimeout> | null;
  startedAt: number;
  remaining: number;
}

const toasts = ref<ToastItem[]>([]);
const timers = new Map<number, TimerState>();
let nextId = 1;

function clearTimer(id: number) {
  const entry = timers.get(id);
  if (entry?.timer) {
    clearTimeout(entry.timer);
  }
  timers.delete(id);
}

function scheduleDismiss(id: number, delay: number) {
  const existing = timers.get(id);
  if (existing?.timer) {
    clearTimeout(existing.timer);
  }
  const timer = setTimeout(() => {
    dismissToast(id);
  }, delay);
  timers.set(id, {
    timer,
    startedAt: Date.now(),
    remaining: delay,
  });
}

export function dismissToast(id: number) {
  clearTimer(id);
  toasts.value = toasts.value.filter((item) => item.id !== id);
}

export function pauseToast(id: number) {
  const entry = timers.get(id);
  if (!entry || !entry.timer) return;
  clearTimeout(entry.timer);
  const elapsed = Date.now() - entry.startedAt;
  entry.timer = null;
  entry.remaining = Math.max(400, entry.remaining - elapsed);
}

export function resumeToast(id: number) {
  const entry = timers.get(id);
  if (!entry || entry.timer) return;
  scheduleDismiss(id, entry.remaining);
}

export function pushToast(
  message: string,
  tone: ToastTone = "info",
  duration?: number,
) {
  const text = message.trim();
  if (!text) return;
  const resolvedDuration = duration ?? DEFAULT_DURATIONS[tone];
  const id = nextId++;
  const item: ToastItem = {
    id,
    message: text,
    tone,
    duration: resolvedDuration,
  };
  const next = [...toasts.value, item];
  while (next.length > MAX_TOASTS) {
    const evicted = next.shift();
    if (evicted) clearTimer(evicted.id);
  }
  toasts.value = next;
  scheduleDismiss(id, resolvedDuration);
}

export function clearToasts() {
  for (const item of toasts.value) {
    clearTimer(item.id);
  }
  toasts.value = [];
}

export function useToasts() {
  return readonly(toasts);
}
