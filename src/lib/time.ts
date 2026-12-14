import type { Locale, SessionView } from "./api";

export function formatRelative(
  timestamp: number | null,
  locale: Locale = "zh-CN",
): string {
  if (!timestamp) return "";
  const diff = Date.now() - timestamp;
  if (diff < 60_000) {
    if (locale === "en-US") return "Just now";
    return locale === "zh-TW" ? "剛剛" : "刚刚";
  }
  if (diff < 3_600_000) {
    const mins = Math.floor(diff / 60_000);
    if (locale === "en-US") return `${mins}m ago`;
    return locale === "zh-TW" ? `${mins} 分鐘前` : `${mins} 分钟前`;
  }
  if (diff < 86_400_000) {
    const hrs = Math.floor(diff / 3_600_000);
    if (locale === "en-US") return `${hrs}h ago`;
    return locale === "zh-TW" ? `${hrs} 小時前` : `${hrs} 小时前`;
  }
  return new Date(timestamp).toLocaleDateString(locale, {
    month: "numeric",
    day: "numeric",
  });
}

export function formatClock(
  timestamp: number | null,
  locale: Locale = "zh-CN",
): string {
  if (!timestamp) return "";
  return new Date(timestamp).toLocaleTimeString(locale, {
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function sessionTime(session: SessionView): number {
  if (session.pending) return session.last_prompt_at ?? session.updated_at;
  return session.last_result_at ?? session.last_prompt_at ?? session.updated_at;
}

export function formatDuration(milliseconds: number): string {
  const seconds = Math.max(0, Math.floor(milliseconds / 1000));
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const remainder = seconds % 60;
  if (hours > 0) return `${hours}:${String(minutes).padStart(2, "0")}:${String(remainder).padStart(2, "0")}`;
  return `${String(minutes).padStart(2, "0")}:${String(remainder).padStart(2, "0")}`;
}

export function formatCountdown(
  targetMs: number,
  nowMs: number,
  locale: Locale = "zh-CN",
): string {
  const diff = targetMs - nowMs;
  if (diff <= 60_000) {
    if (locale === "en-US") return "<1m";
    return "<1分";
  }
  const totalMinutes = Math.floor(diff / 60_000);
  const days = Math.floor(totalMinutes / (24 * 60));
  const hours = Math.floor((totalMinutes % (24 * 60)) / 60);
  const minutes = totalMinutes % 60;
  if (locale === "en-US") {
    if (days > 0) return `${days}d ${hours}h`;
    if (hours > 0) return `${hours}h ${minutes}m`;
    return `${minutes}m`;
  }
  if (locale === "zh-TW") {
    if (days > 0) return `${days}天${hours}時`;
    if (hours > 0) return `${hours}時${minutes}分`;
    return `${minutes}分`;
  }
  if (days > 0) return `${days}天${hours}时`;
  if (hours > 0) return `${hours}时${minutes}分`;
  return `${minutes}分`;
}
