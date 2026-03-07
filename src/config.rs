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
#[version = 2]
pub struct EplConfig {
    pub api_key: String,
    pub default_tab: Tab,
    pub selected_nation_name: Option<String>,
    pub selected_competition_code: String,
    pub favorite_team_id: Option<u32>,
    pub refresh_interval_minutes: u16,
    pub last_refresh_epoch: i64,
}

impl Default for EplConfig {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            default_tab: Tab::Fixtures,
            selected_nation_name: None,
            selected_competition_code: "PL".to_string(),
            favorite_team_id: None,
            refresh_interval_minutes: 15,
            last_refresh_epoch: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, CosmicConfigEntry, PartialEq, Eq)]
#[version = 1]
struct EplConfigV1 {
    api_key: String,
    default_tab: Tab,
    selected_team_id: Option<u32>,
    refresh_interval_minutes: u16,
    last_refresh_epoch: i64,
}

impl Default for EplConfigV1 {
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

impl EplConfig {
    pub fn load(app_id: &str) -> Self {
        if let Ok(cfg) = cosmic_config::Config::new(app_id, Self::VERSION)
            && let Ok(v2) = Self::get_entry(&cfg)
        {
            return v2;
        }

        // Migrate legacy v1 config to v2.
        if let Ok(cfg_v1) = cosmic_config::Config::new(app_id, EplConfigV1::VERSION)
            && let Ok(v1) = EplConfigV1::get_entry(&cfg_v1)
        {
            let v2 = Self {
                api_key: v1.api_key,
                default_tab: match v1.default_tab {
                    Tab::Standings => Tab::Standings,
                    Tab::Fixtures | Tab::Results | Tab::Settings => Tab::Fixtures,
                },
                selected_nation_name: None,
                selected_competition_code: "PL".to_string(),
                favorite_team_id: v1.selected_team_id,
                refresh_interval_minutes: if v1.refresh_interval_minutes == 0 {
                    15
                } else {
                    v1.refresh_interval_minutes
                },
                last_refresh_epoch: v1.last_refresh_epoch,
            };
            v2.save(app_id);
            return v2;
        }

        Self::default()
    }

    pub fn save(&self, app_id: &str) {
        if let Ok(cfg) = cosmic_config::Config::new(app_id, Self::VERSION) {
            let _ = self.write_entry(&cfg);
        }
    }
}
