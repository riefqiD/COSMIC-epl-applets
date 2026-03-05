use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::LazyLock,
    time::{Duration, Instant},
};

use chrono::{DateTime, FixedOffset, Local, Utc};
use cosmic::{
    Element, Task, app,
    iced::{
        self, Alignment, Event, Length, Rectangle, Subscription, event, keyboard,
        platform_specific::shell::wayland::commands::popup::{destroy_popup, get_popup},
        widget::{column, row},
        window,
    },
    iced_core::text::Wrapping,
    task, theme,
    widget::{
        Column, Image, autosize, button, container, context_menu, divider,
        icon::{self},
        menu,
        rectangle_tracker::{RectangleTracker, RectangleUpdate, rectangle_tracker_subscription},
        scrollable, text, text_input,
    },
};

use crate::{
    api::{ApiError, ApiService},
    config::{EplConfig, Tab},
    logo::{LogoCache, LogoHandle, fetch_logo},
    model::{Competition, CompetitionRef, Fixture, LatestResult, StandingRow, Team},
};

const LOGO_CACHE_TTL: Duration = Duration::from_secs(60 * 60);
const MAX_CONCURRENT_LOGO_DOWNLOADS: usize = 4;
const MARQUEE_TICK: Duration = Duration::from_millis(220);
const PANEL_MARQUEE_DISPLAY_WIDTH_CHARS: usize = 64;
const PANEL_WIDTH: f32 = 840.0;
const PANEL_PRIMARY_WIDTH: f32 = 350.0;
const PANEL_PRIMARY_MAX_CHARS: usize = 72;
const POPUP_WIDTH: f32 = 820.0;
const POPUP_HEIGHT: f32 = 580.0;
const APPLET_ICON: &str = "com.qay.CosmicEplApplet-symbolic";
const API_KEY_INPUT_ID: &str = "api-key-input";
const APPLET_BUILD_VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"), "-u5");
static AUTOSIZE_MAIN_ID: LazyLock<iced::widget::Id> =
    LazyLock::new(|| iced::widget::Id::new("epl-autosize-main"));

#[derive(Debug, Clone)]
pub(crate) struct LoadedData {
    competitions: Vec<CompetitionRef>,
    selected_competition_code: String,
    selected_team_id: Option<u32>,
    competition: Competition,
    teams: Vec<Team>,
    standings: Vec<StandingRow>,
    fixtures: Vec<Fixture>,
    latest_results: Vec<LatestResult>,
}

#[derive(Debug, Clone)]
pub enum Message {
    TogglePopup,
    CloseRequested(window::Id),
    Rectangle(RectangleUpdate<u32>),
    Tick,
    MarqueeTick,
    SwitchTab(Tab),
    ToggleLeaguePicker,
    SelectLeague(String),
    ToggleTimezonePicker,
    SelectTimezone(Option<i16>),
    ToggleTeamPicker,
    SelectTeam(Option<u32>),
    ApiKeyChanged(String),
    ApiKeyFocused,
    ApiKeyUnfocused,
    ApiKeyContextPaste,
    ApiKeyShortcutPaste,
    ApiKeyPasted(Option<String>),
    ToggleApiKeyVisibility,
    RefreshNow,
    DataLoaded(Result<LoadedData, ApiError>),
    LogoLoaded(String, Result<LogoHandle, crate::logo::LogoError>),
    Surface(cosmic::surface::Action),
    ConfigChanged(EplConfig),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ApiKeyMenuAction {
    Paste,
}

impl menu::Action for ApiKeyMenuAction {
    type Message = Message;

    fn message(&self) -> Self::Message {
        match self {
            Self::Paste => Message::ApiKeyContextPaste,
        }
    }
}

pub struct EplApplet {
    core: cosmic::app::Core,
    popup: Option<window::Id>,
    rectangle_tracker: Option<RectangleTracker<u32>>,
    rectangle: Rectangle,

    config: EplConfig,
    current_tab: Tab,

    api: ApiService,
    competitions: Vec<CompetitionRef>,
    competition: Competition,
    teams: Vec<Team>,
    standings: Vec<StandingRow>,
    fixtures: Vec<Fixture>,
    latest_results: Vec<LatestResult>,

    loading: bool,
    error: Option<String>,
    last_refresh_instant: Option<Instant>,

    league_picker_open: bool,
    timezone_picker_open: bool,
    team_picker_open: bool,

    panel_primary_fixture_text: String,
    panel_marquee_source: String,
    panel_marquee_index: usize,
    panel_marquee_display_width_chars: usize,
    api_key_focused: bool,
    show_api_key: bool,

    logo_cache: LogoCache,
    inflight_logos: HashSet<String>,
    pending_logos: VecDeque<String>,
}

impl Default for EplApplet {
    fn default() -> Self {
        Self {
            core: cosmic::app::Core::default(),
            popup: None,
            rectangle_tracker: None,
            rectangle: Rectangle::default(),
            config: EplConfig::default(),
            current_tab: Tab::Fixtures,
            api: ApiService::new(),
            competitions: Vec::new(),
            competition: Competition {
                name: "Premier League".to_string(),
                emblem_url: None,
            },
            teams: Vec::new(),
            standings: Vec::new(),
            fixtures: Vec::new(),
            latest_results: Vec::new(),
            loading: false,
            error: None,
            last_refresh_instant: None,
            league_picker_open: false,
            timezone_picker_open: false,
            team_picker_open: false,
            panel_primary_fixture_text: String::new(),
            panel_marquee_source: String::new(),
            panel_marquee_index: 0,
            panel_marquee_display_width_chars: PANEL_MARQUEE_DISPLAY_WIDTH_CHARS,
            api_key_focused: false,
            show_api_key: false,
            logo_cache: LogoCache::new(LOGO_CACHE_TTL),
            inflight_logos: HashSet::new(),
            pending_logos: VecDeque::new(),
        }
    }
}

impl cosmic::Application for EplApplet {
    type Message = Message;
    type Executor = cosmic::SingleThreadExecutor;
    type Flags = ();
    const APP_ID: &'static str = "com.qay.CosmicEplApplet";

