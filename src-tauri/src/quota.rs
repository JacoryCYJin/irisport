use crate::antigravity;
use crate::claude;
use crate::copilot;
use crate::cursor;
use crate::gemini_cli;
use crate::hooks_config;
use crate::kimi_code;
use crate::opencode;
use crate::paths;
use crate::pi;
use crate::qoder;
use crate::sources::{self, SourceKind};
use crate::store::Store;
use crate::windsurf;
use crate::workbuddy;
use rusqlite::{params, Connection, OpenFlags};
use serde::Serialize;
use serde_json::Value;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

const DAY_MS: i64 = 86_400_000;
const MONTH_MS: i64 = 30 * DAY_MS;
const ANTIGRAVITY_CACHE_TTL_MS: i64 = 120_000;
const CODEX_TAIL_BYTES: u64 = 65_536;

#[derive(Default)]
struct CodexRolloutCache {
    path: PathBuf,
    mtime_ns: u128,
    len: u64,
    rate_limits: Option<Value>,
}

static CODEX_ROLLOUT_CACHE: OnceLock<Mutex<Option<CodexRolloutCache>>> = OnceLock::new();

fn codex_rollout_cache() -> &'static Mutex<Option<CodexRolloutCache>> {
    CODEX_ROLLOUT_CACHE.get_or_init(|| Mutex::new(None))
}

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
pub struct QuotaExtraGroup {
    pub label: String,
    pub windows: Vec<QuotaWindow>,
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
    pub extra_groups: Vec<QuotaExtraGroup>,
    pub updated_at: i64,
}

pub fn warm_background(app: AppHandle, store: Store) {
    thread::spawn(move || {
        let _ = list_quotas(Some(&app), &store);
    });
}

fn usage_counter_placeholder(source: &str, now: i64) -> QuotaItem {
    QuotaItem {
        source: source.to_string(),
        label: sources::label(source).to_string(),
        brand_color: sources::brand_color(source).to_string(),
        mode: "usage_counter".to_string(),
        inner: None,
        outer: None,
        usage_label: None,
        detail: None,
        extra_groups: Vec::new(),
        updated_at: now,
    }
}

