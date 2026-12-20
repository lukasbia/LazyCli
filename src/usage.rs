use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct UsageStats {
    pub(crate) total_tokens: u64,
    pub(crate) monthly: BTreeMap<String, u64>,
}

fn storage_path() -> PathBuf {
    crate::storage::usage_path()
}

fn current_month() -> String {
    let days = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 86_400;
    let z = days as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}")
}

pub(crate) fn load() -> UsageStats {
    fs::read_to_string(storage_path())
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub(crate) fn record(tokens: u64) -> io::Result<UsageStats> {
    let mut stats = load();
    stats.total_tokens = stats.total_tokens.saturating_add(tokens);
    let month = current_month();
    let entry = stats.monthly.entry(month).or_default();
    *entry = entry.saturating_add(tokens);
    let path = storage_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(
        path,
        serde_json::to_vec_pretty(&stats).map_err(io::Error::other)?,
    )?;
    Ok(stats)
}

pub(crate) fn last_twelve_months(stats: &UsageStats) -> Vec<(String, u64)> {
    let now = current_month();
    let (mut year, mut month) = now
        .split_once('-')
        .map(|(year, month)| {
            (
                year.parse::<i32>().unwrap_or(1970),
                month.parse::<i32>().unwrap_or(1),
            )
        })
        .unwrap_or((1970, 1));
    let mut months = Vec::with_capacity(12);
    for _ in 0..12 {
        months.push((
            format!("{year:04}-{month:02}"),
            *stats
                .monthly
                .get(&format!("{year:04}-{month:02}"))
                .unwrap_or(&0),
        ));
        month -= 1;
        if month == 0 {
            month = 12;
            year -= 1;
        }
    }
    months.reverse();
    months
}