    fn init(core: app::Core, _flags: Self::Flags) -> (Self, app::Task<Self::Message>) {
        let mut core = core;
        let suggested = core.applet.suggested_size(true);
        if core.applet.is_horizontal() {
            core.applet.window_size(PANEL_WIDTH as u16, suggested.1);
        } else {
            core.applet.window_size(suggested.0, PANEL_WIDTH as u16);
        }

        let mut config = EplConfig::load(Self::APP_ID);
        let restored_team = config
            .selected_team_by_competition
            .get(&config.selected_competition_code)
            .copied();
        if config.selected_team_id.is_none() {
            config.selected_team_id = restored_team;
        }

        let mut app = Self {
            core,
            current_tab: config.default_tab,
            config,
            ..Default::default()
        };
        app.rebuild_panel_texts();

        let task = if app.config.api_key.trim().is_empty() {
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
            iced::time::every(Duration::from_secs(30)).map(|_| Message::Tick),
            iced::time::every(MARQUEE_TICK).map(|_| Message::MarqueeTick),
            event::listen_with(on_runtime_event),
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
                    self.team_picker_open = false;
                    self.league_picker_open = false;
                    self.timezone_picker_open = false;
                    self.api_key_focused = false;
                    self.show_api_key = false;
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

                let should_refresh = self.should_refresh_now();
                let popup_task = get_popup(popup_settings);
                if should_refresh {
                    return Task::batch([popup_task, self.load_data(false)]);
                }
                return popup_task;
            }
            Message::CloseRequested(id) => {
                if Some(id) == self.popup {
                    self.popup = None;
                    self.team_picker_open = false;
                    self.league_picker_open = false;
                    self.timezone_picker_open = false;
                    self.api_key_focused = false;
                    self.show_api_key = false;
                }
            }
            Message::Rectangle(update) => match update {
                RectangleUpdate::Init(tracker) => self.rectangle_tracker = Some(tracker),
                RectangleUpdate::Rectangle(rect) => self.rectangle = rect.1,
            },
            Message::Tick => {
                self.logo_cache.prune_expired();
                if self.popup.is_some() && !self.loading && self.should_refresh_now() {
                    return self.load_data(false);
                }
            }
            Message::MarqueeTick => {
                if self.panel_marquee_cycle_len() > 1 {
                    self.panel_marquee_index =
                        (self.panel_marquee_index + 1) % self.panel_marquee_cycle_len();
                }
            }
            Message::SwitchTab(tab) => {
                self.current_tab = tab;
                self.config.default_tab = tab;
                self.config.save(Self::APP_ID);
            }
            Message::ToggleLeaguePicker => {
                self.league_picker_open = !self.league_picker_open;
                if self.league_picker_open {
                    self.team_picker_open = false;
                    self.timezone_picker_open = false;
                }
            }
            Message::SelectLeague(code) => {
                let normalized = normalize_league_code(&code);
                if self.config.selected_competition_code != normalized {
                    self.config.selected_competition_code = normalized.clone();
                }
                self.config.selected_team_id = self
                    .config
                    .selected_team_by_competition
                    .get(&normalized)
                    .copied();

                self.team_picker_open = false;
                self.league_picker_open = false;
                self.config.save(Self::APP_ID);
                self.rebuild_panel_texts();

                return self.load_data(false);
            }
            Message::ToggleTimezonePicker => {
                self.timezone_picker_open = !self.timezone_picker_open;
                if self.timezone_picker_open {
                    self.team_picker_open = false;
                    self.league_picker_open = false;
                }
            }
            Message::SelectTimezone(offset_minutes) => {
                self.timezone_picker_open = false;
                self.config.timezone_offset_minutes = offset_minutes;
                self.config.save(Self::APP_ID);
                self.rebuild_panel_texts();
            }
            Message::ToggleTeamPicker => {
                self.team_picker_open = !self.team_picker_open;
                if self.team_picker_open {
                    self.league_picker_open = false;
                    self.timezone_picker_open = false;
                }
            }
            Message::SelectTeam(team_id) => {
                self.config.selected_team_id = team_id;

                let league = normalize_league_code(&self.config.selected_competition_code);
                match team_id {
                    Some(id) => {
                        self.config
                            .selected_team_by_competition
                            .insert(league.clone(), id);
                    }
                    None => {
                        self.config.selected_team_by_competition.remove(&league);
                    }
                }

                self.team_picker_open = false;
                self.config.save(Self::APP_ID);
                self.rebuild_panel_texts();
                return self.load_data(false);
            }
            Message::ApiKeyChanged(api_key) => {
                self.config.api_key = api_key;
                self.config.save(Self::APP_ID);
                self.error = None;
                self.rebuild_panel_texts();
            }
            Message::ApiKeyFocused => {
                self.api_key_focused = true;
            }
            Message::ApiKeyUnfocused => {
                self.api_key_focused = false;
            }
            Message::ApiKeyContextPaste => {
                if self.popup.is_none() {
                    return Task::none();
                }
                return iced::clipboard::read()
                    .map(|value| cosmic::Action::App(Message::ApiKeyPasted(value)));
            }
            Message::ApiKeyShortcutPaste => {
                if self.popup.is_none() || !self.api_key_focused {
                    return Task::none();
                }
                return iced::clipboard::read()
                    .map(|value| cosmic::Action::App(Message::ApiKeyPasted(value)));
            }
            Message::ApiKeyPasted(content) => {
                if let Some(content) = content {
                    let cleaned = content
                        .chars()
                        .filter(|c| !c.is_control())
                        .collect::<String>()
                        .trim()
                        .to_string();

                    if !cleaned.is_empty() {
                        self.config.api_key = cleaned;
                        self.config.save(Self::APP_ID);
                        self.error = None;
                        self.rebuild_panel_texts();
                    }
                }
            }
            Message::ToggleApiKeyVisibility => {
                self.show_api_key = !self.show_api_key;
            }
            Message::RefreshNow => {
                return self.load_data(true);
            }
            Message::DataLoaded(result) => match result {
                Ok(data) => {
                    self.loading = false;
                    self.error = None;

                    self.competitions = data.competitions;
                    self.competition = data.competition;
                    self.teams = data.teams;
                    self.standings = data.standings;
                    self.fixtures = data.fixtures;
                    self.latest_results = data.latest_results;

                    self.config.selected_competition_code = data.selected_competition_code.clone();
                    self.config.selected_team_id = data.selected_team_id;
                    match data.selected_team_id {
                        Some(team_id) => {
                            self.config
                                .selected_team_by_competition
                                .insert(data.selected_competition_code, team_id);
                        }
                        None => {
                            self.config
                                .selected_team_by_competition
                                .remove(&data.selected_competition_code);
                        }
                    }

                    self.last_refresh_instant = Some(Instant::now());
                    self.config.last_refresh_epoch = Utc::now().timestamp();
                    self.config.save(Self::APP_ID);

                    self.rebuild_panel_texts();
                    return self.queue_logo_downloads();
                }
                Err(err) => {
                    self.loading = false;
                    self.error = Some(err.user_message().to_string());
                    self.rebuild_panel_texts();
                }
            },
            Message::LogoLoaded(url, result) => {
                self.inflight_logos.remove(&url);
                if let Ok(handle) = result {
                    self.logo_cache.insert_logo(url, handle);
                }

                return self.start_logo_downloads();
            }
            Message::Surface(action) => {
                return task::message(cosmic::Action::Cosmic(cosmic::app::Action::Surface(action)));
            }
            Message::ConfigChanged(cfg) => {
                if self.config != cfg {
                    self.config = cfg;
                    self.current_tab = self.config.default_tab;
                    self.rebuild_panel_texts();
                }
            }
        }

        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let primary = container(
            text::caption(self.panel_primary_fixture_text.clone()).wrapping(Wrapping::None),
        )
        .width(Length::Fixed(PANEL_PRIMARY_WIDTH))
        .padding([2, 6]);