pub fn list_quotas(app: Option<&AppHandle>, store: &Store) -> Vec<QuotaItem> {
    let now = now_ms();
    let enabled = active_sources(store);
    let mut items = Vec::new();

    for source in enabled {
        match sources::kind(&source) {
            SourceKind::Codex => {
                let sessions_dir = paths::codex_home().join("sessions");
                items.push(
                    read_codex_quota_in(&sessions_dir, now)
                        .unwrap_or_else(|| usage_counter_placeholder(sources::CODEX, now)),
                );
            }
            SourceKind::Antigravity => {
                items.push(
                    cached_antigravity_quota(app, now)
                        .unwrap_or_else(|| usage_counter_placeholder(sources::ANTIGRAVITY, now)),
                );
            }
            SourceKind::WorkBuddy => {
                let db_path = paths::workbuddy_home().join("workbuddy.db");
                items.push(
                    read_workbuddy_quota_in(&db_path, now)
                        .unwrap_or_else(|| usage_counter_placeholder(sources::WORKBUDDY, now)),
                );
            }
            SourceKind::Qoder
            | SourceKind::KimiCode
            | SourceKind::Claude
            | SourceKind::Cursor
            | SourceKind::Windsurf
            | SourceKind::GeminiCli
            | SourceKind::Copilot
            | SourceKind::OpenCode
            | SourceKind::Pi => {
                let canonical = sources::canonical(&source);
                items.push(usage_counter_placeholder(canonical, now));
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
        let home = PathBuf::from(home);
        candidates.push(home.join(".local/bin/agy"));
        candidates.push(home.join(".gemini/bin/agy"));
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
    let mut extra_groups = Vec::new();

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
            let mut five_h_win: Option<QuotaWindow> = None;
            let mut weekly_win: Option<QuotaWindow> = None;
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
                        five_h_win = Some(QuotaWindow {
                            label: "5h".to_string(),
                            remaining_percent,
                            resets_at,
                        });
                    }
                    "weekly" => {
                        weekly_win = Some(QuotaWindow {
                            label: "周".to_string(),
                            remaining_percent,
                            resets_at,
                        });
                    }
                    _ => {}
                }
            }
            let windows: Vec<QuotaWindow> =
                [five_h_win, weekly_win].into_iter().flatten().collect();
            if !windows.is_empty() {
                extra_groups.push(QuotaExtraGroup {
                    label: short_name,
                    windows,
                });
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
        extra_groups,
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

fn active_sources(store: &Store) -> Vec<String> {
    active_sources_with(store, is_source_configured)
}

fn active_sources_with<F>(store: &Store, is_configured: F) -> Vec<String>
where
    F: Fn(&str) -> bool,
{
    let hidden = store.hidden_panel_sources().unwrap_or_default();
    let base: Vec<String> = if let Ok(Some(list)) = store.enabled_sources() {
        list.into_iter()
            .map(|source| sources::canonical(&source).to_string())
            .filter(|source| !hidden.contains(source) && is_configured(source))
            .collect()
    } else {
        sources::ALL
            .iter()
            .copied()
            .filter(|source| !hidden.iter().any(|h| h == source) && is_configured(source))
            .map(ToString::to_string)
            .collect()
    };

    let order = store.quota_source_order().unwrap_or_default();
    if order.is_empty() {
        return base;
    }

    let mut sorted = Vec::with_capacity(base.len());
    for source in order {
        if base.contains(&source) && !sorted.contains(&source) {
            sorted.push(source);
        }
    }
    for source in base {
        if !sorted.contains(&source) {
            sorted.push(source);
        }
    }
    sorted
}

fn is_source_configured(source: &str) -> bool {
    match sources::kind(source) {
        SourceKind::Codex => hooks_config::configured().map(|(ok, _)| ok).unwrap_or(false),
        SourceKind::KimiCode => kimi_code::configured().map(|(ok, _)| ok).unwrap_or(false),
        SourceKind::WorkBuddy => workbuddy::configured().map(|(ok, _)| ok).unwrap_or(false),
        SourceKind::Antigravity => antigravity::configured().map(|(ok, _)| ok).unwrap_or(false),
        SourceKind::Qoder => qoder::configured().map(|(ok, _)| ok).unwrap_or(false),
        SourceKind::Claude => claude::configured().map(|(ok, _)| ok).unwrap_or(false),
        SourceKind::Cursor => cursor::configured().map(|(ok, _)| ok).unwrap_or(false),
        SourceKind::Windsurf => windsurf::configured().map(|(ok, _)| ok).unwrap_or(false),
        SourceKind::GeminiCli => gemini_cli::configured().map(|(ok, _)| ok).unwrap_or(false),
        SourceKind::Copilot => copilot::configured().map(|(ok, _)| ok).unwrap_or(false),
        SourceKind::OpenCode => opencode::configured().map(|(ok, _)| ok).unwrap_or(false),
        SourceKind::Pi => pi::configured().map(|(ok, _)| ok).unwrap_or(false),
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
    let meta = fs::metadata(path).ok()?;
    let mtime_ns = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let len = meta.len();

    if mtime_ns > 0 {
        if let Ok(guard) = codex_rollout_cache().lock() {
            if let Some(cached) = guard.as_ref() {
                if cached.path == path && cached.mtime_ns == mtime_ns && cached.len == len {
                    return cached.rate_limits.clone();
                }
            }
        }
    }

    let found = read_tail_rate_limits(path, len)
        .or_else(|| fs::read_to_string(path).ok().and_then(|text| find_rate_limits_in_text(&text)));

    if mtime_ns > 0 {
        if let Ok(mut guard) = codex_rollout_cache().lock() {
            *guard = Some(CodexRolloutCache {
                path: path.to_path_buf(),
                mtime_ns,
                len,
                rate_limits: found.clone(),
            });
        }
    }

    found
}

fn read_tail_rate_limits(path: &Path, len: u64) -> Option<Value> {
    if len <= CODEX_TAIL_BYTES {
        return None;
    }
    let mut file = File::open(path).ok()?;
    file.seek(SeekFrom::End(-(CODEX_TAIL_BYTES as i64))).ok()?;
    let mut buf = Vec::with_capacity(CODEX_TAIL_BYTES as usize);
    file.read_to_end(&mut buf).ok()?;
    let tail = String::from_utf8_lossy(&buf);
    find_rate_limits_in_text(&tail)
}

fn find_rate_limits_in_text(text: &str) -> Option<Value> {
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
        extra_groups: Vec::new(),
        updated_at,
    })
}

fn read_workbuddy_quota_in(db_path: &Path, now: i64) -> Option<QuotaItem> {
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

    let (usage_label, detail) = if total_credits > 0.0 {
        (
            format_credits_number(total_credits),
            "credits_30d".to_string(),
        )
    } else {
        (format_tokens(tokens_24h), "tokens_24h".to_string())
    };

    Some(QuotaItem {
        source: sources::WORKBUDDY.to_string(),
        label: sources::label(sources::WORKBUDDY).to_string(),
        brand_color: sources::brand_color(sources::WORKBUDDY).to_string(),
        mode: "usage_counter".to_string(),
        inner: None,
        outer: None,
        usage_label: Some(usage_label),
        detail: Some(detail),
        extra_groups: Vec::new(),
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

fn format_credits_number(credits: f64) -> String {
    if (credits - credits.round()).abs() < 0.05 {
        format!("{:.0}", credits)
    } else {
        format!("{:.1}", credits)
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
        let token_only = read_workbuddy_quota_in(&db_path, now).unwrap();
        assert_eq!(token_only.mode, "usage_counter");
        assert_eq!(token_only.usage_label.as_deref(), Some("223k"));
        assert_eq!(token_only.detail.as_deref(), Some("tokens_24h"));

        conn.execute(
            "INSERT INTO session_usage VALUES ('s2', 10000, 960000, ?1, '{\"a\":12.5}')",
            params![now - 500],
        )
        .unwrap();
        let credits = read_workbuddy_quota_in(&db_path, now).unwrap();
        assert_eq!(credits.mode, "usage_counter");
        assert_eq!(credits.usage_label.as_deref(), Some("12.5"));
        assert_eq!(credits.detail.as_deref(), Some("credits_30d"));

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
        assert_eq!(item.extra_groups.len(), 1);
        assert_eq!(item.extra_groups[0].label, "Claude & GPT");
        assert_eq!(item.extra_groups[0].windows.len(), 2);
        assert_eq!(item.extra_groups[0].windows[0].label, "5h");
        assert!((item.extra_groups[0].windows[0].remaining_percent - 100.0).abs() < 0.1);
        assert_eq!(item.extra_groups[0].windows[1].label, "周");
        assert!((item.extra_groups[0].windows[1].remaining_percent - 50.0).abs() < 0.1);
        assert_eq!(
            item.extra_groups[0].windows[1].resets_at,
            parse_rfc3339_utc_ms("2026-12-15T05:57:07Z")
        );
    }

    #[test]
    fn active_sources_excludes_hidden_panel_sources() {
        let db_path = std::env::temp_dir().join(format!(
            "irisport-quota-hidden-{}.db",
            std::process::id()
        ));
        let _ = fs::remove_file(&db_path);
        let store = Store::open(db_path.clone()).unwrap();
        store
            .set_enabled_sources(&[
                "codex".to_string(),
                "cursor".to_string(),
                "opencode".to_string(),
            ])
            .unwrap();
        store
            .set_hidden_panel_sources(&["cursor".to_string()])
            .unwrap();
        let active = active_sources_with(&store, |_| true);
        assert_eq!(active, vec!["codex".to_string(), "opencode".to_string()]);
        drop(store);
        let _ = fs::remove_file(&db_path);
    }

    #[test]
    fn active_sources_applies_custom_quota_order_and_appends_new_sources() {
        let db_path = std::env::temp_dir().join(format!(
            "irisport-quota-order-{}.db",
            std::process::id()
        ));
        let _ = fs::remove_file(&db_path);
        let store = Store::open(db_path.clone()).unwrap();
        store
            .set_enabled_sources(&[
                "codex".to_string(),
                "cursor".to_string(),
                "opencode".to_string(),
                "qoder".to_string(),
            ])
            .unwrap();
        store
            .set_quota_source_order(&["opencode".to_string(), "codex".to_string()])
            .unwrap();
        let active = active_sources_with(&store, |_| true);
        assert_eq!(
            active,
            vec![
                "opencode".to_string(),
                "codex".to_string(),
                "cursor".to_string(),
                "qoder".to_string()
            ]
        );
        drop(store);
        let _ = fs::remove_file(&db_path);
    }
}
