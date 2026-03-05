use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use reqwest::{Client, StatusCode};
use serde::de::DeserializeOwned;
use thiserror::Error;
use tokio::sync::Mutex;

use crate::model::{
    Competition, CompetitionRef, CompetitionsResponse, Fixture, LatestResult, MatchesResponse,
    StandingRow, StandingsResponse, Team, TeamsResponse, competitions_from_response,
    fixtures_from_response, results_from_response, standings_from_response, teams_from_response,
};

const API_BASE: &str = "https://api.football-data.org/v4";
const DATA_CACHE_TTL: Duration = Duration::from_secs(5 * 60);
const LATEST_RESULTS_LIMIT: usize = 10;

#[derive(Debug, Error, Clone)]
pub enum ApiError {
    #[error("API key missing")]
    MissingApiKey,
    #[error("API key invalid")]
    Unauthorized,
    #[error("API rate limit exceeded")]
    RateLimited,
    #[error("Network timeout")]
    Timeout,
    #[error("Network error: {0}")]
    Network(String),
    #[error("HTTP error status {0}")]
    Http(u16),
    #[error("Invalid API payload: {0}")]
    InvalidPayload(String),
}

impl ApiError {
    pub fn user_message(&self) -> &'static str {
        match self {
            Self::MissingApiKey => {
                "API key is missing. Enter your football-data.org API key in settings."
            }
            Self::Unauthorized => "Invalid API key (401). Check your football-data.org API key.",
            Self::RateLimited => "Rate limit reached (429). Wait a few minutes and refresh again.",
            Self::Timeout => "Request timed out. Check your internet connection and try again.",
            Self::Network(_) => "Cannot reach the API. Check your internet connection.",
            Self::Http(_) => "The API returned an error status.",
            Self::InvalidPayload(_) => "The API response payload is invalid.",
        }
    }
}

#[derive(Debug, Clone)]
struct CacheEntry<T> {
    value: T,
    expires_at: Instant,
}

#[derive(Default)]
struct ApiCache {
    competitions: Option<CacheEntry<Vec<CompetitionRef>>>,
    teams: HashMap<String, CacheEntry<Vec<Team>>>,
    standings: HashMap<String, CacheEntry<(Competition, Vec<StandingRow>)>>,
    fixtures_all: HashMap<String, CacheEntry<Vec<Fixture>>>,
    fixtures_filtered: HashMap<(String, Option<u32>), CacheEntry<Vec<Fixture>>>,
    results_all: HashMap<String, CacheEntry<Vec<LatestResult>>>,
    results_filtered: HashMap<(String, Option<u32>), CacheEntry<Vec<LatestResult>>>,
}

#[derive(Clone)]
pub struct ApiService {
    client: Client,
    cache: std::sync::Arc<Mutex<ApiCache>>,
}

impl ApiService {
    pub fn new() -> Self {
        let client = Client::builder()
            .user_agent("cosmic-applet-epl/0.1")
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| Client::new());