        let marquee =
            container(text::caption(self.panel_marquee_visible_text()).wrapping(Wrapping::None))
                .width(Length::Fill)
                .padding([2, 2]);

        let panel = row![primary, marquee].spacing(0).align_y(Alignment::Center);

        let button = button::custom(
            container(panel)
                .width(Length::Fixed(PANEL_WIDTH))
                .padding([2, 4]),
        )
        .on_press_down(Message::TogglePopup)
        .class(theme::Button::AppletIcon);

        autosize::autosize(
            if let Some(tracker) = self.rectangle_tracker.as_ref() {
                Element::from(tracker.container(0, button).ignore_bounds(true))
            } else {
                button.into()
            },
            AUTOSIZE_MAIN_ID.clone(),
        )
        .into()
    }

    fn view_window(&self, id: window::Id) -> Element<'_, Message> {
        let mut content = Column::new().spacing(10).padding([12, 10]);

        content = content.push(self.header_view());
        content = content.push(self.tab_buttons_view());
        content = content.push(divider::horizontal::default());

        if self.current_tab == Tab::Settings {
            content = content.push(self.settings_view(id));
        } else if self.loading {
            content = content.push(
                container(text::body("Loading data..."))
                    .padding(8)
                    .width(Length::Fill),
            );
        } else if let Some(error) = self.error.as_ref() {
            content = content.push(
                container(text::body(error.clone()))
                    .padding(8)
                    .width(Length::Fill),
            );
        } else {
            content = content.push(match self.current_tab {
                Tab::Standings => self.standings_view(),
                Tab::Fixtures => self.fixtures_view(),
                Tab::Results => self.results_view(),
                Tab::Settings => self.settings_view(id),
            });
        }

        let popup_body = scrollable(container(content).width(Length::Fixed(POPUP_WIDTH)))
            .width(Length::Fixed(POPUP_WIDTH))
            .height(Length::Fixed(POPUP_HEIGHT));

