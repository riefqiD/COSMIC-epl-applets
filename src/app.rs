use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

use chrono::{DateTime, Local, Utc};
use cosmic::{
    Element, Task, app,
    iced::{
        self, Alignment, Length, Rectangle, Subscription,
        platform_specific::shell::wayland::commands::popup::{destroy_popup, get_popup},
        widget::{column, row},
        window,
    },
    theme,
    widget::{
        Column, Image, Row, button, container, divider,
        icon::{self},
        rectangle_tracker::{RectangleTracker, RectangleUpdate, rectangle_tracker_subscription},
        scrollable, text, text_input,
        tooltip::{Position as TooltipPosition, tooltip},
    },
};

use crate::{
    api::{ApiError, ApiService},
    config::{EplConfig, Tab},
    logo::{LogoCache, LogoHandle, fetch_logo},
    model::{Competition, CompetitionRef, Fixture, LatestResult, StandingRow, Team},
};

const LOGO_CACHE_TTL: Duration = Duration::from_secs(60 * 60);
const DEFAULT_COMPETITION_CODE: &str = "PL";
const POPUP_WIDTH: f32 = 820.0;
const POPUP_HEIGHT: f32 = 580.0;
const PANEL_WIDTH: f32 = 840.0;
const PANEL_PRIMARY_WIDTH: f32 = 360.0;
const PANEL_MARQUEE_WIDTH: f32 = 440.0;
const PANEL_MARQUEE_WIDTH_CHARS: usize = 66;
const PANEL_MAX_FIXTURES: usize = 5;
const PICKER_COLUMNS: usize = 6;
const FAVORITE_PICKER_COLUMNS: usize = 9;
const FAVORITE_PICKER_GAP: f32 = 3.0;
const FAVORITE_PICKER_ICON_SIZE: f32 = 21.0;
const FAVORITE_PICKER_CELL_WIDTH: f32 = 31.0;
const FAVORITE_PICKER_CELL_HEIGHT: f32 = 31.0;
const PICKER_ICON_SIZE: f32 = 16.0;
const PICKER_CELL_WIDTH: f32 = 24.0;
const PICKER_CELL_HEIGHT: f32 = 24.0;
const MAX_VISIBLE_ROWS: usize = 12;
const MAX_PICKER_ICONS: usize = 30;
const MAX_LOGO_DOWNLOAD_CONCURRENCY: usize = 2;

#[derive(Debug, Clone)]
pub(crate) struct LoadedData {
    competitions: Vec<CompetitionRef>,
    resolved_nation_name: Option<String>,
    resolved_competition_code: String,
    competition: Competition,
    teams: Vec<Team>,
    standings: Option<Vec<StandingRow>>,
    fixtures: Option<Vec<Fixture>>,
    results: Option<Vec<LatestResult>>,
    panel_fixtures: Vec<Fixture>,
}

#[derive(Debug, Clone)]
pub enum Message {
    TogglePopup,
    CloseRequested(window::Id),
    Rectangle(RectangleUpdate<u32>),
    RefreshTick,
    MarqueeTick,
    SwitchTab(Tab),
    ToggleNationPicker,
    ToggleLeaguePicker,
    ToggleFavoriteTeamPicker,
    SelectNation(String),
    SelectLeague(String),
    SelectFavoriteTeam(Option<u32>),
    ApiKeyChanged(String),
    ApplyApiKey,
    RefreshNow,
    DataLoaded(Result<LoadedData, ApiError>),
    LogoLoaded(String, Result<LogoHandle, crate::logo::LogoError>),
    ConfigChanged(EplConfig),
}

pub struct EplApplet {
    core: cosmic::app::Core,
    popup: Option<window::Id>,
    rectangle_tracker: Option<RectangleTracker<u32>>,
    rectangle: Rectangle,

    config: EplConfig,
    api_key_input: String,
    current_tab: Tab,

    api: ApiService,
    competitions: Vec<CompetitionRef>,
    competition: Competition,
    teams: Vec<Team>,
    standings: Vec<StandingRow>,
    fixtures: Vec<Fixture>,
    results: Vec<LatestResult>,

    panel_fixtures: Vec<Fixture>,
    panel_primary_fixture_text: String,
    panel_marquee_source: String,
    panel_marquee_index: usize,

    loading: bool,
    error: Option<String>,
    last_refresh_instant: Option<Instant>,

    nation_picker_open: bool,
    league_picker_open: bool,
    favorite_team_picker_open: bool,

    logo_cache: LogoCache,
    inflight_logos: HashSet<String>,
}

impl Default for EplApplet {
    fn default() -> Self {
        Self {
            core: cosmic::app::Core::default(),
            popup: None,
            rectangle_tracker: None,
            rectangle: Rectangle::default(),
            config: EplConfig::default(),
            api_key_input: String::new(),
            current_tab: Tab::Fixtures,
            api: ApiService::new(),
            competitions: Vec::new(),
            competition: Competition {
                name: "Competition".to_string(),
                emblem_url: None,
            },
            teams: Vec::new(),
            standings: Vec::new(),
            fixtures: Vec::new(),
            results: Vec::new(),
            panel_fixtures: Vec::new(),
            panel_primary_fixture_text: "Set API key in Settings".to_string(),
            panel_marquee_source: String::new(),
            panel_marquee_index: 0,
            loading: false,
            error: None,
            last_refresh_instant: None,
            nation_picker_open: false,
            league_picker_open: false,
            favorite_team_picker_open: false,
            logo_cache: LogoCache::new(LOGO_CACHE_TTL),
            inflight_logos: HashSet::new(),
        }
    }
}

impl cosmic::Application for EplApplet {
    type Message = Message;
    type Executor = cosmic::SingleThreadExecutor;
    type Flags = ();
    const APP_ID: &'static str = "com.qay.CosmicEplApplet";

