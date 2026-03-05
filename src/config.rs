use std::collections::BTreeMap;

use cosmic::cosmic_config::{self, CosmicConfigEntry, cosmic_config_derive::CosmicConfigEntry};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Tab {
    Standings,
    Fixtures,
    Results,
    Settings,
}

impl Default for Tab {
    fn default() -> Self {
        Self::Fixtures
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, CosmicConfigEntry, PartialEq, Eq)]
#[version = 1]
struct LegacyEplConfigV1 {
    pub api_key: String,
    pub default_tab: Tab,
    pub selected_team_id: Option<u32>,
    pub refresh_interval_minutes: u16,
    pub last_refresh_epoch: i64,
}

impl Default for LegacyEplConfigV1 {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            default_tab: Tab::Fixtures,
            selected_team_id: None,
            refresh_interval_minutes: 5,
            last_refresh_epoch: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, CosmicConfigEntry, PartialEq, Eq)]
#[version = 2]
struct LegacyEplConfigV2 {
    pub api_key: String,
    pub default_tab: Tab,
    pub selected_competition_code: String,
    pub selected_team_by_competition: BTreeMap<String, u32>,
    pub selected_team_id: Option<u32>,
    pub refresh_interval_minutes: u16,
    pub last_refresh_epoch: i64,
}

impl Default for LegacyEplConfigV2 {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            default_tab: Tab::Fixtures,
            selected_competition_code: "PL".to_string(),
            selected_team_by_competition: BTreeMap::new(),
            selected_team_id: None,
            refresh_interval_minutes: 5,
            last_refresh_epoch: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, CosmicConfigEntry, PartialEq, Eq)]
#[version = 3]
pub struct EplConfig {
    pub api_key: String,
    pub default_tab: Tab,
    pub selected_competition_code: String,
    pub selected_team_by_competition: BTreeMap<String, u32>,
    pub selected_team_id: Option<u32>,
    pub refresh_interval_minutes: u16,
    pub last_refresh_epoch: i64,
    pub timezone_offset_minutes: Option<i16>,
}

impl Default for EplConfig {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            default_tab: Tab::Fixtures,
            selected_competition_code: "PL".to_string(),
            selected_team_by_competition: BTreeMap::new(),
            selected_team_id: None,
            refresh_interval_minutes: 5,
            last_refresh_epoch: 0,
            timezone_offset_minutes: None,
        }
    }
}

impl EplConfig {
    pub fn load(app_id: &str) -> Self {
        let mut v3_fallback: Option<Self> = None;

        if let Ok(cfg) = cosmic_config::Config::new(app_id, Self::VERSION) {
            match Self::get_entry(&cfg) {
                Ok(value) => return value,
                Err((_errs, fallback)) => {
                    v3_fallback = Some(fallback);
                }
            }
        }

        if let Ok(legacy_cfg) = cosmic_config::Config::new(app_id, LegacyEplConfigV2::VERSION) {
            let legacy = match LegacyEplConfigV2::get_entry(&legacy_cfg) {
                Ok(value) => value,
                Err((_errs, fallback)) => fallback,
            };

            let migrated = Self {
                api_key: legacy.api_key,
                default_tab: legacy.default_tab,
                selected_competition_code: legacy.selected_competition_code,
                selected_team_by_competition: legacy.selected_team_by_competition,
                selected_team_id: legacy.selected_team_id,
                refresh_interval_minutes: legacy.refresh_interval_minutes,
                last_refresh_epoch: legacy.last_refresh_epoch,
                timezone_offset_minutes: None,
            };

            if let Some(existing_v3) = v3_fallback.as_ref()
                && has_non_default_user_state(existing_v3)
            {
                return existing_v3.clone();
            }

            return migrated;
        }

        if let Ok(legacy_cfg) = cosmic_config::Config::new(app_id, LegacyEplConfigV1::VERSION) {
            let legacy = match LegacyEplConfigV1::get_entry(&legacy_cfg) {
                Ok(value) => value,
                Err((_errs, fallback)) => fallback,
            };

            let mut selected_team_by_competition = BTreeMap::new();
            if let Some(team_id) = legacy.selected_team_id {
                selected_team_by_competition.insert("PL".to_string(), team_id);
            }

            let migrated = Self {
                api_key: legacy.api_key,
                default_tab: legacy.default_tab,
                selected_competition_code: "PL".to_string(),
                selected_team_by_competition,
                selected_team_id: legacy.selected_team_id,
                refresh_interval_minutes: legacy.refresh_interval_minutes,
                last_refresh_epoch: legacy.last_refresh_epoch,
                timezone_offset_minutes: None,
            };

            if let Some(existing_v3) = v3_fallback.as_ref()
                && has_non_default_user_state(existing_v3)
            {
                return existing_v3.clone();
            }

            return migrated;
        }

        v3_fallback.unwrap_or_default()
    }

    pub fn save(&self, app_id: &str) {
        if let Ok(cfg) = cosmic_config::Config::new(app_id, Self::VERSION) {
            let _ = self.write_entry(&cfg);
        }
    }
}

fn has_non_default_user_state(cfg: &EplConfig) -> bool {
    !cfg.api_key.trim().is_empty()
        || cfg.selected_team_id.is_some()
        || !cfg.selected_team_by_competition.is_empty()
        || cfg.default_tab != Tab::Fixtures
        || cfg.refresh_interval_minutes != 5
        || cfg.last_refresh_epoch != 0
        || cfg.selected_competition_code.trim().to_ascii_uppercase() != "PL"
        || cfg.timezone_offset_minutes.is_some()
}
