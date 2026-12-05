//! Daily keystroke & cumulative petting statistics persisted atomically in `stats.toml`.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::SystemInformation::GetLocalTime;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DailyStats {
    pub stats_day: String,
    pub today_keys: u64,
    pub total_pet_sessions: u64,
}

impl Default for DailyStats {
    fn default() -> Self {
        Self {
            stats_day: today_date_string(),
            today_keys: 0,
            total_pet_sessions: 0,
        }
    }
}

/// Formats local calendar date (`YYYY-MM-DD`) via Win32 `GetLocalTime` (zero extra crates).
pub fn today_date_string() -> String {
    let st: SYSTEMTIME = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02}", st.wYear, st.wMonth, st.wDay)
}

impl DailyStats {
    pub fn stats_path() -> Option<PathBuf> {
        let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("LOCALAPPDATA"))?;
        Some(PathBuf::from(base).join("MaruDesktop").join("stats.toml"))
    }

    pub fn load() -> Self {
        let today = today_date_string();
        let Some(path) = Self::stats_path() else {
            return Self::default();
        };
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let mut stats: Self = toml::from_str(&raw).unwrap_or_default();
        if stats.stats_day != today {
            stats.stats_day = today;
            stats.today_keys = 0;
        }
        stats
    }

    /// Records a single keystroke (handling midnight rollover) and flushes atomically every 10 keys.
    pub fn record_keystroke(&mut self) -> u64 {
        let today = today_date_string();
        if today != self.stats_day {
            self.stats_day = today;
            self.today_keys = 1;
            self.save();
        } else {
            self.today_keys += 1;
            if self.today_keys.is_multiple_of(10) {
                self.save();
            }
        }
        self.today_keys
    }

    pub fn record_pet_sessions(&mut self, total: u64) {
        if total != self.total_pet_sessions {
            self.total_pet_sessions = total;
            self.save();
        }
    }

    /// Atomic write via `.tmp` + rename.
    pub fn save(&self) {
        let Some(path) = Self::stats_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let Ok(serialized) = toml::to_string_pretty(self) else {
            return;
        };
        let tmp = path.with_extension("toml.tmp");
        if fs::write(&tmp, &serialized).is_ok() && fs::rename(&tmp, &path).is_err() {
            let _ = fs::remove_file(&path);
            if fs::rename(&tmp, &path).is_err() {
                let _ = fs::write(&path, &serialized);
                let _ = fs::remove_file(&tmp);
            }
        }
    }
}