    fn init(core: app::Core, _flags: Self::Flags) -> (Self, app::Task<Self::Message>) {
        let config = EplConfig::load(Self::APP_ID);
        let api_key_input = config.api_key.clone();
        let mut app = Self {
            core,
            current_tab: config.default_tab,
            api_key_input,
            config,
            ..Default::default()
        };

        let task = if app.config.api_key.trim().is_empty() {
            app.set_panel_status("Set API key in Settings");
            Task::none()
        } else {
            app.load_data(false)
        };

        (app, task)
    }

    fn core(&self) -> &cosmic::app::Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut cosmic::app::Core {
        &mut self.core
    }

    fn style(&self) -> Option<cosmic::iced::theme::Style> {
        Some(cosmic::applet::style())
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            rectangle_tracker_subscription(0).map(|evt| Message::Rectangle(evt.1)),
            iced::time::every(Duration::from_secs(30)).map(|_| Message::RefreshTick),
            iced::time::every(Duration::from_millis(220)).map(|_| Message::MarqueeTick),
            self.core.watch_config(Self::APP_ID).map(|update| {
                for err in update.errors {
                    eprintln!("config watch error: {err}");
                }
                Message::ConfigChanged(update.config)
            }),
        ])
    }

    fn update(&mut self, message: Self::Message) -> app::Task<Self::Message> {
        match message {
            Message::TogglePopup => {
                if let Some(id) = self.popup.take() {
                    self.close_all_pickers();
                    return destroy_popup(id);
                }

                let new_id = window::Id::unique();
                self.popup = Some(new_id);

                let Some(main_window) = self.core.main_window_id() else {
                    return Task::none();
                };

                let mut popup_settings =
                    self.core
                        .applet
                        .get_popup_settings(main_window, new_id, None, None, None);

                let Rectangle {
                    x,
                    y,
                    width,
                    height,
                } = self.rectangle;
                popup_settings.positioner.anchor_rect = Rectangle::<i32> {
                    x: x.max(1.0) as i32,
                    y: y.max(1.0) as i32,
                    width: width.max(1.0) as i32,
                    height: height.max(1.0) as i32,
                };

                let popup_task = get_popup(popup_settings);
                if self.should_refresh_now() || self.competitions.is_empty() {
                    return Task::batch([popup_task, self.load_data(false)]);
                }
                return popup_task;
            }
            Message::CloseRequested(id) => {
                if Some(id) == self.popup {
                    self.popup = None;
                    self.close_all_pickers();
                }
            }
            Message::Rectangle(update) => match update {
                RectangleUpdate::Init(tracker) => self.rectangle_tracker = Some(tracker),
                RectangleUpdate::Rectangle(rect) => self.rectangle = rect.1,
            },
            Message::RefreshTick => {
                self.logo_cache.prune_expired();
                if self.popup.is_some() && !self.loading && self.should_refresh_now() {
                    return self.load_data(false);
                }
            }
            Message::MarqueeTick => {
                let source_len = self.panel_marquee_source.chars().count();
                if source_len > PANEL_MARQUEE_WIDTH_CHARS {
                    self.panel_marquee_index = (self.panel_marquee_index + 1) % source_len;
                }
            }
            Message::SwitchTab(tab) => {
                self.current_tab = tab;
                self.config.default_tab = tab;
                self.config.save(Self::APP_ID);
                self.close_all_pickers();
                if self.popup.is_some() {
                    return self.load_data(false);
                }
            }
            Message::ToggleNationPicker => {
                self.nation_picker_open = !self.nation_picker_open;
                self.league_picker_open = false;
                self.favorite_team_picker_open = false;
            }
            Message::ToggleLeaguePicker => {
                self.league_picker_open = !self.league_picker_open;
                self.nation_picker_open = false;
                self.favorite_team_picker_open = false;
            }
            Message::ToggleFavoriteTeamPicker => {
                self.favorite_team_picker_open = !self.favorite_team_picker_open;
                self.nation_picker_open = false;
                self.league_picker_open = false;
            }
            Message::SelectNation(nation) => {
                self.config.selected_nation_name = Some(nation.clone());
                if let Some(code) = self.first_competition_code_for_nation(&nation) {
                    if self.config.selected_competition_code != code {
                        self.config.selected_competition_code = code;
                        self.config.favorite_team_id = None;
                    }
                }
                self.config.save(Self::APP_ID);
                self.nation_picker_open = false;
                return self.load_data(false);
            }
            Message::SelectLeague(code) => {
                self.config.selected_competition_code = code.clone();
                if let Some(comp) = self.competitions.iter().find(|c| c.code == code) {
                    self.config.selected_nation_name = Some(comp.area_name.clone());
                }
                self.config.favorite_team_id = None;
                self.config.save(Self::APP_ID);
                self.league_picker_open = false;
                self.favorite_team_picker_open = false;
                return self.load_data(false);
            }
            Message::SelectFavoriteTeam(team_id) => {
                self.config.favorite_team_id = team_id;
                self.config.save(Self::APP_ID);
                self.favorite_team_picker_open = false;
                return self.load_data(false);
            }
            Message::ApiKeyChanged(api_key) => {
                self.api_key_input = api_key;
                self.error = None;
            }
            Message::ApplyApiKey => {
                self.config.api_key = self.api_key_input.trim().to_string();
                self.config.save(Self::APP_ID);
                self.last_refresh_instant = None;
                return self.load_data(true);
            }
            Message::RefreshNow => {
                return self.load_data(true);
            }
            Message::DataLoaded(result) => match result {
                Ok(data) => {
                    self.loading = false;
                    self.error = None;

                    if self.config.selected_nation_name != data.resolved_nation_name {
                        self.config.selected_nation_name = data.resolved_nation_name.clone();
                    }
                    if self.config.selected_competition_code != data.resolved_competition_code {
                        self.config.selected_competition_code = data.resolved_competition_code;
                    }

                    self.competitions = data.competitions;
                    self.competition = data.competition;
                    self.teams = data.teams;

                    if let Some(standings) = data.standings {
                        self.standings = standings;
                    }
                    if let Some(fixtures) = data.fixtures {
                        self.fixtures = fixtures;
                    }
                    if let Some(results) = data.results {
                        self.results = results;
                    }

                    self.panel_fixtures = data.panel_fixtures;
                    self.rebuild_panel_texts();

                    self.last_refresh_instant = Some(Instant::now());
                    self.config.last_refresh_epoch = Utc::now().timestamp();
                    self.config.refresh_interval_minutes =
                        self.config.refresh_interval_minutes.max(1);
                    self.config.save(Self::APP_ID);

                    return self.queue_logo_downloads();
                }
                Err(err) => {
                    self.loading = false;
                    if matches!(
                        err,
                        ApiError::MissingApiKey | ApiError::Unauthorized | ApiError::Forbidden
                    ) {
                        self.clear_loaded_data();
                    }
                    self.set_panel_status(err.user_message());
                    self.error = Some(err.user_message().to_string());
                }
            },
            Message::LogoLoaded(url, result) => {
                self.inflight_logos.remove(&url);
                if let Ok(handle) = result {
                    self.logo_cache.insert_logo(url, handle);
                }
                return self.queue_logo_downloads();
            }
            Message::ConfigChanged(cfg) => {
                if self.config != cfg {
                    self.config = cfg;
                    self.api_key_input = self.config.api_key.clone();
                    self.current_tab = self.config.default_tab;
                }
            }
        }

        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let primary_text = if self.panel_primary_fixture_text.is_empty() {
            "No upcoming fixtures".to_string()
        } else {
            self.panel_primary_fixture_text.clone()
        };
        let marquee_text = {
            let text = self.panel_marquee_window_text();
            if text.is_empty() {
                " ".to_string()
            } else {
                text
            }
        };

        let primary = self
            .core
            .applet
            .text(primary_text)
            .width(Length::Fixed(PANEL_PRIMARY_WIDTH))
            .wrapping(iced::widget::text::Wrapping::None);
        let marquee = self
            .core
            .applet
            .text(marquee_text)
            .width(Length::Fixed(PANEL_MARQUEE_WIDTH))
            .wrapping(iced::widget::text::Wrapping::None);
        let separator = self
            .core
            .applet
            .text("|")
            .wrapping(iced::widget::text::Wrapping::None);

        let panel_row = row![primary, separator, marquee]
            .spacing(2)
            .align_y(Alignment::Center);

        let panel = container(panel_row)
            .width(Length::Fixed(PANEL_WIDTH))
            .padding([2, 24, 2, 2]);

        let clickable = button::custom(panel).on_press(Message::TogglePopup);
        self.core.applet.autosize_window(clickable).into()
    }

    fn view_window(&self, _id: window::Id) -> Element<'_, Message> {
        let mut content = Column::new().spacing(10).padding([12, 10]);

        content = content.push(self.header_view());
        content = content.push(self.tab_buttons_view());

        if self.loading {
            content = content.push(
                container(text::body("Loading data..."))
                    .padding(8)
                    .width(Length::Fill),
            );
        }

        if let Some(error) = self.error.as_ref() {
            content = content.push(
                container(text::body(error.clone()))
                    .padding(8)
                    .width(Length::Fill),
            );
        }

        content = content.push(match self.current_tab {
            Tab::Standings => self.standings_view(),
            Tab::Fixtures => self.fixtures_view(),
            Tab::Results => self.results_view(),
            Tab::Settings => self.settings_view(),
        });

        let scroller = scrollable(content)
            .height(Length::Fixed(POPUP_HEIGHT))
            .width(Length::Fixed(POPUP_WIDTH));

        self.core
            .applet
            .popup_container(container(scroller).width(Length::Fixed(POPUP_WIDTH)))
            .into()
    }

    fn on_close_requested(&self, id: window::Id) -> Option<Message> {
        Some(Message::CloseRequested(id))
    }
}