        self.core.applet.popup_container(popup_body).into()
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
            self.error = Some("API key is missing.".to_string());
            self.rebuild_panel_texts();
            return Task::none();
        }

        self.loading = true;
        self.error = None;
        self.rebuild_panel_texts();

        let api = self.api.clone();
        let api_key = self.config.api_key.clone();
        let selected_competition = normalize_league_code(&self.config.selected_competition_code);
        let selected_team = self.config.selected_team_id;

        Task::perform(
            async move {
                if force_refresh {
                    api.invalidate().await;
                }

                let competitions = api.fetch_competitions(&api_key).await?;
                if competitions.is_empty() {
                    return Err(ApiError::InvalidPayload(
                        "No league competitions available".to_string(),
                    ));
                }

                let selected_competition_code =
                    if competitions.iter().any(|c| c.code == selected_competition) {
                        selected_competition
                    } else if competitions.iter().any(|c| c.code == "PL") {
                        "PL".to_string()
                    } else {
                        competitions[0].code.clone()
                    };

                let teams = api
                    .fetch_teams(&api_key, &selected_competition_code)
                    .await?;
                let selected_team_id = selected_team.filter(|id| teams.iter().any(|t| t.id == *id));
                let (competition, mut standings) = api
                    .fetch_standings(&api_key, &selected_competition_code)
                    .await?;
                let mut fixtures = api
                    .fetch_fixtures(&api_key, &selected_competition_code, selected_team_id)
                    .await?;
                let mut latest_results = api
                    .fetch_latest_results(&api_key, &selected_competition_code, selected_team_id)
                    .await?;

                let team_map = teams
                    .iter()
                    .cloned()
                    .map(|t| (t.id, t))
                    .collect::<HashMap<_, _>>();

                for row in &mut standings {
                    if row.crest_url.is_none() {
                        row.crest_url =
                            team_map.get(&row.team_id).and_then(|t| t.crest_url.clone());
                    }
                    if row.team_tla.is_none() {
                        row.team_tla = team_map.get(&row.team_id).and_then(|t| t.tla.clone());
                    }
                }

                for fixture in &mut fixtures {
                    if fixture.home_crest_url.is_none() {
                        fixture.home_crest_url = team_map
                            .get(&fixture.home_team_id)
                            .and_then(|t| t.crest_url.clone());
                    }
                    if fixture.away_crest_url.is_none() {
                        fixture.away_crest_url = team_map
                            .get(&fixture.away_team_id)
                            .and_then(|t| t.crest_url.clone());
                    }
                }

                for result in &mut latest_results {
                    if result.home_crest_url.is_none() {
                        result.home_crest_url = team_map
                            .get(&result.home_team_id)
                            .and_then(|t| t.crest_url.clone());
                    }
                    if result.away_crest_url.is_none() {
                        result.away_crest_url = team_map
                            .get(&result.away_team_id)
                            .and_then(|t| t.crest_url.clone());
                    }
                }

                fixtures.sort_by(|a, b| a.utc_date.cmp(&b.utc_date));
                latest_results.sort_by(|a, b| b.utc_date.cmp(&a.utc_date));

                Ok::<LoadedData, ApiError>(LoadedData {
                    competitions,
                    selected_competition_code,
                    selected_team_id,
                    competition,
                    teams,
                    standings,
                    fixtures,
                    latest_results,
                })
            },
            |result| cosmic::Action::App(Message::DataLoaded(result)),
        )
    }

    fn queue_logo_downloads(&mut self) -> app::Task<Message> {
        let mut urls = HashSet::new();

        if let Some(url) = self.competition.emblem_url.clone() {
            urls.insert(url);
        }

        for comp in &self.competitions {
            if let Some(url) = comp.emblem_url.clone() {
                urls.insert(url);
            }
        }

        for team in &self.teams {
            if let Some(url) = team.crest_url.clone() {
                urls.insert(url);
            }
        }

        for row in &self.standings {
            if let Some(url) = row.crest_url.clone() {
                urls.insert(url);
            }
        }

        for fixture in &self.fixtures {
            if let Some(url) = fixture.home_crest_url.clone() {
                urls.insert(url);
            }
            if let Some(url) = fixture.away_crest_url.clone() {
                urls.insert(url);
            }
        }

        for result in &self.latest_results {
            if let Some(url) = result.home_crest_url.clone() {
                urls.insert(url);
            }
            if let Some(url) = result.away_crest_url.clone() {
                urls.insert(url);
            }
        }

        for url in urls {
            if self.logo_cache.get_logo_cached(&url).is_some() {
                continue;
            }
            if self.inflight_logos.contains(&url) || self.pending_logos.contains(&url) {
                continue;
            }
            self.pending_logos.push_back(url);
        }

        self.start_logo_downloads()
    }

    fn start_logo_downloads(&mut self) -> app::Task<Message> {
        let mut tasks = Vec::new();

        while self.inflight_logos.len() < MAX_CONCURRENT_LOGO_DOWNLOADS {
            let Some(url) = self.pending_logos.pop_front() else {
                break;
            };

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

    fn header_view(&self) -> Element<'_, Message> {
        let logo = self.competition_logo_view(20.0);
        let title = text::title3(if self.competition.name.is_empty() {
            "Competition"
        } else {
            &self.competition.name
        });
        let version = text::caption(APPLET_BUILD_VERSION);
        let refresh = button::icon(
            icon::from_name("view-refresh-symbolic")
                .size(16)
                .symbolic(true),
        )
        .on_press(Message::RefreshNow);

        row![
            logo,
            title,
            version,
            iced::widget::Space::new().width(Length::Fill),
            refresh
        ]
        .align_y(Alignment::Center)
        .spacing(8)
        .into()
    }

    fn league_picker_view(&self) -> Element<'_, Message> {
        let selected_name = self
            .competitions
            .iter()
            .find(|c| c.code == normalize_league_code(&self.config.selected_competition_code))
            .map(|c| c.name.clone())
            .unwrap_or_else(|| self.config.selected_competition_code.clone());

        let mut layout = Column::new().spacing(8).push(
            row![
                text::body(format!("League: {selected_name}")),
                iced::widget::Space::new().width(Length::Fill),
                button::standard(if self.league_picker_open {
                    "Hide Leagues"
                } else {
                    "Choose League"
                })
                .on_press(Message::ToggleLeaguePicker),
            ]
            .align_y(Alignment::Center),
        );

        if self.league_picker_open {
            let mut list = Column::new().spacing(4);
            for comp in &self.competitions {
                let logo = self.league_logo_view(comp.emblem_url.as_deref(), &comp.name, 16.0);
                let item = row![logo, text::body(format!("{} ({})", comp.name, comp.code))]
                    .spacing(6)
                    .align_y(Alignment::Center);
                list = list
                    .push(button::custom(item).on_press(Message::SelectLeague(comp.code.clone())));
            }
            layout = layout.push(scrollable(list).height(Length::Fixed(140.0)));
        }

        layout.into()
    }

    fn timezone_picker_view(&self) -> Element<'_, Message> {
        let selected = format_timezone_label(self.config.timezone_offset_minutes);
        let mut layout = Column::new().spacing(8).push(
            row![
                text::body(format!("Time Zone: {selected}")),
                iced::widget::Space::new().width(Length::Fill),
                button::standard(if self.timezone_picker_open {
                    "Hide Time Zones"
                } else {
                    "Choose Time Zone"
                })
                .on_press(Message::ToggleTimezonePicker),
            ]
            .align_y(Alignment::Center),
        );

        if self.timezone_picker_open {
            let mut list = Column::new().spacing(4);
            for option in timezone_options() {
                let label = format_timezone_label(option);
                let btn = if self.config.timezone_offset_minutes == option {
                    button::suggested(label)
                } else {
                    button::standard(label)
                }
                .on_press(Message::SelectTimezone(option));

                list = list.push(btn);
            }
            layout = layout.push(scrollable(list).height(Length::Fixed(180.0)));
        }

        layout.into()
    }

    fn settings_view(&self, window_id: window::Id) -> Element<'_, Message> {
        column![
            self.league_picker_view(),
            divider::horizontal::default(),
            self.timezone_picker_view(),
            divider::horizontal::default(),
            self.api_key_view(window_id),
        ]
        .spacing(10)
        .into()
    }

    fn api_key_view(&self, window_id: window::Id) -> Element<'_, Message> {
        let mut input = text_input::text_input("football-data.org API key", &self.config.api_key)
            .id(iced::widget::Id::new(API_KEY_INPUT_ID))
            .on_input(Message::ApiKeyChanged)
            .on_focus(Message::ApiKeyFocused)
            .on_unfocus(Message::ApiKeyUnfocused)
            .on_paste(|pasted| Message::ApiKeyPasted(Some(pasted)))
            .on_submit(|_| Message::RefreshNow)
            .padding(8);
        if !self.show_api_key {
            input = input.password();
        }

        let context_items = Some(menu::items(
            &HashMap::new(),
            vec![menu::Item::Button("Paste", None, ApiKeyMenuAction::Paste)],
        ));
        let input = context_menu(input, context_items)
            .window_id(window_id)
            .on_surface_action(Message::Surface);

        let visibility_button_label = if self.show_api_key {
            "Hide Key"
        } else {
            "Show Key"
        };

        let actions = row![
            button::standard(visibility_button_label).on_press(Message::ToggleApiKeyVisibility),
            button::suggested("Apply & Refresh").on_press(Message::RefreshNow),
        ]
        .spacing(8);

        column![
            text::caption("API Key"),
            input,
            actions,
            text::caption("Get API key: https://www.football-data.org/client/register"),
        ]
        .spacing(6)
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

    fn team_filter_view(&self) -> Element<'_, Message> {
        let selected_icon = self
            .config
            .selected_team_id
            .and_then(|id| self.teams.iter().find(|t| t.id == id))
            .map(|team| self.team_logo_view(team.crest_url.as_deref(), &team.short_name, 22.0))
            .unwrap_or_else(|| {
                self.league_logo_view(self.competition.emblem_url.as_deref(), "All Teams", 22.0)
            });

        let trigger = button::custom(
            container(selected_icon)
                .width(Length::Fixed(36.0))
                .height(Length::Fixed(36.0))
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .class(if self.team_picker_open {
            theme::Button::Suggested
        } else {
            theme::Button::Standard
        })
        .on_press(Message::ToggleTeamPicker);

        let mut top = Column::new().spacing(8).push(
            row![
                text::body("Team"),
                iced::widget::Space::new().width(Length::Fill),
                trigger,
            ]
            .align_y(Alignment::Center)
            .spacing(8),
        );

        if self.team_picker_open {
            let mut entries: Vec<Option<&Team>> = Vec::with_capacity(self.teams.len() + 1);
            entries.push(None);
            for team in &self.teams {
                entries.push(Some(team));
            }

            let mut grid = Column::new().spacing(6);
            for chunk in entries.chunks(8) {
                let mut grid_row = row![].spacing(6);
                for team in chunk {
                    grid_row = grid_row.push(self.team_filter_icon_button(*team));
                }
                grid = grid.push(grid_row);
            }

            top = top.push(scrollable(grid).height(Length::Fixed(180.0)));
        }

        top.into()
    }

    fn team_filter_icon_button(&self, team: Option<&Team>) -> Element<'_, Message> {
        let (selected, message, icon) = match team {
            Some(team) => (
                self.config.selected_team_id == Some(team.id),
                Message::SelectTeam(Some(team.id)),
                self.team_logo_view(team.crest_url.as_deref(), &team.short_name, 18.0),
            ),
            None => (
                self.config.selected_team_id.is_none(),
                Message::SelectTeam(None),
                self.league_logo_view(self.competition.emblem_url.as_deref(), "All Teams", 18.0),
            ),
        };

        button::custom(
            container(icon)
                .width(Length::Fixed(34.0))
                .height(Length::Fixed(34.0))
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .class(if selected {
            theme::Button::Suggested
        } else {
            theme::Button::Standard
        })
        .on_press(message)
        .into()
    }

    fn fixtures_view(&self) -> Element<'_, Message> {
        let mut content = Column::new().spacing(8);
        content = content.push(self.team_filter_view());

        if self.fixtures.is_empty() {
            return content
                .push(container(text::body("No upcoming fixtures found.")).padding(8))
                .into();
        }

        let mut fixtures_col = Column::new().spacing(8);

        let mut current_matchday = None;
        for fixture in &self.fixtures {
            if self.config.selected_team_id.is_none() && Some(fixture.matchday) != current_matchday
            {
                current_matchday = Some(fixture.matchday);
                fixtures_col = fixtures_col.push(
                    container(text::title4(format!("Matchday {}", fixture.matchday)))
                        .padding([8, 0]),
                );
            }

            fixtures_col = fixtures_col.push(self.fixture_card(fixture));
        }

        content
            .push(scrollable(fixtures_col).height(Length::Fill))
            .into()
    }

    fn results_view(&self) -> Element<'_, Message> {
        let mut content = Column::new().spacing(8);
        content = content.push(self.team_filter_view());

        if self.latest_results.is_empty() {
            return content
                .push(container(text::body("No latest results found.")).padding(8))
                .into();
        }

        let mut results_col = Column::new().spacing(8);

        let mut current_matchday = None;
        for result in &self.latest_results {
            if self.config.selected_team_id.is_none() && Some(result.matchday) != current_matchday {
                current_matchday = Some(result.matchday);
                results_col = results_col.push(
                    container(text::title4(format!("Matchday {}", result.matchday)))
                        .padding([8, 0]),
                );
            }

            results_col = results_col.push(self.result_card(result));
        }

        content
            .push(scrollable(results_col).height(Length::Fill))
            .into()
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

        let time_label = text::caption(self.format_match_time(&fixture.utc_date));

        container(column![time_label, teams].spacing(4))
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

        let score_label = match (result.home_score, result.away_score) {
            (Some(home), Some(away)) => format!("{home} - {away}"),
            _ => "-".to_string(),
        };

        let teams = row![
            home_logo,
            text::body(result.home_short_name.clone()),
            text::body(score_label),
            away_logo,
            text::body(result.away_short_name.clone())
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let time_text = if result.matchday > 0 {
            format!(
                "MD {} • {}",
                result.matchday,
                self.format_match_time(&result.utc_date)
            )
        } else {
            self.format_match_time(&result.utc_date)
        };
        let time_label = text::caption(time_text);

        container(column![time_label, teams].spacing(4))
            .padding(8)
            .class(theme::Container::List)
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

        icon::from_name(APPLET_ICON)
            .size(size as u16)
            .symbolic(true)
            .into()
    }

    fn league_logo_view(
        &self,
        emblem_url: Option<&str>,
        league_name: &str,
        size: f32,
    ) -> Element<'_, Message> {
        if let Some(url) = emblem_url
            && let Some(handle) = self.logo_cache.get_logo_cached(url)
        {
            return Image::new(handle)
                .width(Length::Fixed(size))
                .height(Length::Fixed(size))
                .into();
        }

        let initials = team_initials(league_name);
        container(text::caption(initials))
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .class(theme::Container::List)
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

    fn format_match_time(&self, utc: &str) -> String {
        format_match_time_with_timezone(
            utc,
            self.config.timezone_offset_minutes,
            TimeFormat::Weekday,
        )
    }

    fn competition_name_for_selected(&self) -> String {
        self.competitions
            .iter()
            .find(|c| c.code == normalize_league_code(&self.config.selected_competition_code))
            .map(|c| c.name.clone())
            .unwrap_or_else(|| self.config.selected_competition_code.clone())
    }

    fn rebuild_panel_texts(&mut self) {
        let (primary, marquee) = self.build_panel_texts();
        self.panel_primary_fixture_text = primary;

        if self.panel_marquee_source != marquee {
            self.panel_marquee_source = marquee;
            self.panel_marquee_index = 0;
        }
    }

    fn build_panel_texts(&self) -> (String, String) {
        if self.config.api_key.trim().is_empty() {
            return (
                "API key is not set".to_string(),
                "Open the popup and paste your football-data.org API key.".to_string(),
            );
        }

        if self.loading {
            return (
                "Loading fixtures...".to_string(),
                format!("Loading {}...", self.competition_name_for_selected()),
            );
        }

        if let Some(error) = self.error.as_ref() {
            return ("Data error".to_string(), format!("Error: {error}"));
        }

        let timezone_offset = self.config.timezone_offset_minutes;
        if let Some((primary, marquee)) =
            build_panel_fixture_texts(&self.fixtures, timezone_offset, PANEL_PRIMARY_MAX_CHARS)
        {
            return (primary, marquee);
        }

        build_no_fixture_panel_text(
            self.config.selected_team_id,
            &self.latest_results,
            timezone_offset,
        )
    }

    fn panel_marquee_visible_text(&self) -> String {
        if self.panel_marquee_source.trim().is_empty() {
            return " ".to_string();
        }

        let width = self.panel_marquee_display_width_chars.max(12);
        let cycle = self.panel_marquee_cycle_chars();
        let start = self.panel_marquee_index % cycle.len();
        (0..width)
            .map(|offset| cycle[(start + offset) % cycle.len()])
            .collect()
    }

    fn panel_marquee_cycle_chars(&self) -> Vec<char> {
        let source = self.panel_marquee_source.trim();
        if source.is_empty() {
            return vec![' '];
        }

        let mut cycle = source.chars().collect::<Vec<_>>();
        cycle.extend([' ', ' ', ' ', '|', ' ', ' ', ' ']);
        cycle.extend(source.chars());
        cycle
    }

    fn panel_marquee_cycle_len(&self) -> usize {
        self.panel_marquee_cycle_chars().len()
    }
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

