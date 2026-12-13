use crate::antigravity;
use crate::hooks_config;
use crate::kimi_code;
use crate::paths;
use crate::qoder;
use crate::sources::{self, SourceKind};
use crate::store::Store;
use crate::workbuddy;
use rusqlite::{params, Connection, OpenFlags};
use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

const DAY_MS: i64 = 86_400_000;
const MONTH_MS: i64 = 30 * DAY_MS;
const ANTIGRAVITY_CACHE_TTL_MS: i64 = 120_000;

#[derive(Default)]
struct AntigravityCache {
    item: Option<QuotaItem>,
    fetched_at: i64,
    refreshing: bool,
}

static ANTIGRAVITY_CACHE: OnceLock<Mutex<AntigravityCache>> = OnceLock::new();

fn antigravity_cache() -> &'static Mutex<AntigravityCache> {
    ANTIGRAVITY_CACHE.get_or_init(|| Mutex::new(AntigravityCache::default()))
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct QuotaWindow {
    pub label: String,
    pub remaining_percent: f64,
    pub resets_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct QuotaItem {
    pub source: String,
    pub label: String,
    pub brand_color: String,
    pub mode: String,
    pub inner: Option<QuotaWindow>,
    pub outer: Option<QuotaWindow>,
    pub usage_label: Option<String>,
    pub detail: Option<String>,
    pub extra_lines: Vec<String>,
    pub updated_at: i64,
}

pub fn warm_background(app: AppHandle, store: Store) {
    thread::spawn(move || {
        let _ = list_quotas(Some(&app), &store);
    });
}

pub fn list_quotas(app: Option<&AppHandle>, store: &Store) -> Vec<QuotaItem> {
    let now = now_ms();
    let enabled = active_sources(store);
    let mut items = Vec::new();

    for source in enabled {
        match sources::kind(&source) {
            SourceKind::Codex => {
                let sessions_dir = paths::codex_home().join("sessions");
                if let Some(item) = read_codex_quota_in(&sessions_dir, now) {
                    items.push(item);
                }
            }
            SourceKind::Antigravity => {
                if let Some(item) = cached_antigravity_quota(app, now) {
                    items.push(item);
                }
            }
            SourceKind::WorkBuddy => {
                let db_path = paths::workbuddy_home().join("workbuddy.db");
                let budget = store
                    .meta_get("quota_budget:workbuddy")
                    .ok()
                    .flatten()
                    .and_then(|value| value.parse::<f64>().ok())
                    .filter(|value| *value > 0.0);
                if let Some(item) = read_workbuddy_quota_in(&db_path, budget, now) {
                    items.push(item);
                }
            }
            _ => {}
        }
    }

    items
}

fn cached_antigravity_quota(app: Option<&AppHandle>, now: i64) -> Option<QuotaItem> {
    let mut should_refresh = false;
    let cached = {
        let mut guard = antigravity_cache().lock().ok()?;
        let stale = guard.fetched_at == 0 || now - guard.fetched_at >= ANTIGRAVITY_CACHE_TTL_MS;
        if stale && !guard.refreshing {
            guard.refreshing = true;
            should_refresh = true;
        }
        guard.item.clone()
    };

    if should_refresh {
        let app_handle = app.cloned();
        thread::spawn(move || {
            let fresh = fetch_antigravity_quota(now_ms());
            let should_emit = fresh.is_some();
            if let Ok(mut guard) = antigravity_cache().lock() {
                if let Some(item) = fresh {
                    guard.item = Some(item);
                }
                guard.fetched_at = now_ms();
                guard.refreshing = false;
            }
            if should_emit {
                if let Some(app) = app_handle {
                    let _ = app.emit("source-status-updated", ());
                }
            }
        });
    }

    cached
}

fn fetch_antigravity_quota(now: i64) -> Option<QuotaItem> {
    let binary = resolve_agy_binary()?;
    let output = Command::new(binary)
        .args(["usage", "--json"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    parse_antigravity_usage_json(&text, now)
}

fn resolve_agy_binary() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        candidates.push(PathBuf::from(home).join(".local/bin/agy"));
    }
    candidates.push(PathBuf::from("/opt/homebrew/bin/agy"));
    candidates.push(PathBuf::from("/usr/local/bin/agy"));
    for candidate in candidates {
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("agy");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn parse_antigravity_usage_json(raw: &str, now: i64) -> Option<QuotaItem> {
    let root: Value = serde_json::from_str(raw).ok()?;
    let groups = root.pointer("/command/data/groups")?.as_array()?;
    if groups.is_empty() {
        return None;
    }

    let primary_idx = groups
        .iter()
        .position(|group| {
            group
                .get("name")
                .and_then(Value::as_str)
                .map(|name| name.to_ascii_lowercase().contains("gemini"))
                .unwrap_or(false)
        })
        .unwrap_or(0);

    let mut inner: Option<QuotaWindow> = None;
    let mut outer: Option<QuotaWindow> = None;
    let mut extra_lines = Vec::new();

    for (idx, group) in groups.iter().enumerate() {
        let group_name = group
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Model");
        let Some(buckets) = group.get("buckets").and_then(Value::as_array) else {
            continue;
        };

        if idx == primary_idx {
            for bucket in buckets {
                let Some(fraction) = bucket.get("remaining_fraction").and_then(Value::as_f64)
                else {
                    continue;
                };
                let window = bucket.get("window").and_then(Value::as_str).unwrap_or("");
                let raw_reset = bucket
                    .get("reset_time")
                    .and_then(Value::as_str)
                    .and_then(parse_rfc3339_utc_ms);
                let (remaining_percent, resets_at) = match raw_reset {
                    Some(ts) if ts <= now => (100.0, None),
                    other => ((fraction * 100.0).clamp(0.0, 100.0), other),
                };

                match window {
                    "5h" => {
                        inner = Some(QuotaWindow {
                            label: "5h".to_string(),
                            remaining_percent,
                            resets_at,
                        });
                    }
                    "weekly" => {
                        outer = Some(QuotaWindow {
                            label: "周".to_string(),
                            remaining_percent,
                            resets_at,
                        });
                    }
                    _ => {}
                }
            }
        } else {
            let short_name = group_name
                .replace(" and ", " & ")
                .replace(" models", "")
                .replace(" Models", "");
            let mut five_h_part: Option<String> = None;
            let mut weekly_part: Option<String> = None;
            for bucket in buckets {
                let Some(fraction) = bucket.get("remaining_fraction").and_then(Value::as_f64)
                else {
                    continue;
                };
                let window = bucket.get("window").and_then(Value::as_str).unwrap_or("");
                let raw_reset = bucket
                    .get("reset_time")
                    .and_then(Value::as_str)
                    .and_then(parse_rfc3339_utc_ms);
                let (pct, resets_at) = match raw_reset {
                    Some(ts) if ts <= now => (100.0, None),
                    other => ((fraction * 100.0).clamp(0.0, 100.0), other),
                };
                let formatted = if let Some(reset_ms) = resets_at {
                    format!("{:.0}% · {}", pct, format_short_countdown(reset_ms, now))
                } else {
                    format!("{:.0}%", pct)
                };
                match window {
                    "5h" => five_h_part = Some(format!("5h {formatted}")),
                    "weekly" => weekly_part = Some(format!("周 {formatted}")),
                    _ => {}
                }
            }
            let parts: Vec<String> = [five_h_part, weekly_part].into_iter().flatten().collect();
            if !parts.is_empty() {
                extra_lines.push(format!("{short_name}|{}", parts.join(" / ")));
            }
        }
    }

    if inner.is_none() && outer.is_none() {
        return None;
    }

    let mode = if inner.is_some() && outer.is_some() {
        "dual_ring"
    } else {
        "single_ring"
    };

    let usage_label = match (&inner, &outer) {
        (Some(i), Some(o)) => Some(format!(
            "{:.0}% · {:.0}%",
            i.remaining_percent, o.remaining_percent
        )),
        (Some(w), None) | (None, Some(w)) => Some(format!("{:.0}%", w.remaining_percent)),
        (None, None) => None,
    };

    Some(QuotaItem {
        source: sources::ANTIGRAVITY.to_string(),
        label: sources::label(sources::ANTIGRAVITY).to_string(),
        brand_color: sources::brand_color(sources::ANTIGRAVITY).to_string(),
        mode: mode.to_string(),
        inner,
        outer,
        usage_label,
        detail: None,
        extra_lines,
        updated_at: now,
    })
}

fn parse_rfc3339_utc_ms(value: &str) -> Option<i64> {
    let trimmed = value.trim();
    let body = trimmed.strip_suffix('Z')?;
    let (date_part, time_part) = body.split_once('T')?;
    let mut date_iter = date_part.split('-');
    let year: i64 = date_iter.next()?.parse().ok()?;
    let month: u32 = date_iter.next()?.parse().ok()?;
    let day: u32 = date_iter.next()?.parse().ok()?;
    if date_iter.next().is_some() || year <= 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let (hms_part, frac_part) = match time_part.split_once('.') {
        Some((hms, frac)) => (hms, Some(frac)),
        None => (time_part, None),
    };
    let mut time_iter = hms_part.split(':');
    let hour: i64 = time_iter.next()?.parse().ok()?;
    let minute: i64 = time_iter.next()?.parse().ok()?;
    let second: i64 = time_iter.next()?.parse().ok()?;
    if time_iter.next().is_some()
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        || !(0..=60).contains(&second)
    {
        return None;
    }

    let millis = if let Some(frac) = frac_part {
        let digits: String = frac.chars().take(3).collect();
        let mut padded = digits;
        while padded.len() < 3 {
            padded.push('0');
        }
        padded.parse::<i64>().unwrap_or(0)
    } else {
        0
    };

    let days = days_from_civil(year, month, day);
    let secs = days * 86_400 + hour * 3_600 + minute * 60 + second;
    Some(secs * 1_000 + millis)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = m as i64;
    let d = d as i64;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn format_short_countdown(target_ms: i64, now_ms: i64) -> String {
    let diff = target_ms - now_ms;
    if diff <= 60_000 {
        return "<1分".to_string();
    }
    let total_minutes = diff / 60_000;
    let days = total_minutes / (24 * 60);
    let hours = (total_minutes % (24 * 60)) / 60;
    let minutes = total_minutes % 60;
    if days > 0 {
        format!("{days}天{hours}时")
    } else if hours > 0 {
        format!("{hours}时{minutes}分")
    } else {
        format!("{minutes}分")
    }
}

fn active_sources(store: &Store) -> Vec<String> {
    if let Ok(Some(list)) = store.enabled_sources() {
        return list
            .into_iter()
            .map(|source| sources::canonical(&source).to_string())
            .collect();
    }
    sources::ALL
        .iter()
        .copied()
        .filter(|source| is_source_configured(source))
        .map(ToString::to_string)
        .collect()
}

fn is_source_configured(source: &str) -> bool {
    match sources::kind(source) {
        SourceKind::Codex => hooks_config::configured().map(|(ok, _)| ok).unwrap_or(false),
        SourceKind::KimiCode => kimi_code::configured().map(|(ok, _)| ok).unwrap_or(false),
        SourceKind::WorkBuddy => workbuddy::configured().map(|(ok, _)| ok).unwrap_or(false),
        SourceKind::Antigravity => antigravity::configured().map(|(ok, _)| ok).unwrap_or(false),
        SourceKind::Qoder => qoder::configured().map(|(ok, _)| ok).unwrap_or(false),
        _ => false,
    }
}

fn read_codex_quota_in(sessions_dir: &Path, now: i64) -> Option<QuotaItem> {
    if !sessions_dir.is_dir() {
        return None;
    }
    let mut files = Vec::new();
    collect_jsonl_files(sessions_dir, &mut files);
    if files.is_empty() {
        return None;
    }

    files.sort_by(|a, b| b.1.cmp(&a.1));
    for (path, mtime_ms) in files.into_iter().take(3) {
        if let Some(rate_limits) = extract_latest_rate_limits(&path) {
            return build_codex_item(&rate_limits, mtime_ms, now);
        }
    }
    None
}

fn collect_jsonl_files(dir: &Path, out: &mut Vec<(PathBuf, i64)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_jsonl_files(&path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("jsonl") {
            let mtime_ms = entry
                .metadata()
                .ok()
                .and_then(|meta| meta.modified().ok())
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|duration| duration.as_millis() as i64)
                .unwrap_or(0);
            out.push((path, mtime_ms));
        }
    }
}

fn extract_latest_rate_limits(path: &Path) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    for line in text.lines().rev() {
        if !line.contains("rate_limits") {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if let Some(limits) = value
            .get("rate_limits")
            .or_else(|| value.pointer("/payload/rate_limits"))
        {
            if limits.is_object() {
                return Some(limits.clone());
            }
        }
    }
    None
}

fn build_codex_item(rate_limits: &Value, updated_at: i64, now: i64) -> Option<QuotaItem> {
    let mut inner: Option<QuotaWindow> = None;
    let mut outer: Option<QuotaWindow> = None;

    for key in ["primary", "secondary"] {
        let Some(window) = rate_limits.get(key) else {
            continue;
        };
        let Some(used_percent) = window.get("used_percent").and_then(Value::as_f64) else {
            continue;
        };
        let window_minutes = window
            .get("window_minutes")
            .and_then(Value::as_i64)
            .unwrap_or(if key == "primary" { 300 } else { 10_080 });
        let resets_at = window
            .get("resets_at")
            .and_then(Value::as_i64)
            .map(|secs| secs.saturating_mul(1_000));

        let (remaining_percent, effective_reset) = match resets_at {
            Some(reset_ms) if reset_ms <= now => (100.0, None),
            _ => ((100.0 - used_percent).clamp(0.0, 100.0), resets_at),
        };

        if window_minutes <= 600 {
            inner = Some(QuotaWindow {
                label: "5h".to_string(),
                remaining_percent,
                resets_at: effective_reset,
            });
        } else if window_minutes >= 1440 {
            outer = Some(QuotaWindow {
                label: "周".to_string(),
                remaining_percent,
                resets_at: effective_reset,
            });
        } else if outer.is_none() {
            outer = Some(QuotaWindow {
                label: format!("{}m", window_minutes),
                remaining_percent,
                resets_at: effective_reset,
            });
        }
    }

    if inner.is_none() && outer.is_none() {
        return None;
    }

    let mode = if inner.is_some() && outer.is_some() {
        "dual_ring"
    } else {
        "single_ring"
    };

    let usage_label = match (&inner, &outer) {
        (Some(i), Some(o)) => Some(format!(
            "{:.0}% · {:.0}%",
            i.remaining_percent, o.remaining_percent
        )),
        (Some(w), None) | (None, Some(w)) => Some(format!("{:.0}%", w.remaining_percent)),
        (None, None) => None,
    };

    Some(QuotaItem {
        source: sources::CODEX.to_string(),
        label: sources::label(sources::CODEX).to_string(),
        brand_color: sources::brand_color(sources::CODEX).to_string(),
        mode: mode.to_string(),
        inner,
        outer,
        usage_label,
        detail: None,
        extra_lines: Vec::new(),
        updated_at,
    })
}

fn read_workbuddy_quota_in(db_path: &Path, budget: Option<f64>, now: i64) -> Option<QuotaItem> {
    if !db_path.is_file() {
        return None;
    }
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(200));

    let month_cutoff = now.saturating_sub(MONTH_MS);
    let day_cutoff = now.saturating_sub(DAY_MS);

    let mut statement = conn
        .prepare(
            "SELECT used, credit_json, updated_at FROM session_usage
             WHERE updated_at >= ?1",
        )
        .ok()?;

    let rows = statement
        .query_map(params![month_cutoff], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .ok()?;

    let mut total_credits = 0.0_f64;
    let mut tokens_24h = 0_i64;
    let mut latest_at = 0_i64;
    let mut has_rows = false;

    for row in rows.flatten() {
        has_rows = true;
        let (used, credit_json, updated_at) = row;
        latest_at = latest_at.max(updated_at);
        if updated_at >= day_cutoff {
            tokens_24h = tokens_24h.saturating_add(used.max(0));
        }
        if let Some(raw) = credit_json {
            total_credits += sum_credit_json(&raw);
        }
    }

    if !has_rows || (total_credits <= 0.0 && tokens_24h <= 0) {
        return None;
    }

    let (usage_label, detail, used_value) = if total_credits > 0.0 {
        (
            format_credits(total_credits),
            "30天".to_string(),
            total_credits,
        )
    } else {
        (
            format_tokens(tokens_24h),
            "24h".to_string(),
            tokens_24h as f64,
        )
    };

    let limit = budget?;
    let remaining = ((limit - used_value) / limit * 100.0).clamp(0.0, 100.0);
    Some(QuotaItem {
        source: sources::WORKBUDDY.to_string(),
        label: sources::label(sources::WORKBUDDY).to_string(),
        brand_color: sources::brand_color(sources::WORKBUDDY).to_string(),
        mode: "single_ring".to_string(),
        inner: None,
        outer: Some(QuotaWindow {
            label: "额度".to_string(),
            remaining_percent: remaining,
            resets_at: None,
        }),
        usage_label: Some(usage_label),
        detail: Some(detail),
        extra_lines: Vec::new(),
        updated_at: latest_at,
    })
}

fn sum_credit_json(raw: &str) -> f64 {
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(raw) else {
        return 0.0;
    };
    map.values()
        .filter_map(|value| value.as_f64())
        .filter(|value| *value > 0.0)
        .sum()
}

fn format_credits(credits: f64) -> String {
    if (credits - credits.round()).abs() < 0.05 {
        format!("{:.0} 积分", credits)
    } else {
        format!("{:.1} 积分", credits)
    }
}

fn format_tokens(tokens: i64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{:.0}k", tokens as f64 / 1_000.0)
    } else {
        "<1k".to_string()
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_rollout_parses_dual_ring_remaining_percent() {
        let dir = std::env::temp_dir().join(format!(
            "irisport-quota-codex-{}",
            std::process::id()
        ));
        let nested = dir.join("2026/12/13");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&nested).unwrap();

        let file = nested.join("rollout-test.jsonl");
        let now = 1_797_100_000_000_i64;
        let reset_5h = 1_797_110_000_i64;
        let reset_7d = 1_797_300_000_i64;
        fs::write(
            &file,
            format!(
                "{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"rate_limits\":{{\"primary\":{{\"used_percent\":9.0,\"window_minutes\":300,\"resets_at\":{reset_5h}}},\"secondary\":{{\"used_percent\":64.0,\"window_minutes\":10080,\"resets_at\":{reset_7d}}}}}}}}}\n"
            ),
        )
        .unwrap();

        let item = read_codex_quota_in(&dir, now).unwrap();
        assert_eq!(item.mode, "dual_ring");
        assert_eq!(item.usage_label.as_deref(), Some("91% · 36%"));
        let inner = item.inner.unwrap();
        assert_eq!(inner.label, "5h");
        assert!((inner.remaining_percent - 91.0).abs() < 0.01);
        assert_eq!(inner.resets_at, Some(reset_5h * 1000));
        let outer = item.outer.unwrap();
        assert_eq!(outer.label, "周");
        assert!((outer.remaining_percent - 36.0).abs() < 0.01);
        assert_eq!(outer.resets_at, Some(reset_7d * 1000));

        // Expired resets_at restores 100%
        let expired = read_codex_quota_in(&dir, reset_7d * 1000 + 1).unwrap();
        assert_eq!(expired.usage_label.as_deref(), Some("100% · 100%"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn workbuddy_usage_summarizes_tokens_and_credits() {
        let db_path = std::env::temp_dir().join(format!(
            "irisport-quota-wb-{}.db",
            std::process::id()
        ));
        let _ = fs::remove_file(&db_path);
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE session_usage (
                session_id TEXT PRIMARY KEY,
                used INTEGER NOT NULL,
                size INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                credit_json TEXT
             );",
        )
        .unwrap();

        let now = 1_797_100_000_000_i64;
        conn.execute(
            "INSERT INTO session_usage VALUES ('s1', 222920, 960000, ?1, '{\"a\":0}')",
            params![now - 1_000],
        )
        .unwrap();
        assert!(read_workbuddy_quota_in(&db_path, None, now).is_none());

        conn.execute(
            "INSERT INTO session_usage VALUES ('s2', 10000, 960000, ?1, '{\"a\":12.5}')",
            params![now - 500],
        )
        .unwrap();
        assert!(read_workbuddy_quota_in(&db_path, None, now).is_none());

        let budgeted = read_workbuddy_quota_in(&db_path, Some(50.0), now).unwrap();
        assert_eq!(budgeted.mode, "single_ring");
        assert_eq!(budgeted.usage_label.as_deref(), Some("12.5 积分"));
        assert!((budgeted.outer.unwrap().remaining_percent - 75.0).abs() < 0.01);

        drop(conn);
        let _ = fs::remove_file(&db_path);
    }

    #[test]
    fn rfc3339_utc_parses_valid_dates_and_rejects_epoch_zero() {
        assert_eq!(parse_rfc3339_utc_ms("1970-01-01T00:00:00Z"), None);
        assert_eq!(
            parse_rfc3339_utc_ms("2026-12-13T06:24:32Z"),
            Some(1_797_143_072_000)
        );
    }

    #[test]
    fn antigravity_usage_json_parses_gemini_dual_ring_and_extra_group() {
        let now = parse_rfc3339_utc_ms("2026-12-13T02:00:00Z").unwrap();
        let raw = r#"{
          "status":"SUCCESS",
          "command":{
            "name":"usage",
            "data":{
              "groups":[
                {
                  "name":"Gemini Models",
                  "buckets":[
                    {"window":"weekly","remaining_fraction":0.9377,"reset_time":"2026-12-20T01:18:12Z"},
                    {"window":"5h","remaining_fraction":0.7611,"reset_time":"2026-12-13T06:24:32Z"}
                  ]
                },
                {
                  "name":"Claude and GPT models",
                  "buckets":[
                    {"window":"weekly","remaining_fraction":0.5,"reset_time":"2026-12-15T05:57:07Z"},
                    {"window":"5h","remaining_fraction":1}
                  ]
                }
              ]
            }
          }
        }"#;

        let item = parse_antigravity_usage_json(raw, now).unwrap();
        assert_eq!(item.source, "antigravity");
        assert_eq!(item.mode, "dual_ring");
        let inner = item.inner.unwrap();
        assert_eq!(inner.label, "5h");
        assert!((inner.remaining_percent - 76.11).abs() < 0.1);
        assert_eq!(
            inner.resets_at,
            parse_rfc3339_utc_ms("2026-12-13T06:24:32Z")
        );
        let outer = item.outer.unwrap();
        assert_eq!(outer.label, "周");
        assert!((outer.remaining_percent - 93.77).abs() < 0.1);
        assert_eq!(item.extra_lines.len(), 1);
        assert!(item.extra_lines[0].contains("Claude & GPT|"));
        assert!(item.extra_lines[0].contains("周 50%"));
    }
}