impl EplApplet {
    fn should_refresh_now(&self) -> bool {
        if self.config.api_key.trim().is_empty() {
            return false;
        }

        if self.last_refresh_instant.is_none() {
            return true;
        }

        let interval = Duration::from_secs(self.config.refresh_interval_minutes.max(1) as u64 * 60);
        self.last_refresh_instant
            .map(|i| i.elapsed() >= interval)
            .unwrap_or(true)
    }

    fn load_data(&mut self, force_refresh: bool) -> app::Task<Message> {
        if self.config.api_key.trim().is_empty() {
            self.loading = false;
            self.clear_loaded_data();
            self.set_panel_status("Set API key in Settings");
            self.error =
                Some("API key is missing. Enter your football-data.org API key.".to_string());
            return Task::none();
        }

        self.loading = true;
        self.error = None;

        let api = self.api.clone();
        let api_key = self.config.api_key.clone();
        let current_tab = self.current_tab;
        let selected_nation_name = self.config.selected_nation_name.clone();
        let selected_competition_code = self.config.selected_competition_code.clone();
        let favorite_team_id = self.config.favorite_team_id;

        Task::perform(
            async move {
                if force_refresh {
                    api.invalidate().await;
                }

                let competitions = api.fetch_competitions(&api_key).await?;
                let (resolved_nation_name, resolved_competition_code) = resolve_selection(
                    &competitions,
                    selected_nation_name,
                    selected_competition_code,
                );

                let teams = api
                    .fetch_teams(&api_key, &resolved_competition_code)
                    .await
                    .unwrap_or_default();

                let default_comp = competitions
                    .iter()
                    .find(|c| c.code == resolved_competition_code)
                    .cloned()
                    .unwrap_or_else(|| CompetitionRef {
                        code: DEFAULT_COMPETITION_CODE.to_string(),
                        name: "Competition".to_string(),
                        ..CompetitionRef::default()
                    });

                let mut competition = Competition {
                    name: default_comp.name.clone(),
                    emblem_url: default_comp.emblem_url.clone(),
                };

                let panel_fixtures = api
                    .fetch_fixtures(&api_key, &resolved_competition_code, favorite_team_id)
                    .await?;

                let mut standings = None;
                let mut fixtures = None;
                let mut results = None;

                match current_tab {
                    Tab::Standings => {
                        let (competition_from_api, table) = api
                            .fetch_standings(&api_key, &resolved_competition_code)
                            .await?;
                        competition = competition_from_api;
                        standings = Some(table);
                    }
                    Tab::Fixtures => {
                        fixtures = Some(panel_fixtures.clone());
                    }
                    Tab::Results => {
                        results = Some(
                            api.fetch_results(
                                &api_key,
                                &resolved_competition_code,
                                favorite_team_id,
                            )
                            .await?,
                        );
                    }
                    Tab::Settings => {}
                }

                Ok::<LoadedData, ApiError>(LoadedData {
                    competitions,
                    resolved_nation_name,
                    resolved_competition_code,
                    competition,
                    teams,
                    standings,
                    fixtures,
                    results,
                    panel_fixtures,
                })
            },
            |result| cosmic::Action::App(Message::DataLoaded(result)),
        )
    }