fn normalize_league_code(input: &str) -> String {
    input.trim().to_ascii_uppercase()
}

fn derive_tla(team_short_name: &str) -> String {
    let compact = team_short_name
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .take(3)
        .collect::<String>()
        .to_ascii_uppercase();

    if compact.is_empty() {
        "---".to_string()
    } else {
        compact
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum TimeFormat {
    Weekday,
    DayMonthTime,
    NumericDayMonthTime,
}

impl TimeFormat {
    fn pattern(self) -> &'static str {
        match self {
            Self::Weekday => "%a, %d %b %H:%M",
            Self::DayMonthTime => "%d %b %H:%M",
            Self::NumericDayMonthTime => "%d/%m %H:%M",
        }
    }
}

fn format_match_time_with_timezone(
    utc: &str,
    timezone_offset_minutes: Option<i16>,
    format: TimeFormat,
) -> String {
    let Ok(parsed) = DateTime::parse_from_rfc3339(utc) else {
        return utc.to_string();
    };

    if let Some(offset_minutes) = timezone_offset_minutes
        && let Some(offset) = FixedOffset::east_opt(i32::from(offset_minutes) * 60)
    {
        return parsed
            .with_timezone(&offset)
            .format(format.pattern())
            .to_string();
    }

    parsed
        .with_timezone(&Local)
        .format(format.pattern())
        .to_string()
}

fn build_next_fixture_text_detail(
    fixture: &Fixture,
    timezone_offset_minutes: Option<i16>,
) -> String {
    let time = format_match_time_with_timezone(
        &fixture.utc_date,
        timezone_offset_minutes,
        TimeFormat::DayMonthTime,
    );

    if fixture.matchday > 0 {
        format!(
            "MD {} {} vs {} • {}",
            fixture.matchday, fixture.home_short_name, fixture.away_short_name, time
        )
    } else {
        format!(
            "{} vs {} • {}",
            fixture.home_short_name, fixture.away_short_name, time
        )
    }
}

fn build_panel_fixture_marquee_text(
    fixture: &Fixture,
    timezone_offset_minutes: Option<i16>,
) -> String {
    let detail = build_next_fixture_text_detail(fixture, timezone_offset_minutes);
    if detail.chars().count() <= 90 {
        return detail;
    }

    let time = format_match_time_with_timezone(
        &fixture.utc_date,
        timezone_offset_minutes,
        TimeFormat::NumericDayMonthTime,
    );
    let home = derive_tla(&fixture.home_short_name);
    let away = derive_tla(&fixture.away_short_name);
    if fixture.matchday > 0 {
        format!("MD {} {} vs {} • {}", fixture.matchday, home, away, time)
    } else {
        format!("{home} vs {away} • {time}")
    }
}

fn build_primary_fixture_text(
    fixture: &Fixture,
    timezone_offset_minutes: Option<i16>,
    max_chars: usize,
) -> String {
    let full = build_next_fixture_text_detail(fixture, timezone_offset_minutes);
    if full.chars().count() <= max_chars {
        return full;
    }

    let compact_time = format_match_time_with_timezone(
        &fixture.utc_date,
        timezone_offset_minutes,
        TimeFormat::NumericDayMonthTime,
    );
    let compact = if fixture.matchday > 0 {
        format!(
            "MD {} {} vs {} • {}",
            fixture.matchday, fixture.home_short_name, fixture.away_short_name, compact_time
        )
    } else {
        format!(
            "{} vs {} • {}",
            fixture.home_short_name, fixture.away_short_name, compact_time
        )
    };
    if compact.chars().count() <= max_chars {
        return compact;
    }

    let home = derive_tla(&fixture.home_short_name);
    let away = derive_tla(&fixture.away_short_name);
    let tla = if fixture.matchday > 0 {
        format!(
            "MD {} {} vs {} • {}",
            fixture.matchday, home, away, compact_time
        )
    } else {
        format!("{home} vs {away} • {compact_time}")
    };
    truncate_with_ellipsis(&tla, max_chars)
}

fn truncate_with_ellipsis(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_string();
    }
    if max_chars <= 3 {
        return ".".repeat(max_chars);
    }

    let keep = max_chars - 3;
    let mut shortened = value.chars().take(keep).collect::<String>();
    shortened.push_str("...");
    shortened
}