        Self {
            client,
            cache: std::sync::Arc::new(Mutex::new(ApiCache::default())),
        }
    }

    pub async fn invalidate(&self) {
        let mut cache = self.cache.lock().await;
        *cache = ApiCache::default();
    }

    pub async fn fetch_competitions(&self, api_key: &str) -> Result<Vec<CompetitionRef>, ApiError> {
        {
            let cache = self.cache.lock().await;
            if let Some(entry) = cache
                .competitions
                .as_ref()
                .filter(|e| e.expires_at > Instant::now())
            {
                return Ok(entry.value.clone());
            }
        }

        let raw: CompetitionsResponse = self.request_json(api_key, "competitions").await?;
        let competitions = competitions_from_response(raw);

        let mut cache = self.cache.lock().await;
        cache.competitions = Some(CacheEntry {
            value: competitions.clone(),
            expires_at: Instant::now() + DATA_CACHE_TTL,
        });

        Ok(competitions)
    }

    pub async fn fetch_teams(
        &self,
        api_key: &str,
        competition_code: &str,
    ) -> Result<Vec<Team>, ApiError> {
        let league = league_key(competition_code);

        {
            let cache = self.cache.lock().await;
            if let Some(entry) = cache
                .teams
                .get(&league)
                .filter(|e| e.expires_at > Instant::now())
            {
                return Ok(entry.value.clone());
            }
        }

        let endpoint = competition_endpoint(&league, "teams");
        let raw: TeamsResponse = self.request_json(api_key, &endpoint).await?;
        let teams = teams_from_response(raw);

        let mut cache = self.cache.lock().await;
        cache.teams.insert(
            league,
            CacheEntry {
                value: teams.clone(),
                expires_at: Instant::now() + DATA_CACHE_TTL,
            },
        );

        Ok(teams)
    }

    pub async fn fetch_standings(
        &self,
        api_key: &str,
        competition_code: &str,
    ) -> Result<(Competition, Vec<StandingRow>), ApiError> {
        let league = league_key(competition_code);

        {
            let cache = self.cache.lock().await;
            if let Some(entry) = cache
                .standings
                .get(&league)
                .filter(|e| e.expires_at > Instant::now())
            {
                return Ok(entry.value.clone());
            }
        }

        let endpoint = competition_endpoint(&league, "standings");
        let raw: StandingsResponse = self.request_json(api_key, &endpoint).await?;
        let standings = standings_from_response(raw);

        let mut cache = self.cache.lock().await;
        cache.standings.insert(
            league,
            CacheEntry {
                value: standings.clone(),
                expires_at: Instant::now() + DATA_CACHE_TTL,
            },
        );

        Ok(standings)
    }

    pub async fn fetch_fixtures(
        &self,
        api_key: &str,
        competition_code: &str,
        team_id: Option<u32>,
    ) -> Result<Vec<Fixture>, ApiError> {
        let league = league_key(competition_code);
        let filtered = filtered_key(&league, team_id);

        {
            let cache = self.cache.lock().await;
            if let Some(entry) = cache
                .fixtures_filtered
                .get(&filtered)
                .filter(|e| e.expires_at > Instant::now())
            {
                return Ok(entry.value.clone());
            }
        }

        let fixtures_all = {
            let cache = self.cache.lock().await;
            cache
                .fixtures_all
                .get(&league)
                .filter(|e| e.expires_at > Instant::now())
                .map(|e| e.value.clone())
        };

        let mut fixtures = if let Some(cached) = fixtures_all {
            cached
        } else {
            let endpoint = competition_endpoint(&league, "matches?status=SCHEDULED");
            let raw: MatchesResponse = self.request_json(api_key, &endpoint).await?;
            let mut parsed = fixtures_from_response(raw);
            parsed.sort_by(|a, b| a.utc_date.cmp(&b.utc_date));

            let mut cache = self.cache.lock().await;
            cache.fixtures_all.insert(
                league.clone(),
                CacheEntry {
                    value: parsed.clone(),
                    expires_at: Instant::now() + DATA_CACHE_TTL,
                },
            );
            parsed
        };

        if let Some(id) = team_id {
            fixtures.retain(|m| m.home_team_id == id || m.away_team_id == id);
        }

        let mut cache = self.cache.lock().await;
        cache.fixtures_filtered.insert(
            filtered,
            CacheEntry {
                value: fixtures.clone(),
                expires_at: Instant::now() + DATA_CACHE_TTL,
            },
        );

        Ok(fixtures)
    }

    pub async fn fetch_latest_results(
        &self,
        api_key: &str,
        competition_code: &str,
        team_id: Option<u32>,
    ) -> Result<Vec<LatestResult>, ApiError> {
        let league = league_key(competition_code);
        let filtered = filtered_key(&league, team_id);

        {
            let cache = self.cache.lock().await;
            if let Some(entry) = cache
                .results_filtered
                .get(&filtered)
                .filter(|e| e.expires_at > Instant::now())
            {
                return Ok(entry.value.clone());
            }
        }

        let results_all = {
            let cache = self.cache.lock().await;
            cache
                .results_all
                .get(&league)
                .filter(|e| e.expires_at > Instant::now())
                .map(|e| e.value.clone())
        };

        let mut results = if let Some(cached) = results_all {
            cached
        } else {
            let endpoint = competition_endpoint(&league, "matches?status=FINISHED");
            let raw: MatchesResponse = self.request_json(api_key, &endpoint).await?;
            let mut parsed = results_from_response(raw);
            parsed.sort_by(|a, b| b.utc_date.cmp(&a.utc_date));
            parsed.truncate(LATEST_RESULTS_LIMIT);

            let mut cache = self.cache.lock().await;
            cache.results_all.insert(
                league.clone(),
                CacheEntry {
                    value: parsed.clone(),
                    expires_at: Instant::now() + DATA_CACHE_TTL,
                },
            );
            parsed
        };

        if let Some(id) = team_id {
            results.retain(|m| m.home_team_id == id || m.away_team_id == id);
        }

        let mut cache = self.cache.lock().await;
        cache.results_filtered.insert(
            filtered,
            CacheEntry {
                value: results.clone(),
                expires_at: Instant::now() + DATA_CACHE_TTL,
            },
        );

        Ok(results)
    }

    async fn request_json<T: DeserializeOwned>(
        &self,
        api_key: &str,
        endpoint: &str,
    ) -> Result<T, ApiError> {
        if api_key.trim().is_empty() {
            return Err(ApiError::MissingApiKey);
        }

        let url = format!("{API_BASE}/{endpoint}");
        let response = self
            .client
            .get(url)
            .header("X-Auth-Token", api_key)
            .send()
            .await
            .map_err(map_reqwest_error)?;

        let status = response.status();
        if status == StatusCode::UNAUTHORIZED {
            return Err(ApiError::Unauthorized);
        }
        if status == StatusCode::TOO_MANY_REQUESTS {
            return Err(ApiError::RateLimited);
        }
        if !status.is_success() {
            return Err(ApiError::Http(status.as_u16()));
        }

        response
            .json::<T>()
            .await
            .map_err(|e| ApiError::InvalidPayload(e.to_string()))
    }
}