    fn queue_logo_downloads(&mut self) -> app::Task<Message> {
        if self.inflight_logos.len() >= MAX_LOGO_DOWNLOAD_CONCURRENCY {
            return Task::none();
        }

        let mut urls = Vec::new();
        self.push_logo_url(&mut urls, self.competition.emblem_url.as_deref());

        if let Some(flag_url) = self.selected_nation_flag_url() {
            self.push_logo_url(&mut urls, Some(flag_url));
        }

        for comp in self
            .leagues_for_selected_nation()
            .into_iter()
            .take(MAX_PICKER_ICONS)
        {
            self.push_logo_url(&mut urls, comp.emblem_url.as_deref());
            self.push_logo_url(&mut urls, comp.area_flag_url.as_deref());
        }

        for team in self.teams.iter().take(MAX_PICKER_ICONS) {
            self.push_logo_url(&mut urls, team.crest_url.as_deref());
        }

        for row in self.standings.iter().take(MAX_VISIBLE_ROWS) {
            self.push_logo_url(&mut urls, row.crest_url.as_deref());
        }

        for fixture in self.fixtures.iter().take(MAX_VISIBLE_ROWS) {
            self.push_logo_url(&mut urls, fixture.home_crest_url.as_deref());
            self.push_logo_url(&mut urls, fixture.away_crest_url.as_deref());
        }

        for result in self.results.iter().take(MAX_VISIBLE_ROWS) {
            self.push_logo_url(&mut urls, result.home_crest_url.as_deref());
            self.push_logo_url(&mut urls, result.away_crest_url.as_deref());
        }

        for fixture in self.panel_fixtures.iter().take(PANEL_MAX_FIXTURES) {
            self.push_logo_url(&mut urls, fixture.home_crest_url.as_deref());
            self.push_logo_url(&mut urls, fixture.away_crest_url.as_deref());
        }

        let available_slots =
            MAX_LOGO_DOWNLOAD_CONCURRENCY.saturating_sub(self.inflight_logos.len());
        if available_slots == 0 {
            return Task::none();
        }

        let mut tasks = Vec::new();
        for url in urls {
            if tasks.len() >= available_slots {
                break;
            }
            if self.logo_cache.get_logo_cached(&url).is_some() {
                continue;
            }
            if !self.inflight_logos.insert(url.clone()) {
                continue;
            }

            tasks.push(Task::perform(fetch_logo(url.clone()), move |res| {
                cosmic::Action::App(Message::LogoLoaded(url, res))
            }));
        }

        Task::batch(tasks)
    }

    fn push_logo_url(&self, urls: &mut Vec<String>, maybe_url: Option<&str>) {
        let Some(url) = maybe_url else {
            return;
        };
        if url.is_empty() {
            return;
        }
        if urls.iter().any(|v| v == url) {
            return;
        }
        urls.push(url.to_string());
    }

    fn header_view(&self) -> Element<'_, Message> {
        let logo = self.competition_logo_view(20.0);
        let title = text::title3(if self.competition.name.is_empty() {
            "Competition"
        } else {
            &self.competition.name
        });
        let refresh = button::icon(
            icon::from_name("view-refresh-symbolic")
                .size(16)
                .symbolic(true),
        )
        .on_press(Message::RefreshNow);