fn build_panel_fixture_texts(
    fixtures: &[Fixture],
    timezone_offset_minutes: Option<i16>,
    primary_max_chars: usize,
) -> Option<(String, String)> {
    let nearest_five = fixtures.iter().take(5).collect::<Vec<_>>();
    let nearest = nearest_five.first().copied()?;

    let primary = build_primary_fixture_text(nearest, timezone_offset_minutes, primary_max_chars);

    let mut marquee_items = nearest_five.iter().skip(1).copied().collect::<Vec<_>>();
    if marquee_items.is_empty() {
        marquee_items.push(nearest);
    } else {
        marquee_items.push(nearest);
    }

    let marquee = marquee_items
        .into_iter()
        .map(|fixture| build_panel_fixture_marquee_text(fixture, timezone_offset_minutes))
        .collect::<Vec<_>>()
        .join("   |   ");

    Some((primary, marquee))
}

fn build_no_fixture_panel_text(
    selected_team_id: Option<u32>,
    latest_results: &[LatestResult],
    timezone_offset_minutes: Option<i16>,
) -> (String, String) {
    if let Some(result) = latest_results.first() {
        return (
            "No upcoming fixture".to_string(),
            build_latest_result_fallback_text(result, timezone_offset_minutes),
        );
    }

    if selected_team_id.is_some() {
        return (
            "No upcoming fixture".to_string(),
            "No upcoming fixture for the selected team.".to_string(),
        );
    }

    (
        "No fixture data".to_string(),
        "No upcoming fixture or recent result available.".to_string(),
    )
}

