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
    fixtures_from_response, latest_results_from_response, standings_from_response,
    teams_from_response,
};

const API_BASE: &str = "https://api.football-data.org/v4";
const DATA_CACHE_TTL: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Error, Clone)]
pub enum ApiError {
    #[error("API key missing")]
    MissingApiKey,
    #[error("API key invalid")]
    Unauthorized,
    #[error("Forbidden endpoint")]
    Forbidden,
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
            Self::MissingApiKey => "API key is missing. Enter your football-data.org API key.",
            Self::Unauthorized => {
                "API key is invalid (HTTP 400/401). Check your football-data.org API key."
            }
            Self::Forbidden => "This endpoint is not available for your current API plan (HTTP 403).",
            Self::RateLimited => "Rate limit reached (HTTP 429). Please wait a few minutes.",
            Self::Timeout => "Request timed out. Check your network and try again.",
            Self::Network(_) => "Unable to reach football-data.org. Check your network connection.",
            Self::Http(_) => "football-data.org returned an error status.",
            Self::InvalidPayload(_) => "football-data.org returned an invalid payload.",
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
    fixtures_league: HashMap<String, CacheEntry<Vec<Fixture>>>,
    fixtures_team: HashMap<u32, CacheEntry<Vec<Fixture>>>,
    results_league: HashMap<String, CacheEntry<Vec<LatestResult>>>,
    results_team: HashMap<u32, CacheEntry<Vec<LatestResult>>>,
}

#[derive(Clone)]
pub struct ApiService {
    client: Client,
    cache: std::sync::Arc<Mutex<ApiCache>>,
}

impl ApiService {
    pub fn new() -> Self {
        let client = Client::builder()
            .user_agent("cosmic-applet-epl/0.2")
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
        {
            let cache = self.cache.lock().await;
            if let Some(entry) = cache
                .teams
                .get(competition_code)
                .filter(|e| e.expires_at > Instant::now())
            {
                return Ok(entry.value.clone());
            }
        }

        let endpoint = format!("competitions/{competition_code}/teams");
        let raw: TeamsResponse = self.request_json(api_key, &endpoint).await?;
        let teams = teams_from_response(raw);

        let mut cache = self.cache.lock().await;
        cache.teams.insert(
            competition_code.to_string(),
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
        {
            let cache = self.cache.lock().await;
            if let Some(entry) = cache
                .standings
                .get(competition_code)
                .filter(|e| e.expires_at > Instant::now())
            {
                return Ok(entry.value.clone());
            }
        }

        let endpoint = format!("competitions/{competition_code}/standings");
        let raw: StandingsResponse = self.request_json(api_key, &endpoint).await?;
        let standings = standings_from_response(raw);

        let mut cache = self.cache.lock().await;
        cache.standings.insert(
            competition_code.to_string(),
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
        favorite_team_id: Option<u32>,
    ) -> Result<Vec<Fixture>, ApiError> {
        if let Some(team_id) = favorite_team_id {
            return self.fetch_team_fixtures(api_key, team_id).await;
        }

        self.fetch_league_fixtures(api_key, competition_code).await
    }

    pub async fn fetch_results(
        &self,
        api_key: &str,
        competition_code: &str,
        favorite_team_id: Option<u32>,
    ) -> Result<Vec<LatestResult>, ApiError> {
        if let Some(team_id) = favorite_team_id {
            return self.fetch_team_results(api_key, team_id).await;
        }

        self.fetch_league_results(api_key, competition_code).await
    }

    pub async fn fetch_team_fixtures(
        &self,
        api_key: &str,
        team_id: u32,
    ) -> Result<Vec<Fixture>, ApiError> {
        {
            let cache = self.cache.lock().await;
            if let Some(entry) = cache
                .fixtures_team
                .get(&team_id)
                .filter(|e| e.expires_at > Instant::now())
            {
                return Ok(entry.value.clone());
            }
        }

        let endpoint = format!("teams/{team_id}/matches?status=SCHEDULED");
        let raw: MatchesResponse = self.request_json(api_key, &endpoint).await?;
        let mut fixtures = fixtures_from_response(raw);
        fixtures.sort_by(|a, b| a.utc_date.cmp(&b.utc_date));

        let mut cache = self.cache.lock().await;
        cache.fixtures_team.insert(
            team_id,
            CacheEntry {
                value: fixtures.clone(),
                expires_at: Instant::now() + DATA_CACHE_TTL,
            },
        );

        Ok(fixtures)
    }

    pub async fn fetch_team_results(
        &self,
        api_key: &str,
        team_id: u32,
    ) -> Result<Vec<LatestResult>, ApiError> {
        {
            let cache = self.cache.lock().await;
            if let Some(entry) = cache
                .results_team
                .get(&team_id)
                .filter(|e| e.expires_at > Instant::now())
            {
                return Ok(entry.value.clone());
            }
        }

        let endpoint = format!("teams/{team_id}/matches?status=FINISHED");
        let raw: MatchesResponse = self.request_json(api_key, &endpoint).await?;
        let mut results = latest_results_from_response(raw);
        results.sort_by(|a, b| b.utc_date.cmp(&a.utc_date));

        let mut cache = self.cache.lock().await;
        cache.results_team.insert(
            team_id,
            CacheEntry {
                value: results.clone(),
                expires_at: Instant::now() + DATA_CACHE_TTL,
            },
        );

        Ok(results)
    }

    fn is_cache_valid<T>(entry: &CacheEntry<T>) -> bool {
        entry.expires_at > Instant::now()
    }

    async fn fetch_league_fixtures(
        &self,
        api_key: &str,
        competition_code: &str,
    ) -> Result<Vec<Fixture>, ApiError> {
        {
            let cache = self.cache.lock().await;
            if let Some(entry) = cache
                .fixtures_league
                .get(competition_code)
                .filter(|e| Self::is_cache_valid(e))
            {
                return Ok(entry.value.clone());
            }
        }

        let endpoint = format!("competitions/{competition_code}/matches?status=SCHEDULED");
        let raw: MatchesResponse = self.request_json(api_key, &endpoint).await?;
        let mut fixtures = fixtures_from_response(raw);
        fixtures.sort_by(|a, b| a.utc_date.cmp(&b.utc_date));

        let mut cache = self.cache.lock().await;
        cache.fixtures_league.insert(
            competition_code.to_string(),
            CacheEntry {
                value: fixtures.clone(),
                expires_at: Instant::now() + DATA_CACHE_TTL,
            },
        );

        Ok(fixtures)
    }

    async fn fetch_league_results(
        &self,
        api_key: &str,
        competition_code: &str,
    ) -> Result<Vec<LatestResult>, ApiError> {
        {
            let cache = self.cache.lock().await;
            if let Some(entry) = cache
                .results_league
                .get(competition_code)
                .filter(|e| Self::is_cache_valid(e))
            {
                return Ok(entry.value.clone());
            }
        }

        let endpoint = format!("competitions/{competition_code}/matches?status=FINISHED");
        let raw: MatchesResponse = self.request_json(api_key, &endpoint).await?;
        let mut results = latest_results_from_response(raw);
        results.sort_by(|a, b| b.utc_date.cmp(&a.utc_date));

        let mut cache = self.cache.lock().await;
        cache.results_league.insert(
            competition_code.to_string(),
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
        if status == StatusCode::BAD_REQUEST || status == StatusCode::UNAUTHORIZED {
            return Err(ApiError::Unauthorized);
        }
        if status == StatusCode::FORBIDDEN {
            return Err(ApiError::Forbidden);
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