        row![
            logo,
            title,
            iced::widget::Space::new().width(Length::Fill),
            refresh
        ]
        .align_y(Alignment::Center)
        .spacing(8)
        .into()
    }

    fn tab_buttons_view(&self) -> Element<'_, Message> {
        let standings_btn = if self.current_tab == Tab::Standings {
            button::suggested("Standings")
        } else {
            button::standard("Standings")
        }
        .on_press(Message::SwitchTab(Tab::Standings));

        let fixtures_btn = if self.current_tab == Tab::Fixtures {
            button::suggested("Fixtures")
        } else {
            button::standard("Fixtures")
        }
        .on_press(Message::SwitchTab(Tab::Fixtures));

        let results_btn = if self.current_tab == Tab::Results {
            button::suggested("Results")
        } else {
            button::standard("Results")
        }
        .on_press(Message::SwitchTab(Tab::Results));

        let settings_btn = if self.current_tab == Tab::Settings {
            button::suggested("Settings")
        } else {
            button::standard("Settings")
        }
        .on_press(Message::SwitchTab(Tab::Settings));

        row![standings_btn, fixtures_btn, results_btn, settings_btn]
            .spacing(8)
            .into()
    }

    fn standings_view(&self) -> Element<'_, Message> {
        if self.standings.is_empty() {
            return container(text::body("No standings data available."))
                .padding(8)
                .into();
        }

        let mut list = Column::new().spacing(6);
        list = list.push(
            row![
                text::caption("#").width(Length::Fixed(24.0)),
                text::caption("Team").width(Length::Fill),
                text::caption("P").width(Length::Fixed(20.0)),
                text::caption("W").width(Length::Fixed(20.0)),
                text::caption("D").width(Length::Fixed(20.0)),
                text::caption("L").width(Length::Fixed(20.0)),
                text::caption("GD").width(Length::Fixed(28.0)),
                text::caption("Pts").width(Length::Fixed(28.0)),
            ]
            .spacing(6),
        );

        for row_data in &self.standings {
            let logo = self.team_logo_view(
                row_data.crest_url.as_deref(),
                &row_data.team_short_name,
                18.0,
            );
            let team_cell = row![logo, text::body(row_data.team_short_name.clone())]
                .spacing(6)
                .align_y(Alignment::Center)
                .width(Length::Fill);

            list = list.push(
                row![
                    text::body(row_data.position.to_string()).width(Length::Fixed(24.0)),
                    team_cell,
                    text::body(row_data.played.to_string()).width(Length::Fixed(20.0)),
                    text::body(row_data.won.to_string()).width(Length::Fixed(20.0)),
                    text::body(row_data.draw.to_string()).width(Length::Fixed(20.0)),
                    text::body(row_data.lost.to_string()).width(Length::Fixed(20.0)),
                    text::body(row_data.gd.to_string()).width(Length::Fixed(28.0)),
                    text::body(row_data.points.to_string()).width(Length::Fixed(28.0)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }

        scrollable(list.height(Length::Shrink)).into()
    }

    fn fixtures_view(&self) -> Element<'_, Message> {
        if self.fixtures.is_empty() {
            return container(text::body("No upcoming fixtures found."))
                .padding(8)
                .into();
        }

        let mut fixtures_col = Column::new().spacing(8);
        for fixture in &self.fixtures {
            fixtures_col = fixtures_col.push(self.fixture_card(fixture));
        }

        scrollable(fixtures_col).height(Length::Fill).into()
    }

    fn results_view(&self) -> Element<'_, Message> {
        if self.results.is_empty() {
            return container(text::body("No results found.")).padding(8).into();
        }

        let mut results_col = Column::new().spacing(8);
        for result in &self.results {
            results_col = results_col.push(self.result_card(result));
        }

        scrollable(results_col).height(Length::Fill).into()
    }

    fn settings_view(&self) -> Element<'_, Message> {
        let nation_text = self
            .config
            .selected_nation_name
            .clone()
            .unwrap_or_else(|| "Not selected".to_string());

        let league_text = self
            .selected_competition()
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "Not selected".to_string());

        let favorite_text = self
            .config
            .favorite_team_id
            .and_then(|id| {
                self.teams
                    .iter()
                    .find(|t| t.id == id)
                    .map(|t| t.short_name.clone())
            })
            .unwrap_or_else(|| "All Teams".to_string());

        let input = text_input::text_input("football-data.org API key", &self.api_key_input)
            .on_input(Message::ApiKeyChanged)
            .on_submit(|_| Message::ApplyApiKey)
            .padding(8);

        let mut content = Column::new().spacing(8);

        content = content.push(text::caption("Nation"));
        content = content.push(
            row![
                text::body(nation_text),
                iced::widget::Space::new().width(Length::Fill),
                button::standard(if self.nation_picker_open {
                    "Hide Nations"
                } else {
                    "Choose Nation"
                })
                .on_press(Message::ToggleNationPicker)
            ]
            .align_y(Alignment::Center),
        );
        if self.nation_picker_open {
            content = content.push(self.nation_icon_grid());
        }

        content = content.push(divider::horizontal::default());
        content = content.push(text::caption("League"));
        content = content.push(
            row![
                text::body(league_text),
                iced::widget::Space::new().width(Length::Fill),
                button::standard(if self.league_picker_open {
                    "Hide Leagues"
                } else {
                    "Choose League"
                })
                .on_press(Message::ToggleLeaguePicker)
            ]
            .align_y(Alignment::Center),
        );
        if self.league_picker_open {
            content = content.push(self.league_icon_grid());
        }

        content = content.push(divider::horizontal::default());
        content = content.push(text::caption("Favorite Team"));
        content = content.push(
            row![
                text::body(favorite_text),
                iced::widget::Space::new().width(Length::Fill),
                button::standard(if self.favorite_team_picker_open {
                    "Hide Teams"
                } else {
                    "Choose Team"
                })
                .on_press(Message::ToggleFavoriteTeamPicker)
            ]
            .align_y(Alignment::Center),
        );
        if self.favorite_team_picker_open {
            content = content.push(self.favorite_team_icon_grid());
        }

        content = content.push(divider::horizontal::default());
        content = content.push(text::caption("API Key"));
        content = content.push(input);
        content = content.push(
            row![
                button::suggested("Apply & Refresh").on_press(Message::ApplyApiKey),
                iced::widget::Space::new().width(Length::Fill),
            ]
            .align_y(Alignment::Center),
        );
        content = content.push(text::caption(
            "Get API key: https://www.football-data.org/client/register",
        ));

        scrollable(content).into()
    }

    fn fixture_card(&self, fixture: &Fixture) -> Element<'_, Message> {
        let home_logo = self.team_logo_view(
            fixture.home_crest_url.as_deref(),
            &fixture.home_short_name,
            18.0,
        );
        let away_logo = self.team_logo_view(
            fixture.away_crest_url.as_deref(),
            &fixture.away_short_name,
            18.0,
        );

        let teams = row![
            home_logo,
            text::body(fixture.home_short_name.clone()),
            text::body("vs"),
            away_logo,
            text::body(fixture.away_short_name.clone())
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let competition_label = text::caption(self.fixture_competition_label(fixture));
        let time_label = text::caption(self.format_match_time(&fixture.utc_date));

        container(column![competition_label, time_label, teams].spacing(4))
            .padding(8)
            .class(theme::Container::List)
            .into()
    }

    fn result_card(&self, result: &LatestResult) -> Element<'_, Message> {
        let home_logo = self.team_logo_view(
            result.home_crest_url.as_deref(),
            &result.home_short_name,
            18.0,
        );
        let away_logo = self.team_logo_view(
            result.away_crest_url.as_deref(),
            &result.away_short_name,
            18.0,
        );

        let score = format!(
            "{} - {}",
            result
                .home_score
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".to_string()),
            result
                .away_score
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".to_string())
        );

        let teams = row![
            home_logo,
            text::body(result.home_short_name.clone()),
            text::body(score),
            away_logo,
            text::body(result.away_short_name.clone())
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let competition_label = text::caption(self.result_competition_label(result));
        let time_label = text::caption(self.format_match_time(&result.utc_date));

        container(column![competition_label, time_label, teams].spacing(4))
            .padding(8)
            .class(theme::Container::List)
            .into()
    }

    fn nation_icon_grid(&self) -> Element<'_, Message> {
        let nations = self.nations();
        let mut grid = Column::new().spacing(6);
        let mut row_widget = Row::new().spacing(6);
        let mut count_in_row = 0usize;

        for nation in nations.into_iter().take(MAX_PICKER_ICONS) {
            let selected = self.config.selected_nation_name.as_deref() == Some(nation.as_str());
            let icon = self.nation_flag_view(&nation, PICKER_ICON_SIZE);
            let button = self.icon_choice_button(
                icon,
                &nation,
                Message::SelectNation(nation.clone()),
                selected,
            );
            row_widget = row_widget.push(button);
            count_in_row += 1;
            if count_in_row == PICKER_COLUMNS {
                grid = grid.push(row_widget);
                row_widget = Row::new().spacing(6);
                count_in_row = 0;
            }
        }

        if count_in_row > 0 {
            grid = grid.push(row_widget);
        }

        scrollable(grid).height(Length::Fixed(120.0)).into()
    }

    fn league_icon_grid(&self) -> Element<'_, Message> {
        let leagues = self.leagues_for_selected_nation();
        let mut grid = Column::new().spacing(6);
        let mut row_widget = Row::new().spacing(6);
        let mut count_in_row = 0usize;

        for league in leagues.into_iter().take(MAX_PICKER_ICONS) {
            let selected = self.config.selected_competition_code == league.code;
            let icon = self.league_logo_view(league, PICKER_ICON_SIZE);
            let button = self.icon_choice_button(
                icon,
                &format!("{} ({})", league.name, league.code),
                Message::SelectLeague(league.code.clone()),
                selected,
            );
            row_widget = row_widget.push(button);
            count_in_row += 1;
            if count_in_row == PICKER_COLUMNS {
                grid = grid.push(row_widget);
                row_widget = Row::new().spacing(6);
                count_in_row = 0;
            }
        }

        if count_in_row > 0 {
            grid = grid.push(row_widget);
        }

        scrollable(grid).height(Length::Fixed(120.0)).into()
    }

    fn favorite_team_icon_grid(&self) -> Element<'_, Message> {
        let mut grid = Column::new().spacing(FAVORITE_PICKER_GAP);
        let mut row_widget = Row::new().spacing(FAVORITE_PICKER_GAP);
        let mut count_in_row = 0usize;

        let all_teams_icon = icon::from_name("view-grid-symbolic")
            .size(FAVORITE_PICKER_ICON_SIZE as u16)
            .symbolic(true)
            .into();
        row_widget = row_widget.push(self.favorite_icon_choice_button(
            all_teams_icon,
            "All Teams",
            Message::SelectFavoriteTeam(None),
            self.config.favorite_team_id.is_none(),
        ));
        count_in_row += 1;

        for team in &self.teams {
            let selected = self.config.favorite_team_id == Some(team.id);
            let icon = self.team_logo_view(
                team.crest_url.as_deref(),
                &team.short_name,
                FAVORITE_PICKER_ICON_SIZE,
            );
            let button = self.favorite_icon_choice_button(
                icon,
                &team.short_name,
                Message::SelectFavoriteTeam(Some(team.id)),
                selected,
            );
            row_widget = row_widget.push(button);
            count_in_row += 1;
            if count_in_row == FAVORITE_PICKER_COLUMNS {
                grid = grid.push(row_widget);
                row_widget = Row::new().spacing(FAVORITE_PICKER_GAP);
                count_in_row = 0;
            }
        }

        if count_in_row > 0 {
            grid = grid.push(row_widget);
        }

        let total_items = self.teams.len() + 1;
        let total_rows = (total_items + FAVORITE_PICKER_COLUMNS - 1) / FAVORITE_PICKER_COLUMNS;
        let visible_rows = total_rows.clamp(1, 3);
        let grid_height = (visible_rows as f32 * FAVORITE_PICKER_CELL_HEIGHT)
            + ((visible_rows.saturating_sub(1)) as f32 * FAVORITE_PICKER_GAP)
            + 8.0;

        let padded_grid = container(grid).padding([0, 8, 0, 0]);
        scrollable(padded_grid)
            .height(Length::Fixed(grid_height))
            .width(Length::Fill)
            .into()
    }

    fn favorite_icon_choice_button<'a>(
        &self,
        icon_view: Element<'a, Message>,
        tooltip_label: &str,
        on_press: Message,
        selected: bool,
    ) -> Element<'a, Message> {
        let frame_class = if selected {
            theme::Container::Primary
        } else {
            theme::Container::List
        };

        let icon_frame = container(icon_view)
            .padding(2)
            .class(frame_class)
            .width(Length::Fixed(FAVORITE_PICKER_CELL_WIDTH))
            .height(Length::Fixed(FAVORITE_PICKER_CELL_HEIGHT))
            .center_x(Length::Fill)
            .center_y(Length::Fill);

        let btn = button::custom(icon_frame)
            .class(theme::Button::Transparent)
            .padding(0)
            .on_press(on_press);

        tooltip(
            btn,
            text::caption(tooltip_label.to_string()),
            TooltipPosition::Top,
        )
        .into()
    }

    fn icon_choice_button<'a>(
        &self,
        icon_view: Element<'a, Message>,
        tooltip_label: &str,
        on_press: Message,
        selected: bool,
    ) -> Element<'a, Message> {
        let frame_class = if selected {
            theme::Container::Primary
        } else {
            theme::Container::List
        };

        let icon_frame = container(icon_view)
            .padding(2)
            .class(frame_class)
            .width(Length::Fixed(PICKER_CELL_WIDTH))
            .height(Length::Fixed(PICKER_CELL_HEIGHT))
            .center_x(Length::Fill)
            .center_y(Length::Fill);

        let btn = button::custom(icon_frame)
            .class(theme::Button::Transparent)
            .padding(0)
            .on_press(on_press);

        tooltip(
            btn,
            text::caption(tooltip_label.to_string()),
            TooltipPosition::Top,
        )
        .into()
    }

    fn competition_logo_view(&self, size: f32) -> Element<'_, Message> {
        if let Some(url) = self.competition.emblem_url.as_deref()
            && let Some(handle) = self.logo_cache.get_logo_cached(url)
        {
            return Image::new(handle)
                .width(Length::Fixed(size))
                .height(Length::Fixed(size))
                .into();
        }

        icon::from_name("applications-games-symbolic")
            .size(size as u16)
            .symbolic(true)
            .into()
    }

    fn team_logo_view(
        &self,
        crest_url: Option<&str>,
        team_name: &str,
        size: f32,
    ) -> Element<'_, Message> {
        if let Some(url) = crest_url
            && let Some(handle) = self.logo_cache.get_logo_cached(url)
        {
            return Image::new(handle)
                .width(Length::Fixed(size))
                .height(Length::Fixed(size))
                .into();
        }

        let initials = team_initials(team_name);
        container(text::caption(initials))
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .class(theme::Container::List)
            .into()
    }

    fn nation_flag_view(&self, nation: &str, size: f32) -> Element<'_, Message> {
        if let Some(url) = self
            .competitions
            .iter()
            .find(|c| c.area_name == nation)
            .and_then(|c| c.area_flag_url.as_deref())
            && let Some(handle) = self.logo_cache.get_logo_cached(url)
        {
            return Image::new(handle)
                .width(Length::Fixed(size))
                .height(Length::Fixed(size))
                .into();
        }

        let initials = nation
            .split_whitespace()
            .take(2)
            .map(|p| p.chars().next().unwrap_or('?').to_ascii_uppercase())
            .collect::<String>();

        container(text::caption(if initials.is_empty() {
            "??".to_string()
        } else {
            initials
        }))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .class(theme::Container::List)
        .into()
    }

    fn league_logo_view<'a>(&self, league: &'a CompetitionRef, size: f32) -> Element<'a, Message> {
        if let Some(url) = league.emblem_url.as_deref()
            && let Some(handle) = self.logo_cache.get_logo_cached(url)
        {
            return Image::new(handle)
                .width(Length::Fixed(size))
                .height(Length::Fixed(size))
                .into();
        }

        container(text::caption(league.code.clone()))
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .class(theme::Container::List)
            .into()
    }

    fn format_match_time(&self, utc: &str) -> String {
        DateTime::parse_from_rfc3339(utc)
            .map(|dt| {
                dt.with_timezone(&Local)
                    .format("%a, %d %b %H:%M")
                    .to_string()
            })
            .unwrap_or_else(|_| utc.to_string())
    }

    fn fixture_competition_label(&self, fixture: &Fixture) -> String {
        self.competition_label(
            fixture.competition_name.as_deref(),
            fixture.competition_code.as_deref(),
        )
    }

    fn result_competition_label(&self, result: &LatestResult) -> String {
        self.competition_label(
            result.competition_name.as_deref(),
            result.competition_code.as_deref(),
        )
    }

    fn competition_label(&self, name: Option<&str>, code: Option<&str>) -> String {
        match (name, code) {
            (Some(name), Some(code)) if !name.is_empty() && !code.is_empty() => {
                format!("{name} ({code})")
            }
            (Some(name), _) if !name.is_empty() => name.to_string(),
            (_, Some(code)) if !code.is_empty() => code.to_string(),
            _ => {
                let fallback_name = self
                    .selected_competition()
                    .map(|c| c.name.as_str())
                    .unwrap_or("Competition");
                let fallback_code = self
                    .selected_competition()
                    .map(|c| c.code.as_str())
                    .unwrap_or(DEFAULT_COMPETITION_CODE);
                format!("{fallback_name} ({fallback_code})")
            }
        }
    }

    fn rebuild_panel_texts(&mut self) {
        let mut fixtures = self.panel_fixtures.clone();
        fixtures.sort_by(|a, b| a.utc_date.cmp(&b.utc_date));
        fixtures.truncate(PANEL_MAX_FIXTURES);

        if fixtures.is_empty() {
            self.panel_primary_fixture_text = "No upcoming fixtures".to_string();
            self.panel_marquee_source.clear();
            self.panel_marquee_index = 0;
            return;
        }

        self.panel_primary_fixture_text = self.panel_fixture_text(&fixtures[0]);

        let mut marquee_items = Vec::new();
        if fixtures.len() == 1 {
            marquee_items.push(self.panel_fixture_text(&fixtures[0]));
        } else {
            for fixture in fixtures.iter().skip(1) {
                marquee_items.push(self.panel_fixture_text(fixture));
            }
            marquee_items.push(self.panel_fixture_text(&fixtures[0]));
        }

        self.panel_marquee_source = marquee_items.join("   •   ");
        self.panel_marquee_index = 0;
    }

    fn panel_fixture_text(&self, fixture: &Fixture) -> String {
        let comp = fixture
            .competition_code
            .as_deref()
            .or_else(|| self.selected_competition().map(|c| c.code.as_str()))
            .unwrap_or(DEFAULT_COMPETITION_CODE);

        if fixture.matchday > 0 {
            format!(
                "{comp} MD{} {} vs {} • {}",
                fixture.matchday,
                fixture.home_short_name,
                fixture.away_short_name,
                self.format_match_time(&fixture.utc_date)
            )
        } else {
            format!(
                "{comp} {} vs {} • {}",
                fixture.home_short_name,
                fixture.away_short_name,
                self.format_match_time(&fixture.utc_date)
            )
        }
    }

    fn panel_marquee_window_text(&self) -> String {
        if self.panel_marquee_source.is_empty() {
            return String::new();
        }

        let chars = self.panel_marquee_source.chars().collect::<Vec<_>>();
        if chars.len() <= PANEL_MARQUEE_WIDTH_CHARS {
            return self.panel_marquee_source.clone();
        }

        let mut out = String::with_capacity(PANEL_MARQUEE_WIDTH_CHARS);
        for i in 0..PANEL_MARQUEE_WIDTH_CHARS {
            let idx = (self.panel_marquee_index + i) % chars.len();
            out.push(chars[idx]);
        }
        out
    }

    fn selected_competition(&self) -> Option<&CompetitionRef> {
        self.competitions
            .iter()
            .find(|c| c.code == self.config.selected_competition_code)
    }

    fn selected_nation_flag_url(&self) -> Option<&str> {
        let nation = self.config.selected_nation_name.as_deref()?;
        self.competitions
            .iter()
            .find(|c| c.area_name == nation)
            .and_then(|c| c.area_flag_url.as_deref())
    }

    fn nations(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut nations = Vec::new();
        for competition in &self.competitions {
            if seen.insert(competition.area_name.clone()) {
                nations.push(competition.area_name.clone());
            }
        }
        nations.sort();
        nations
    }

    fn leagues_for_selected_nation(&self) -> Vec<&CompetitionRef> {
        let selected_nation = self
            .config
            .selected_nation_name
            .as_deref()
            .or_else(|| self.competitions.first().map(|c| c.area_name.as_str()));

        let Some(nation) = selected_nation else {
            return Vec::new();
        };

        self.competitions
            .iter()
            .filter(|c| c.area_name == nation)
            .collect::<Vec<_>>()
    }

    fn first_competition_code_for_nation(&self, nation: &str) -> Option<String> {
        self.competitions
            .iter()
            .find(|c| c.area_name == nation)
            .map(|c| c.code.clone())
    }

    fn close_all_pickers(&mut self) {
        self.nation_picker_open = false;
        self.league_picker_open = false;
        self.favorite_team_picker_open = false;
    }

    fn clear_loaded_data(&mut self) {
        self.competitions.clear();
        self.teams.clear();
        self.standings.clear();
        self.fixtures.clear();
        self.results.clear();
        self.panel_fixtures.clear();
    }

    fn set_panel_status(&mut self, status: &str) {
        self.panel_primary_fixture_text = status.to_string();
        self.panel_marquee_source.clear();
        self.panel_marquee_index = 0;
    }
}