fn build_latest_result_fallback_text(
    result: &LatestResult,
    timezone_offset_minutes: Option<i16>,
) -> String {
    let score = match (result.home_score, result.away_score) {
        (Some(home), Some(away)) => format!("{home}-{away}"),
        _ => "-".to_string(),
    };
    let time = format_match_time_with_timezone(
        &result.utc_date,
        timezone_offset_minutes,
        TimeFormat::DayMonthTime,
    );

    if result.matchday > 0 {
        format!(
            "Latest Result: MD {} • {} {} {} • {}",
            result.matchday, result.home_short_name, score, result.away_short_name, time
        )
    } else {
        format!(
            "Latest Result: {} {} {} • {}",
            result.home_short_name, score, result.away_short_name, time
        )
    }
}

fn timezone_options() -> Vec<Option<i16>> {
    let mut options = Vec::with_capacity(54);
    options.push(None);

    let mut offset = -720;
    while offset <= 840 {
        options.push(Some(offset));
        offset += 30;
    }

    options
}

fn format_timezone_label(offset_minutes: Option<i16>) -> String {
    match offset_minutes {
        None => "System (Local)".to_string(),
        Some(minutes) => format_utc_offset(minutes),
    }
}

fn format_utc_offset(offset_minutes: i16) -> String {
    let sign = if offset_minutes >= 0 { '+' } else { '-' };
    let total = offset_minutes.unsigned_abs();
    let hours = total / 60;
    let minutes = total % 60;
    format!("UTC{sign}{hours:02}:{minutes:02}")
}