fn map_reqwest_error(err: reqwest::Error) -> ApiError {
    if err.is_timeout() {
        ApiError::Timeout
    } else {
        ApiError::Network(err.to_string())
    }
}

fn league_key(competition_code: &str) -> String {
    competition_code.trim().to_ascii_uppercase()
}

fn filtered_key(competition_code: &str, team_id: Option<u32>) -> (String, Option<u32>) {
    (league_key(competition_code), team_id)
}

fn competition_endpoint(competition_code: &str, suffix: &str) -> String {
    format!("competitions/{}/{}", league_key(competition_code), suffix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn competition_endpoint_uses_dynamic_code() {
        assert_eq!(
            competition_endpoint("pl", "standings"),
            "competitions/PL/standings"
        );
        assert_eq!(competition_endpoint("sa", "teams"), "competitions/SA/teams");
    }

    #[test]
    fn filtered_key_is_isolated_by_league() {
        let a = filtered_key("PL", Some(57));
        let b = filtered_key("PD", Some(57));
        assert_ne!(a, b);
    }

    #[test]
    fn api_error_user_messages_are_english() {
        assert_eq!(
            ApiError::MissingApiKey.user_message(),
            "API key is missing. Enter your football-data.org API key in settings."
        );
        assert_eq!(
            ApiError::Unauthorized.user_message(),
            "Invalid API key (401). Check your football-data.org API key."
        );
        assert_eq!(
            ApiError::RateLimited.user_message(),
            "Rate limit reached (429). Wait a few minutes and refresh again."
        );
        assert_eq!(
            ApiError::Timeout.user_message(),
            "Request timed out. Check your internet connection and try again."
        );
        assert_eq!(
            ApiError::Network("err".to_string()).user_message(),
            "Cannot reach the API. Check your internet connection."
        );
        assert_eq!(
            ApiError::Http(500).user_message(),
            "The API returned an error status."
        );
        assert_eq!(
            ApiError::InvalidPayload("err".to_string()).user_message(),
            "The API response payload is invalid."
        );
    }
}