fn resolve_selection(
    competitions: &[CompetitionRef],
    selected_nation_name: Option<String>,
    selected_competition_code: String,
) -> (Option<String>, String) {
    if competitions.is_empty() {
        return (selected_nation_name, selected_competition_code);
    }

    let mut resolved_nation = selected_nation_name
        .filter(|nation| competitions.iter().any(|c| &c.area_name == nation))
        .or_else(|| {
            competitions
                .iter()
                .find(|c| c.code == selected_competition_code)
                .map(|c| c.area_name.clone())
        })
        .or_else(|| competitions.first().map(|c| c.area_name.clone()));

    if resolved_nation.is_none() {
        resolved_nation = Some("Other".to_string());
    }

    let nation = resolved_nation
        .clone()
        .unwrap_or_else(|| "Other".to_string());

    let resolved_code = if competitions
        .iter()
        .any(|c| c.code == selected_competition_code && c.area_name == nation)
    {
        selected_competition_code
    } else {
        competitions
            .iter()
            .find(|c| c.area_name == nation)
            .map(|c| c.code.clone())
            .or_else(|| competitions.first().map(|c| c.code.clone()))
            .unwrap_or_else(|| DEFAULT_COMPETITION_CODE.to_string())
    };

    (resolved_nation, resolved_code)
}