fn on_runtime_event(event: Event, status: event::Status, _window: window::Id) -> Option<Message> {
    if status != event::Status::Ignored {
        return None;
    }

    match event {
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Character(character),
            modifiers,
            ..
        }) if modifiers.command() && character.as_str().eq_ignore_ascii_case("v") => {
            Some(Message::ApiKeyShortcutPaste)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_with_idx(idx: u32) -> Fixture {
        Fixture {
            matchday: 30 + idx,
            utc_date: format!("2026-03-{:02}T20:00:00Z", idx + 1),
            home_team_id: idx,
            home_short_name: format!("Home{idx}"),
            home_crest_url: None,
            away_team_id: idx + 100,
            away_short_name: format!("Away{idx}"),
            away_crest_url: None,
        }
    }

    #[test]
    fn panel_fixture_logic_cycles_next_up_to_five() {
        let fixtures = (1..=6).map(fixture_with_idx).collect::<Vec<_>>();

        let (primary, marquee) =
            build_panel_fixture_texts(&fixtures, Some(0), PANEL_PRIMARY_MAX_CHARS)
                .expect("fixtures should build panel texts");

        assert!(primary.contains("Home1"));
        assert!(primary.contains("Away1"));
        assert!(marquee.contains("Home2"));
        assert!(marquee.contains("Home5"));
        assert!(marquee.contains("Home1"));
        assert!(!marquee.contains("Home6"));
    }

    #[test]
    fn panel_fixture_logic_single_fixture_is_stable() {
        let fixtures = vec![fixture_with_idx(1)];
        let (primary, marquee) =
            build_panel_fixture_texts(&fixtures, Some(0), PANEL_PRIMARY_MAX_CHARS)
                .expect("single fixture should still build panel texts");

        assert!(!primary.is_empty());
        assert!(!marquee.is_empty());
        assert!(marquee.contains("Home1"));
    }

    #[test]
    fn panel_fallback_uses_latest_result_for_selected_team() {
        let result = LatestResult {
            matchday: 28,
            utc_date: "2026-03-01T16:30:00Z".to_string(),
            home_team_id: 57,
            home_short_name: "Arsenal".to_string(),
            home_crest_url: None,
            away_team_id: 65,
            away_short_name: "Man City".to_string(),
            away_crest_url: None,
            home_score: Some(2),
            away_score: Some(1),
        };

        let (primary, fallback) = build_no_fixture_panel_text(Some(57), &[result], Some(0));

        assert_eq!(primary, "No upcoming fixture");
        assert!(fallback.contains("Latest Result"));
        assert!(fallback.contains("2-1"));
    }

    #[test]
    fn timezone_formatter_uses_system_local_when_none() {
        let utc = "2026-03-05T12:00:00Z";
        let expected = DateTime::parse_from_rfc3339(utc)
            .expect("valid datetime")
            .with_timezone(&Local)
            .format("%a, %d %b %H:%M")
            .to_string();
        let got = format_match_time_with_timezone(utc, None, TimeFormat::Weekday);

        assert_eq!(got, expected);
    }

    #[test]
    fn timezone_formatter_with_fixed_offset_works() {
        let utc = "2026-03-05T12:00:00Z";
        let expected_plus8 = DateTime::parse_from_rfc3339(utc)
            .expect("valid datetime")
            .with_timezone(&FixedOffset::east_opt(8 * 3600).expect("valid offset"))
            .format("%a, %d %b %H:%M")
            .to_string();
        let got_plus8 = format_match_time_with_timezone(utc, Some(480), TimeFormat::Weekday);
        assert_eq!(got_plus8, expected_plus8);

        let expected_min12 = DateTime::parse_from_rfc3339(utc)
            .expect("valid datetime")
            .with_timezone(&FixedOffset::west_opt(12 * 3600).expect("valid offset"))
            .format("%a, %d %b %H:%M")
            .to_string();
        let got_min12 = format_match_time_with_timezone(utc, Some(-720), TimeFormat::Weekday);
        assert_eq!(got_min12, expected_min12);

        let expected_plus14 = DateTime::parse_from_rfc3339(utc)
            .expect("valid datetime")
            .with_timezone(&FixedOffset::east_opt(14 * 3600).expect("valid offset"))
            .format("%a, %d %b %H:%M")
            .to_string();
        let got_plus14 = format_match_time_with_timezone(utc, Some(840), TimeFormat::Weekday);
        assert_eq!(got_plus14, expected_plus14);
    }

    #[test]
    fn timezone_formatter_invalid_input_returns_raw() {
        let raw = "invalid-datetime";
        assert_eq!(
            format_match_time_with_timezone(raw, Some(480), TimeFormat::Weekday),
            raw
        );
    }

    #[test]
    fn timezone_options_cover_full_range_and_step() {
        let options = timezone_options();
        assert_eq!(options.first(), Some(&None));
        assert!(options.contains(&Some(-720)));
        assert!(options.contains(&Some(840)));

        let offsets = options
            .iter()
            .filter_map(|offset| *offset)
            .collect::<Vec<_>>();
        assert_eq!(offsets.len(), 53);
        assert_eq!(offsets[0], -720);
        assert_eq!(*offsets.last().expect("non-empty offsets"), 840);
        for pair in offsets.windows(2) {
            assert_eq!(pair[1] - pair[0], 30);
        }

        assert_eq!(format_timezone_label(None), "System (Local)");
        assert_eq!(format_timezone_label(Some(330)), "UTC+05:30");
        assert_eq!(format_timezone_label(Some(-240)), "UTC-04:00");
    }
}
