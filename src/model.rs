use serde::Deserialize;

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
    pub team_tla: Option<String>,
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
    pub home_score: Option<i16>,
    pub away_score: Option<i16>,
}

#[derive(Debug, Deserialize)]
pub struct CompetitionsResponse {
    pub competitions: Vec<ApiCompetitionRef>,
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
pub struct ApiCompetition {
    pub name: Option<String>,
    pub emblem: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ApiCompetitionRef {
    pub code: Option<String>,
    pub name: Option<String>,
    pub emblem: Option<String>,
    #[serde(rename = "type")]
    pub competition_type: Option<String>,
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
    #[serde(rename = "homeTeam")]
    pub home_team: ApiTeam,
    #[serde(rename = "awayTeam")]
    pub away_team: ApiTeam,
    pub score: Option<ApiScore>,
}

#[derive(Debug, Deserialize)]
pub struct ApiScore {
    #[serde(rename = "fullTime")]
    pub full_time: Option<ApiFullTimeScore>,
}

#[derive(Debug, Deserialize)]
pub struct ApiFullTimeScore {
    pub home: Option<i16>,
    pub away: Option<i16>,
}

pub fn normalize_team_name(team: &ApiTeam) -> String {
    team.short_name
        .clone()
        .or_else(|| team.tla.clone())
        .or_else(|| team.name.clone())
        .unwrap_or_else(|| format!("Team {}", team.id))
}

pub fn competitions_from_response(resp: CompetitionsResponse) -> Vec<CompetitionRef> {
    let mut leagues = resp
        .competitions
        .into_iter()
        .filter_map(|item| {
            if item.competition_type.as_deref() != Some("LEAGUE") {
                return None;
            }

            let code = item.code?.trim().to_string();
            if code.is_empty() {
                return None;
            }

            let name = item
                .name
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| code.clone());

            Some(CompetitionRef {
                code,
                name,
                emblem_url: item.emblem,
            })
        })
        .collect::<Vec<_>>();

    leagues.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    leagues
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

    teams.sort_by(|a, b| {
        a.short_name
            .to_lowercase()
            .cmp(&b.short_name.to_lowercase())
    });
    teams
}

pub fn standings_from_response(resp: StandingsResponse) -> (Competition, Vec<StandingRow>) {
    let competition = Competition {
        name: resp
            .competition
            .as_ref()
            .and_then(|c| c.name.clone())
            .unwrap_or_else(|| "Competition".to_string()),
        emblem_url: resp.competition.as_ref().and_then(|c| c.emblem.clone()),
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
            team_tla: row.team.tla,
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
        })
        .collect()
}

pub fn results_from_response(resp: MatchesResponse) -> Vec<LatestResult> {
    resp.matches
        .into_iter()
        .map(|m| {
            let (home_score, away_score) = match m.score.and_then(|s| s.full_time) {
                Some(full_time) => (full_time.home, full_time.away),
                None => (None, None),
            };

            LatestResult {
                matchday: m.matchday.unwrap_or(0),
                utc_date: m.utc_date,
                home_team_id: m.home_team.id,
                home_short_name: normalize_team_name(&m.home_team),
                home_crest_url: m.home_team.crest,
                away_team_id: m.away_team.id,
                away_short_name: normalize_team_name(&m.away_team),
                away_crest_url: m.away_team.crest,
                home_score,
                away_score,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_competitions_only_league_with_code() {
        let json = r#"
        {
          "competitions":[
            {"code":"PL","name":"Premier League","type":"LEAGUE","emblem":"https://example.com/pl.svg"},
            {"code":"CL","name":"UEFA Champions League","type":"CUP","emblem":"https://example.com/cl.svg"},
            {"code":"","name":"Invalid League","type":"LEAGUE","emblem":null}
          ]
        }
        "#;

        let parsed: CompetitionsResponse =
            serde_json::from_str(json).expect("valid competitions json");
        let leagues = competitions_from_response(parsed);

        assert_eq!(leagues.len(), 1);
        assert_eq!(leagues[0].code, "PL");
        assert_eq!(leagues[0].name, "Premier League");
        assert_eq!(
            leagues[0].emblem_url.as_deref(),
            Some("https://example.com/pl.svg")
        );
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
        assert_eq!(
            competition.emblem_url.as_deref(),
            Some("https://example.com/pl.svg")
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].team_tla.as_deref(), Some("ARS"));
        assert_eq!(
            rows[0].crest_url.as_deref(),
            Some("https://example.com/ars.png")
        );
    }

    #[test]
    fn parses_fixtures_and_team_crests() {
        let json = r#"
        {
          "matches": [
            {
              "matchday": 29,
              "utcDate": "2026-03-12T20:00:00Z",
              "homeTeam": {"id":57,"shortName":"Arsenal","crest":"https://example.com/ars.png"},
              "awayTeam": {"id":66,"shortName":"Aston Villa","crest":"https://example.com/av.png"}
            }
          ]
        }
        "#;
        let parsed: MatchesResponse = serde_json::from_str(json).expect("valid matches json");
        let fixtures = fixtures_from_response(parsed);

        assert_eq!(fixtures.len(), 1);
        assert_eq!(
            fixtures[0].home_crest_url.as_deref(),
            Some("https://example.com/ars.png")
        );
        assert_eq!(
            fixtures[0].away_crest_url.as_deref(),
            Some("https://example.com/av.png")
        );
    }

    #[test]
    fn parses_latest_results_with_score_and_crests() {
        let json = r#"
        {
          "matches": [
            {
              "matchday": 28,
              "utcDate": "2026-03-01T16:30:00Z",
              "homeTeam": {"id":57,"shortName":"Arsenal","crest":"https://example.com/ars.png"},
              "awayTeam": {"id":65,"shortName":"Man City","crest":"https://example.com/mci.png"},
              "score": {
                "fullTime": {
                  "home": 2,
                  "away": 1
                }
              }
            }
          ]
        }
        "#;
        let parsed: MatchesResponse =
            serde_json::from_str(json).expect("valid finished matches json");
        let results = results_from_response(parsed);

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].home_score, Some(2));
        assert_eq!(results[0].away_score, Some(1));
        assert_eq!(
            results[0].home_crest_url.as_deref(),
            Some("https://example.com/ars.png")
        );
        assert_eq!(
            results[0].away_crest_url.as_deref(),
            Some("https://example.com/mci.png")
        );
    }
}