fn team_initials(name: &str) -> String {
    let mut parts = name
        .split_whitespace()
        .filter(|s| !s.is_empty())
        .take(2)
        .map(|part| part.chars().next().unwrap_or(' '));

    let first = parts.next().unwrap_or('?');
    let second = parts.next().unwrap_or(' ');

    format!(
        "{}{}",
        first.to_ascii_uppercase(),
        second.to_ascii_uppercase()
    )
    .trim()
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(code: &str, home: &str, away: &str, utc: &str) -> Fixture {
        Fixture {
            matchday: 30,
            utc_date: utc.to_string(),
            home_team_id: 1,
            home_short_name: home.to_string(),
            home_crest_url: None,
            away_team_id: 2,
            away_short_name: away.to_string(),
            away_crest_url: None,
            competition_code: Some(code.to_string()),
            competition_name: Some("Competition".to_string()),
        }
    }

    #[test]
    fn resolve_selection_keeps_valid_selected_competition() {
        let comps = vec![
            CompetitionRef {
                code: "PL".to_string(),
                name: "Premier League".to_string(),
                area_name: "England".to_string(),
                ..CompetitionRef::default()
            },
            CompetitionRef {
                code: "SA".to_string(),
                name: "Serie A".to_string(),
                area_name: "Italy".to_string(),
                ..CompetitionRef::default()
            },
        ];

        let (nation, code) =
            resolve_selection(&comps, Some("England".to_string()), "PL".to_string());
        assert_eq!(nation.as_deref(), Some("England"));
        assert_eq!(code, "PL");
    }

    #[test]
    fn panel_text_uses_first_fixture_as_primary() {
        let mut app = EplApplet::default();
        app.panel_fixtures = vec![
            fixture("PL", "A", "B", "2026-03-12T20:00:00Z"),
            fixture("PL", "C", "D", "2026-03-13T20:00:00Z"),
        ];
        app.rebuild_panel_texts();

        assert!(app.panel_primary_fixture_text.contains("A"));
        assert!(!app.panel_marquee_source.is_empty());
    }

    #[test]
    fn panel_marquee_window_text_is_not_empty_when_source_exists() {
        let mut app = EplApplet::default();
        app.panel_marquee_source =
            "PL Team A vs Team B • Tue, 12 Mar 19:00   •   PL Team C vs Team D • Wed, 13 Mar 19:00"
                .to_string();
        app.panel_marquee_index = 5;

        assert!(!app.panel_marquee_window_text().is_empty());
    }
}
