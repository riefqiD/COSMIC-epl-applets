use serde::Deserialize;

const SUPPORTED_TIERS: [&str; 4] = ["TIER_ONE", "TIER_TWO", "TIER_THREE", "TIER_FOUR"];

#[derive(Debug, Clone, Default)]
pub struct Competition {
    pub name: String,
    pub emblem_url: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct CompetitionRef {
    pub code: String,
    pub name: String,
    pub emblem_url: Option<String>,
    pub area_name: String,
    pub area_code: Option<String>,
    pub area_flag_url: Option<String>,
    pub competition_type: Option<String>,
    pub plan_tier: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Team {
    pub id: u32,
    pub short_name: String,
    pub tla: Option<String>,
    pub crest_url: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct StandingRow {
    pub position: u32,
    pub team_id: u32,
    pub team_short_name: String,
    pub played: u32,
    pub won: u32,
    pub draw: u32,
    pub lost: u32,
    pub gd: i32,
    pub points: u32,
    pub crest_url: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Fixture {
    pub matchday: u32,
    pub utc_date: String,
    pub home_team_id: u32,
    pub home_short_name: String,
    pub home_crest_url: Option<String>,
    pub away_team_id: u32,
    pub away_short_name: String,
    pub away_crest_url: Option<String>,
    pub competition_code: Option<String>,
    pub competition_name: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct LatestResult {
    pub matchday: u32,
    pub utc_date: String,
    pub home_team_id: u32,
    pub home_short_name: String,
    pub home_crest_url: Option<String>,
    pub away_team_id: u32,
    pub away_short_name: String,
    pub away_crest_url: Option<String>,
    pub home_score: Option<i32>,
    pub away_score: Option<i32>,
    pub competition_code: Option<String>,
    pub competition_name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CompetitionsResponse {
    pub competitions: Vec<ApiCompetitionSummary>,
}

#[derive(Debug, Deserialize)]
pub struct TeamsResponse {
    pub teams: Vec<ApiTeam>,
}

#[derive(Debug, Deserialize)]
pub struct StandingsResponse {
    pub competition: Option<ApiCompetition>,
    pub standings: Vec<ApiStandingsGroup>,
}

#[derive(Debug, Deserialize)]
pub struct MatchesResponse {
    pub matches: Vec<ApiMatch>,
}

#[derive(Debug, Deserialize)]
pub struct ApiArea {
    pub name: Option<String>,
    pub code: Option<String>,
    pub flag: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ApiCompetitionSummary {
    pub code: Option<String>,
    pub name: Option<String>,
    pub emblem: Option<String>,
    #[serde(rename = "type")]
    pub competition_type: Option<String>,
    pub plan: Option<String>,
    pub area: Option<ApiArea>,
}

#[derive(Debug, Deserialize)]
pub struct ApiCompetition {
    pub code: Option<String>,
    pub name: Option<String>,
    pub emblem: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ApiTeam {
    pub id: u32,
    pub name: Option<String>,
    #[serde(rename = "shortName")]
    pub short_name: Option<String>,
    pub tla: Option<String>,
    pub crest: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ApiStandingsGroup {
    #[serde(rename = "type")]
    pub group_type: Option<String>,
    pub table: Vec<ApiStanding>,
}

#[derive(Debug, Deserialize)]
pub struct ApiStanding {
    pub position: u32,
    pub team: ApiTeam,
    #[serde(rename = "playedGames")]
    pub played_games: u32,
    pub won: u32,
    pub draw: u32,
    pub lost: u32,
    #[serde(rename = "goalDifference")]
    pub goal_difference: i32,
    pub points: u32,
}

#[derive(Debug, Deserialize)]
pub struct ApiMatch {
    pub matchday: Option<u32>,
    #[serde(rename = "utcDate")]
    pub utc_date: String,
    pub competition: Option<ApiCompetition>,
    pub score: Option<ApiScore>,
    #[serde(rename = "homeTeam")]
    pub home_team: ApiTeam,
    #[serde(rename = "awayTeam")]
    pub away_team: ApiTeam,
}

#[derive(Debug, Deserialize)]
pub struct ApiScore {
    #[serde(rename = "fullTime")]
    pub full_time: Option<ApiScoreFullTime>,
}

#[derive(Debug, Deserialize)]
pub struct ApiScoreFullTime {
    pub home: Option<i32>,
    pub away: Option<i32>,
}

pub fn normalize_team_name(team: &ApiTeam) -> String {
    team.short_name
        .clone()
        .or_else(|| team.tla.clone())
        .or_else(|| team.name.clone())
        .unwrap_or_else(|| format!("Team {}", team.id))
}

pub fn competitions_from_response(resp: CompetitionsResponse) -> Vec<CompetitionRef> {
    let mut competitions = resp
        .competitions
        .into_iter()
        .filter_map(|c| {
            let code = c.code.unwrap_or_default().trim().to_string();
            if code.is_empty() {
                return None;
            }

            let plan_tier = c.plan.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
            if let Some(ref tier) = plan_tier
                && !SUPPORTED_TIERS.contains(&tier.as_str())
            {
                return None;
            }

            let area_name = c
                .area
                .as_ref()
                .and_then(|a| a.name.clone())
                .unwrap_or_else(|| "Other".to_string());

            Some(CompetitionRef {
                code,
                name: c.name.unwrap_or_else(|| "Unknown Competition".to_string()),
                emblem_url: c.emblem,
                area_name,
                area_code: c.area.as_ref().and_then(|a| a.code.clone()),
                area_flag_url: c.area.and_then(|a| a.flag),
                competition_type: c
                    .competition_type
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty()),
                plan_tier,
            })
        })
        .collect::<Vec<_>>();

    competitions.sort_by(|a, b| {
        a.area_name
            .to_lowercase()
            .cmp(&b.area_name.to_lowercase())
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then(a.code.cmp(&b.code))
    });

    competitions
}

pub fn teams_from_response(resp: TeamsResponse) -> Vec<Team> {
    let mut teams = resp
        .teams
        .into_iter()
        .map(|t| Team {
            id: t.id,
            short_name: normalize_team_name(&t),
            tla: t.tla,
            crest_url: t.crest,
        })
        .collect::<Vec<_>>();

    teams.sort_by(|a, b| a.short_name.to_lowercase().cmp(&b.short_name.to_lowercase()));
    teams
}

pub fn standings_from_response(resp: StandingsResponse) -> (Competition, Vec<StandingRow>) {
    let competition = Competition {
        name: resp
            .competition
            .as_ref()
            .and_then(|c| c.name.clone())
            .unwrap_or_else(|| "Competition".to_string()),
        emblem_url: resp.competition.and_then(|c| c.emblem),
    };

    let total = resp
        .standings
        .into_iter()
        .find(|s| s.group_type.as_deref() == Some("TOTAL"))
        .map(|s| s.table)
        .unwrap_or_default();

    let rows = total
        .into_iter()
        .map(|row| StandingRow {
            position: row.position,
            team_id: row.team.id,
            team_short_name: normalize_team_name(&row.team),
            played: row.played_games,
            won: row.won,
            draw: row.draw,
            lost: row.lost,
            gd: row.goal_difference,
            points: row.points,
            crest_url: row.team.crest,
        })
        .collect::<Vec<_>>();

    (competition, rows)
}

pub fn fixtures_from_response(resp: MatchesResponse) -> Vec<Fixture> {
    resp.matches
        .into_iter()
        .map(|m| Fixture {
            matchday: m.matchday.unwrap_or(0),
            utc_date: m.utc_date,
            home_team_id: m.home_team.id,
            home_short_name: normalize_team_name(&m.home_team),
            home_crest_url: m.home_team.crest,
            away_team_id: m.away_team.id,
            away_short_name: normalize_team_name(&m.away_team),
            away_crest_url: m.away_team.crest,
            competition_code: m.competition.as_ref().and_then(|c| c.code.clone()),
            competition_name: m.competition.and_then(|c| c.name),
        })
        .collect()
}

pub fn latest_results_from_response(resp: MatchesResponse) -> Vec<LatestResult> {
    resp.matches
        .into_iter()
        .map(|m| LatestResult {
            matchday: m.matchday.unwrap_or(0),
            utc_date: m.utc_date,
            home_team_id: m.home_team.id,
            home_short_name: normalize_team_name(&m.home_team),
            home_crest_url: m.home_team.crest,
            away_team_id: m.away_team.id,
            away_short_name: normalize_team_name(&m.away_team),
            away_crest_url: m.away_team.crest,
            home_score: m
                .score
                .as_ref()
                .and_then(|s| s.full_time.as_ref())
                .and_then(|f| f.home),
            away_score: m
                .score
                .as_ref()
                .and_then(|s| s.full_time.as_ref())
                .and_then(|f| f.away),
            competition_code: m.competition.as_ref().and_then(|c| c.code.clone()),
            competition_name: m.competition.and_then(|c| c.name),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_filters_competitions_tier_1_to_4() {
        let json = r#"
        {
          "competitions": [
            {
              "code":"PL",
              "name":"Premier League",
              "emblem":"https://example.com/pl.svg",
              "type":"LEAGUE",
              "plan":"TIER_ONE",
              "area":{"name":"England","code":"ENG","flag":"https://example.com/eng.png"}
            },
            {
              "code":"EFL2",
              "name":"League Two",
              "type":"LEAGUE",
              "plan":"TIER_FOUR",
              "area":{"name":"England","code":"ENG"}
            },
            {
              "code":"BLM",
              "name":"Blocked Tier",
              "type":"LEAGUE",
              "plan":"TIER_FIVE",
              "area":{"name":"Nowhere"}
            }
          ]
        }
        "#;

        let parsed: CompetitionsResponse =
            serde_json::from_str(json).expect("valid competitions json");
        let competitions = competitions_from_response(parsed);

        assert_eq!(competitions.len(), 2);
        assert!(competitions.iter().any(|c| c.code == "PL"));
        assert!(competitions.iter().any(|c| c.code == "EFL2"));
    }

    #[test]
    fn parses_standings_with_emblem_and_crest() {
        let json = r#"
        {
          "competition": {"name":"Premier League","emblem":"https://example.com/pl.svg"},
          "standings":[
            {"type":"TOTAL","table":[
              {
                "position":1,
                "team":{"id":57,"shortName":"Arsenal","tla":"ARS","crest":"https://example.com/ars.png"},
                "playedGames":27,
                "won":20,
                "draw":5,
                "lost":2,
                "goalDifference":42,
                "points":65
              }
            ]}
          ]
        }
        "#;
        let parsed: StandingsResponse = serde_json::from_str(json).expect("valid standings json");
        let (competition, rows) = standings_from_response(parsed);

        assert_eq!(competition.name, "Premier League");
        assert_eq!(competition.emblem_url.as_deref(), Some("https://example.com/pl.svg"));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].crest_url.as_deref(), Some("https://example.com/ars.png"));
    }

    #[test]
    fn parses_fixtures_and_team_crests() {
        let json = r#"
        {
          "matches": [
            {
              "matchday": 29,
              "utcDate": "2026-03-12T20:00:00Z",
              "competition": {"code":"PL","name":"Premier League"},
              "homeTeam": {"id":57,"shortName":"Arsenal","crest":"https://example.com/ars.png"},
              "awayTeam": {"id":66,"shortName":"Aston Villa","crest":"https://example.com/av.png"}
            }
          ]
        }
        "#;
        let parsed: MatchesResponse = serde_json::from_str(json).expect("valid matches json");
        let fixtures = fixtures_from_response(parsed);

        assert_eq!(fixtures.len(), 1);
        assert_eq!(fixtures[0].home_crest_url.as_deref(), Some("https://example.com/ars.png"));
        assert_eq!(fixtures[0].away_crest_url.as_deref(), Some("https://example.com/av.png"));
        assert_eq!(fixtures[0].competition_code.as_deref(), Some("PL"));
        assert_eq!(fixtures[0].competition_name.as_deref(), Some("Premier League"));
    }

    #[test]
    fn parses_latest_results_with_competition_and_score() {
        let json = r#"
        {
          "matches": [
            {
              "matchday": 29,
              "utcDate": "2026-03-01T20:00:00Z",
              "competition": {"code":"FAC","name":"FA Cup"},
              "score": {"fullTime":{"home":2,"away":1}},
              "homeTeam": {"id":57,"shortName":"Arsenal","crest":"https://example.com/ars.png"},
              "awayTeam": {"id":66,"shortName":"Aston Villa","crest":"https://example.com/av.png"}
            }
          ]
        }
        "#;
        let parsed: MatchesResponse = serde_json::from_str(json).expect("valid matches json");
        let results = latest_results_from_response(parsed);

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].competition_code.as_deref(), Some("FAC"));
        assert_eq!(results[0].competition_name.as_deref(), Some("FA Cup"));
        assert_eq!(results[0].home_score, Some(2));
        assert_eq!(results[0].away_score, Some(1));
    }
}
