use crate::{
    engine::{BackupHistoryEntry, BackupInfo, BackupPlan, Engine, OperationEvent, OperationPhase},
    model::{
        Backend, Category, Hive, Operation, PlanRow, PlanStatus, RegistryValue, Risk, Snapshot,
        Tweak,
    },
    recommend::{self, RecommendationPlan},
    resident::{self, Preferences},
    system::{self, SystemInfo},
};
use anyhow::Result;
use crossterm::{
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
        KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    },
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::{CrosstermBackend, TestBackend},
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap},
    Frame, Terminal,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, IsTerminal},
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

mod backups;
mod hardware;
mod help;
mod operation;
mod owl;
mod recommended;
mod updates;
use hardware::HardwareView;
use operation::OperationView;

const OWL_FRAME_MS: u64 = 80;

const BACKGROUND: Color = Color::Rgb(16, 17, 16);
const FOREGROUND: Color = Color::Rgb(225, 222, 212);
const MUTED: Color = Color::Rgb(137, 141, 135);
const ACCENT: Color = Color::Rgb(209, 169, 88);
const EDGE: Color = Color::Rgb(61, 64, 58);
const SUCCESS: Color = Color::Rgb(147, 188, 155);
const WARNING: Color = Color::Rgb(224, 106, 106);
const PRESETS: [(&str, &[&str]); 3] = [
    (
        "Gaming basics",
        &["game-mode-auto", "game-mode-allow", "gpu-transparency"],
    ),
    (
        "Quiet desktop",
        &[
            "dark-apps",
            "dark-system",
            "taskbar-animations",
            "window-animations",
            "menu-delay",
            "file-extensions",
        ],
    ),
    (
        "Privacy basics",
        &[
            "advertising-id",
            "start-suggestions",
            "silent-apps",
            "windows-tips",
            "search-highlights",
        ],
    ),
];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Home,
    Browse,
    Review,
    Info,
    Tools,
    Help,
    Message,
    Restore,
    Settings,
    FpsConsent,
    ConfirmAdvanced,
    Backups,
    ConfirmBackup,
    Setups,
    Details,
    HardwareDetails,
    Recommended,
    Updates,
    WhatsNew,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    Go(Page),
    Category(usize),
    Tweak(usize),
    Tool(usize),
    OpenTool,
    ReviewRow(usize),
    Preset(usize),
    Search,
    Review,
    Apply,
    ConfirmAdvanced,
    Restore,
    AutomaticFps,
    Autostart,
    Background,
    EditGame,
    AddGame,
    EnableFps,
    RefreshHardware,
    Quit,
    SaveBackup,
    OpenBackup,
    RestoreBackup,
    Details,
    ClearSelection,
    ViewSelected,
    ToggleTweak,
    BackToTweaks,
    HardwareCard(usize),
    OpenHardware,
    HelpTopic(usize),
    HelpTopics,
    HelpArticle,
    ScrollArticle(bool),
    Stay,
    ConfirmExit,
    CloseOperation,
    Recommendation(usize),
    CheckUpdate,
    ShowUpdate,
    UpdateLater,
    InstallUpdate,
    BackupEntry(usize),
    RefreshBackups,
    ReviewHistory,
    CloseNews,
}

#[derive(Debug)]
enum SettingAction {
    Read,
    AutomaticFps(bool),
    Autostart(bool),
    Background(bool),
    AddGame(String),
}

#[derive(Debug)]
enum Action {
    None,
    Quit,
    Review,
    Apply(bool),
    Restore,
    OpenTool(usize),
    Settings(SettingAction),
    RefreshHardware,
    SaveBackup,
    OpenBackup,
    RestoreBackup,
    CheckUpdate,
    StageUpdate,
    ListBackups,
    ReviewHistory(PathBuf),
}

pub struct App {
    ascii: bool,
    catalog: Vec<Tweak>,
    hardware: HardwareView,
    category: usize,
    cursor: usize,
    selected: BTreeSet<&'static str>,
    selected_only: bool,
    detail_id: Option<&'static str>,
    page: Page,
    plan: Vec<PlanRow>,
    values: BTreeMap<&'static str, PlanRow>,
    message: String,
    hint: String,
    tool: usize,
    scroll: u16,
    query: String,
    searching: bool,
    tick: u64,
    demo: bool,
    admin: bool,
    preferences: Preferences,
    preferences_ready: bool,
    settings_busy: bool,
    settings_status: String,
    settings_notice: String,
    game: String,
    editing_game: bool,
    hits: Vec<(Rect, Control)>,
    scanning: bool,
    backup_review: bool,
    backup_summary: String,
    operation_busy: bool,
    operation: Option<OperationView>,
    status_error: bool,
    operation_failed: bool,
    exit_prompt: bool,
    exit_selected: bool,
    help_topic: usize,
    recommendations: RecommendationPlan,
    recommendations_seeded: bool,
    detail_origin: Page,
    backup_history: Vec<BackupHistoryEntry>,
    backup_history_notice: String,
    update_release: Option<crate::update::Release>,
    update_notice: String,
    update_checking: bool,
    update_installing: bool,
    update_offer: bool,
    update_pending_offer: bool,
    update_selected: bool,
    update_scroll: u16,
    news_offer: bool,
}

impl App {
    pub fn new(catalog: Vec<Tweak>, info: SystemInfo, demo: bool, admin: bool) -> Self {
        let recommendations = recommend::build(&info, &catalog, admin);
        let mut preferences = Preferences::default();
        if demo {
            preferences.background = false;
        }
        Self {
            ascii: false,
            catalog,
            hardware: HardwareView::new(info),
            category: 0,
            cursor: 0,
            selected: BTreeSet::new(),
            selected_only: false,
            detail_id: None,
            page: Page::Home,
            plan: Vec::new(),
            values: BTreeMap::new(),
            message: String::new(),
            hint: String::new(),
            tool: 0,
            scroll: 0,
            query: String::new(),
            searching: false,
            tick: 0,
            demo,
            admin,
            preferences,
            preferences_ready: false,
            settings_busy: false,
            settings_status: if demo {
                "Demo: persistent preferences and capture status are not read.".into()
            } else {
                "Reading preferences...".into()
            },
            settings_notice: String::new(),
            game: String::new(),
            editing_game: false,
            hits: Vec::new(),
            scanning: false,
            backup_review: false,
            backup_summary: String::new(),
            operation_busy: false,
            operation: None,
            status_error: false,
            operation_failed: false,
            exit_prompt: false,
            exit_selected: false,
            help_topic: 0,
            recommendations,
            recommendations_seeded: false,
            detail_origin: Page::Browse,
            backup_history: Vec::new(),
            backup_history_notice: "Open Backups to load saved history.".into(),
            update_release: None,
            update_notice: if demo {
                "Demo: update checks and downloads are disabled."
            } else {
                "Checking official GitHub releases..."
            }
            .into(),
            update_checking: false,
            update_installing: false,
            update_offer: false,
            update_pending_offer: false,
            update_selected: false,
            update_scroll: 0,
            news_offer: false,
        }
    }

    fn visible(&self) -> Vec<&Tweak> {
        let query = self.query.to_lowercase();
        self.catalog
            .iter()
            .filter(|item| {
                if self.selected_only && !self.selected.contains(item.id) {
                    return false;
                }
                if query.is_empty() {
                    return self.selected_only || item.category == Category::ALL[self.category];
                }
                format!(
                    "{} {} {} {} {} {}",
                    item.id,
                    item.name,
                    item.category.label(),
                    item.description,
                    item.caution,
                    target(&item.operation)
                )
                .to_lowercase()
                .contains(&query)
            })
            .collect()
    }

    fn select(&mut self, id: &'static str) {
        let Some(tweak) = self.catalog.iter().find(|tweak| tweak.id == id) else {
            return;
        };
        self.selected.retain(|selected| {
            !self.catalog.iter().any(|other| {
                other.id == *selected && conflicting(&tweak.operation, &other.operation)
            })
        });
        self.selected.insert(id);
    }

    fn focused_tweak(&self) -> Option<&Tweak> {
        if self.page == Page::Recommended {
            if self.scanning {
                return None;
            }
            return self
                .recommendations
                .items
                .get(self.cursor)
                .and_then(|item| self.catalog.iter().find(|tweak| tweak.id == item.id));
        }
        if self.page == Page::Details {
            if let Some(id) = self.detail_id {
                return self.catalog.iter().find(|tweak| tweak.id == id);
            }
        }
        self.visible().get(self.cursor).copied()
    }

    fn toggle(&mut self) {
        if let Some(id) = self.focused_tweak().map(|tweak| tweak.id) {
            if !self.selected.remove(id) {
                self.select(id);
            }
            let count = if self.page == Page::Recommended {
                self.recommendations.items.len()
            } else {
                self.visible().len()
            };
            self.cursor = self.cursor.min(count.saturating_sub(1));
        }
    }

    fn preset(&mut self, index: usize) {
        let (name, ids) = PRESETS[index];
        self.selected.clear();
        self.selected_only = false;
        for id in ids {
            if let Some(id) = self
                .catalog
                .iter()
                .find(|tweak| tweak.id == *id && tweak.risk == Risk::Normal)
                .map(|tweak| tweak.id)
            {
                self.select(id);
            }
        }
        self.hint = format!("{name}: selected for review. Nothing applied.");
    }

    fn show(&mut self, page: Page) {
        self.page = page;
        self.cursor = 0;
        self.scroll = 0;
        self.searching = false;
        self.editing_game = false;
    }

    fn notify(&mut self, message: impl Into<String>) {
        self.message = message.into();
        self.show(Page::Message);
    }

    fn effect(&mut self, action: Action) -> Action {
        if self.operation_busy || self.update_installing {
            self.hint = "An operation is running. Please wait for the result.".into();
            Action::None
        } else if self.demo {
            self.hint = "Demo: tools, changes and preferences are disabled.".into();
            self.settings_notice = self.hint.clone();
            Action::None
        } else {
            action
        }
    }

    fn setting(&mut self, action: SettingAction) -> Action {
        if self.settings_busy {
            self.settings_notice =
                "An operation is running. You can still scroll or leave this page.".into();
            Action::None
        } else if !self.preferences_ready && !matches!(action, SettingAction::Read) && !self.demo {
            self.settings_notice = "Preferences are unavailable. Reopen FPS to retry.".into();
            Action::None
        } else {
            self.effect(Action::Settings(action))
        }
    }

    fn move_cursor(&mut self, down: bool) {
        let length = match self.page {
            Page::Browse => self.visible().len(),
            Page::Review => self.plan.len(),
            Page::Recommended => self.recommendations.items.len(),
            Page::Tools => system::GUIDES.len(),
            Page::Backups => self.backup_history.len(),
            _ => {
                self.scroll = if down {
                    self.scroll.saturating_add(1)
                } else {
                    self.scroll.saturating_sub(1)
                };
                return;
            }
        };
        if self.page == Page::Tools {
            self.tool = if down {
                (self.tool + 1).min(length.saturating_sub(1))
            } else {
                self.tool.saturating_sub(1)
            };
        } else {
            self.cursor = if down {
                (self.cursor + 1).min(length.saturating_sub(1))
            } else {
                self.cursor.saturating_sub(1)
            };
        }
        self.scroll = 0;
    }

    fn key(&mut self, key: KeyEvent) -> Action {
        if key.kind == KeyEventKind::Release {
            return Action::None;
        }
        if let Some(action) = self.modal_key(key) {
            return action;
        }
        if let Some(action) = self.update_key(key) {
            return action;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('q' | 'Q' | 'c' | 'C'))
        {
            return self.request_exit();
        }
        if let Some(action) = self.help_key(key.code) {
            return action;
        }
        if let Some(action) = self.hardware_key(key.code) {
            return action;
        }
        if self.page == Page::Browse && self.searching {
            match key.code {
                KeyCode::Esc => {
                    self.query.clear();
                    self.searching = false;
                    self.cursor = 0;
                    self.scroll = 0;
                }
                KeyCode::Enter => self.searching = false,
                KeyCode::Backspace => {
                    self.query.pop();
                    self.cursor = 0;
                    self.scroll = 0;
                }
                KeyCode::Down => self.move_cursor(true),
                KeyCode::Up => self.move_cursor(false),
                KeyCode::Char(c)
                    if !c.is_control()
                        && self.query.len() < 200
                        && !key
                            .modifiers
                            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    self.query.push(c);
                    self.cursor = 0;
                    self.scroll = 0;
                }
                _ => {}
            }
            return Action::None;
        }
        if self.page == Page::Settings {
            match key.code {
                KeyCode::Esc if self.editing_game => self.editing_game = false,
                KeyCode::Esc => self.show(Page::Home),
                KeyCode::F(3) => {
                    if self.demo {
                        return self.effect(Action::None);
                    }
                    if self.preferences.automatic_fps {
                        return self.setting(SettingAction::AutomaticFps(false));
                    }
                    if self.preferences_ready && !self.settings_busy {
                        self.show(Page::FpsConsent);
                    }
                }
                KeyCode::F(4) => {
                    return self.setting(SettingAction::Autostart(!self.preferences.autostart))
                }
                KeyCode::F(5) => {
                    return self.setting(SettingAction::Background(!self.preferences.background))
                }
                KeyCode::Enter if self.editing_game => {
                    if resident::valid_game(&self.game) {
                        return self.setting(SettingAction::AddGame(self.game.clone()));
                    }
                    self.settings_notice = "Enter an exact executable name, e.g. game.exe, without a path or arguments.".into();
                }
                KeyCode::Backspace if self.editing_game => {
                    self.game.pop();
                }
                KeyCode::Char(c)
                    if self.editing_game
                        && !c.is_control()
                        && !key
                            .modifiers
                            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    if self.game.encode_utf16().count() + c.len_utf16() <= 200 {
                        self.game.push(c);
                    }
                }
                KeyCode::PageDown => self.scroll = self.scroll.saturating_add(5),
                KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(5),
                KeyCode::Home => self.scroll = 0,
                KeyCode::End => self.scroll = u16::MAX,
                KeyCode::Down => self.move_cursor(true),
                KeyCode::Up => self.move_cursor(false),
                KeyCode::Char('q' | 'Q') => return self.request_exit(),
                KeyCode::Char('g' | 'G') => self.editing_game = true,
                _ => {}
            }
            return Action::None;
        }
        match key.code {
            KeyCode::Char('q' | 'Q') => return self.request_exit(),
            KeyCode::Esc => {
                if self.page == Page::FpsConsent {
                    self.show(Page::Settings);
                } else if self.page == Page::HardwareDetails {
                    self.show(Page::Info);
                } else if self.page == Page::Details {
                    return self.activate(Control::BackToTweaks);
                } else if self.page == Page::Browse && !self.query.is_empty() {
                    self.query.clear();
                    self.cursor = 0;
                    self.scroll = 0;
                } else if self.page == Page::Browse && self.selected_only {
                    return self.activate(Control::ViewSelected);
                } else {
                    self.show(Page::Home);
                }
            }
            KeyCode::Char('?') => self.show(Page::Help),
            KeyCode::Char('h' | 'H') => self.show(Page::Home),
            KeyCode::Char('b' | 'B') => self.show(Page::Browse),
            KeyCode::Char('n' | 'N') => return self.activate(Control::Go(Page::Recommended)),
            KeyCode::Char('i' | 'I') => self.show(Page::Info),
            KeyCode::Char('t' | 'T') => self.show(Page::Tools),
            KeyCode::Char('u' | 'U') if matches!(self.page, Page::Info | Page::HardwareDetails) => {
                return self.activate(Control::RefreshHardware)
            }
            KeyCode::Char('r' | 'R') => self.show(Page::Restore),
            KeyCode::Char('K') => return self.activate(Control::Go(Page::Backups)),
            KeyCode::Char('u' | 'U') => self.show(Page::Updates),
            KeyCode::Char('c' | 'C') if self.page == Page::Updates => {
                return self.activate(Control::CheckUpdate)
            }
            KeyCode::Enter if self.page == Page::Updates => {
                return self.activate(Control::ShowUpdate)
            }
            KeyCode::Enter if self.page == Page::Backups => {
                return self.activate(Control::ReviewHistory)
            }
            KeyCode::Char('v' | 'V') if self.page == Page::Browse => {
                return self.activate(Control::ViewSelected)
            }
            KeyCode::Char('d' | 'D') if matches!(self.page, Page::Browse | Page::Recommended) => {
                return self.activate(Control::Details)
            }
            KeyCode::Char('c') if matches!(self.page, Page::Browse | Page::Setups) => {
                return self.activate(Control::ClearSelection)
            }
            KeyCode::Char('f' | 'F') => {
                self.show(Page::Settings);
                return self.setting(SettingAction::Read);
            }
            KeyCode::Char('/') if self.page == Page::Browse => {
                self.searching = true;
                self.scroll = 0;
            }
            KeyCode::Char('1'..='3') if matches!(self.page, Page::Browse | Page::Setups) => {
                if let KeyCode::Char(c) = key.code {
                    return self.activate(Control::Preset(c as usize - '1' as usize));
                }
            }
            KeyCode::Char('s' | 'S') if self.page == Page::Browse => {
                if let Some(tweak) = self.visible().get(self.cursor) {
                    self.notify(format!(
                        "{}\n\n{}\n\n{}",
                        tweak.name, tweak.source, tweak.caution
                    ));
                }
            }
            KeyCode::Right | KeyCode::Tab if self.page == Page::Browse => {
                self.change_category(true)
            }
            KeyCode::Left | KeyCode::BackTab if self.page == Page::Browse => {
                self.change_category(false)
            }
            KeyCode::Down | KeyCode::Char('j') => self.move_cursor(true),
            KeyCode::Up | KeyCode::Char('k') => self.move_cursor(false),
            KeyCode::PageDown => self.scroll = self.scroll.saturating_add(5),
            KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(5),
            KeyCode::Home => self.scroll = 0,
            KeyCode::End => self.scroll = u16::MAX,
            KeyCode::Char(' ')
                if matches!(self.page, Page::Browse | Page::Details | Page::Recommended) =>
            {
                self.toggle()
            }
            KeyCode::Enter if self.page == Page::Tools => {
                return self.effect(Action::OpenTool(self.tool))
            }
            KeyCode::Enter if matches!(self.page, Page::Browse | Page::Recommended) => {
                if self.selected.is_empty() {
                    self.hint = "Select a setting or choose a starter setup first.".into();
                } else {
                    return Action::Review;
                }
            }
            KeyCode::Enter if self.page == Page::FpsConsent => {
                return self.setting(SettingAction::AutomaticFps(true))
            }
            KeyCode::Enter if self.page == Page::Home => {
                self.seed_recommendations();
                self.show(Page::Recommended);
            }
            KeyCode::Enter if self.page == Page::ConfirmAdvanced => {
                return self.effect(Action::Apply(true))
            }
            KeyCode::Char('a' | 'A') if self.page == Page::Review => {
                if self.backup_review {
                    return self.activate(Control::Apply);
                }
                return self.effect(Action::Apply(key.modifiers.contains(KeyModifiers::SHIFT)));
            }
            KeyCode::Enter if self.page == Page::ConfirmBackup => {
                return self.effect(Action::RestoreBackup)
            }
            KeyCode::Char('s' | 'S') if self.page == Page::Backups => {
                return self.effect(Action::SaveBackup)
            }
            KeyCode::Char('o' | 'O') if self.page == Page::Backups => {
                return self.effect(Action::OpenBackup)
            }
            KeyCode::Char('y' | 'Y') if self.page == Page::Restore => {
                return self.effect(Action::Restore)
            }
            _ => {}
        }
        Action::None
    }

    fn change_category(&mut self, next: bool) {
        self.category =
            (self.category + if next { 1 } else { Category::ALL.len() - 1 }) % Category::ALL.len();
        self.query.clear();
        self.selected_only = false;
        self.cursor = 0;
        self.scroll = 0;
    }

    fn activate(&mut self, control: Control) -> Action {
        if self.exit_prompt {
            match control {
                Control::Stay => self.exit_prompt = false,
                Control::ConfirmExit => return Action::Quit,
                _ => {}
            }
            return Action::None;
        }
        if self.update_offer || self.update_installing || self.news_offer {
            return self.update_control(control);
        }
        if self.operation.is_some() {
            if !self.operation_busy {
                if control == Control::Go(Page::Restore) && self.operation_failed {
                    self.operation = None;
                    self.show(Page::Restore);
                } else if control == Control::CloseOperation {
                    self.operation = None;
                }
            }
            return Action::None;
        }
        match control {
            Control::Go(page) => {
                if page == Page::Recommended {
                    self.seed_recommendations();
                }
                self.show(page);
                if page == Page::Settings {
                    return self.setting(SettingAction::Read);
                }
                if page == Page::Backups {
                    return self.effect(Action::ListBackups);
                }
            }
            Control::Category(index) => {
                self.category = index;
                self.selected_only = false;
                self.query.clear();
                self.cursor = 0;
                self.scroll = 0;
            }
            Control::Tweak(index) => {
                self.cursor = index;
                self.scroll = 0;
                self.toggle();
            }
            Control::Recommendation(index) => {
                self.cursor = index.min(self.recommendations.items.len().saturating_sub(1));
                self.scroll = 0;
                self.toggle();
            }
            Control::BackupEntry(index) => {
                self.cursor = index;
                self.scroll = 0;
            }
            Control::RefreshBackups => return self.effect(Action::ListBackups),
            Control::ReviewHistory => {
                if let Some(entry) = self.backup_history.get(self.cursor) {
                    if entry.info.is_ok() {
                        return self.effect(Action::ReviewHistory(entry.path.clone()));
                    }
                }
                self.hint = "Select a valid saved backup to review.".into();
            }
            Control::CheckUpdate | Control::ShowUpdate => return self.update_control(control),
            Control::ReviewRow(index) => {
                self.cursor = index;
                self.scroll = 0;
            }
            Control::Tool(index) => self.tool = index,
            Control::OpenTool => return self.effect(Action::OpenTool(self.tool)),
            Control::Preset(index) => {
                self.preset(index);
                self.show(Page::Browse);
            }
            Control::Search => self.searching = true,
            Control::Review => {
                if self.selected.is_empty() {
                    self.hint = "Choose a setting first. Nothing has been changed.".into();
                } else {
                    return Action::Review;
                }
            }
            Control::Apply => {
                if self.demo {
                    return self.effect(Action::None);
                }
                if self.backup_review {
                    self.show(Page::ConfirmBackup);
                    return Action::None;
                }
                if self
                    .plan
                    .iter()
                    .any(|row| row.status == PlanStatus::Change && row.tweak.risk == Risk::Advanced)
                {
                    self.show(Page::ConfirmAdvanced);
                } else {
                    return self.effect(Action::Apply(false));
                }
            }
            Control::ConfirmAdvanced if self.page == Page::ConfirmAdvanced => {
                return self.effect(Action::Apply(true))
            }
            Control::Restore => return self.effect(Action::Restore),
            Control::AutomaticFps => {
                return self.key(KeyEvent::new(KeyCode::F(3), KeyModifiers::NONE))
            }
            Control::Autostart => {
                return self.key(KeyEvent::new(KeyCode::F(4), KeyModifiers::NONE))
            }
            Control::Background => {
                return self.key(KeyEvent::new(KeyCode::F(5), KeyModifiers::NONE))
            }
            Control::EditGame => self.editing_game = true,
            Control::AddGame => {
                self.editing_game = true;
                return self.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
            }
            Control::EnableFps => return self.setting(SettingAction::AutomaticFps(true)),
            Control::RefreshHardware => {
                if !self.scanning {
                    return Action::RefreshHardware;
                }
            }
            Control::Quit => return self.request_exit(),
            Control::SaveBackup => return self.effect(Action::SaveBackup),
            Control::OpenBackup => return self.effect(Action::OpenBackup),
            Control::RestoreBackup if self.page == Page::ConfirmBackup => {
                return self.effect(Action::RestoreBackup)
            }
            Control::Details if self.focused_tweak().is_some() => {
                let cursor = self.cursor;
                self.detail_id = self.focused_tweak().map(|tweak| tweak.id);
                self.detail_origin = self.page;
                self.show(Page::Details);
                self.cursor = cursor;
            }
            Control::BackToTweaks => {
                if self.detail_origin == Page::Recommended {
                    let cursor = self
                        .recommendations
                        .items
                        .iter()
                        .position(|item| Some(item.id) == self.detail_id)
                        .unwrap_or(0);
                    self.show(Page::Recommended);
                    self.cursor = cursor;
                    return Action::None;
                }
                let cursor = self
                    .visible()
                    .iter()
                    .position(|tweak| Some(tweak.id) == self.detail_id)
                    .unwrap_or(self.cursor);
                self.show(Page::Browse);
                self.cursor = cursor;
            }
            Control::ToggleTweak => self.toggle(),
            Control::ViewSelected => {
                self.selected_only = !self.selected_only;
                self.query.clear();
                self.cursor = 0;
                self.scroll = 0;
            }
            Control::HardwareCard(_) | Control::OpenHardware => self.hardware_control(control),
            Control::ClearSelection => {
                self.selected.clear();
                if self.page == Page::Recommended {
                    self.recommendations_seeded = true;
                }
                self.cursor = self.cursor.min(self.visible().len().saturating_sub(1));
                self.hint = "Selection cleared. Windows settings were not changed.".into();
            }
            Control::HelpTopic(index) => {
                self.help_topic = index;
                self.scroll = 0;
            }
            Control::ScrollArticle(down) => {
                self.scroll = if down {
                    self.scroll.saturating_add(5)
                } else {
                    self.scroll.saturating_sub(5)
                };
            }
            _ => {}
        }
        Action::None
    }

    fn mouse(&mut self, event: MouseEvent) -> Action {
        if (self.update_offer || self.update_installing || self.news_offer)
            && matches!(
                event.kind,
                MouseEventKind::ScrollDown | MouseEventKind::ScrollUp
            )
        {
            self.update_scroll = if event.kind == MouseEventKind::ScrollDown {
                self.update_scroll.saturating_add(3)
            } else {
                self.update_scroll.saturating_sub(3)
            };
            return Action::None;
        }
        if self.exit_prompt && !matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
            return Action::None;
        }
        if let Some(view) = self.operation.as_mut().filter(|_| {
            matches!(
                event.kind,
                MouseEventKind::ScrollDown | MouseEventKind::ScrollUp
            )
        }) {
            view.scroll = if event.kind == MouseEventKind::ScrollDown {
                view.scroll.saturating_add(3)
            } else {
                view.scroll.saturating_sub(3)
            };
            return Action::None;
        }
        let target = self
            .hits
            .iter()
            .find(|(rect, _)| {
                event.column >= rect.x
                    && event.column < rect.right()
                    && event.row >= rect.y
                    && event.row < rect.bottom()
            })
            .map(|(_, control)| *control);
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if let Some(control) = target {
                    return self.activate(control);
                }
            }
            MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                let down = event.kind == MouseEventKind::ScrollDown;
                if self.page == Page::Help {
                    match target {
                        Some(Control::HelpTopic(_) | Control::HelpTopics) => {
                            let topic = if down {
                                (self.help_topic + 1).min(7)
                            } else {
                                self.help_topic.saturating_sub(1)
                            };
                            return self.activate(Control::HelpTopic(topic));
                        }
                        Some(Control::HelpArticle | Control::ScrollArticle(_)) => {
                            return self.activate(Control::ScrollArticle(down));
                        }
                        _ => {}
                    }
                } else if self.page == Page::Info {
                    self.hardware_wheel(down);
                } else if matches!(target, Some(Control::Category(_))) {
                    self.change_category(down);
                } else if matches!(
                    target,
                    Some(
                        Control::Tweak(_)
                            | Control::Recommendation(_)
                            | Control::ReviewRow(_)
                            | Control::Tool(_)
                            | Control::BackupEntry(_)
                    )
                ) {
                    self.move_cursor(down);
                } else {
                    self.scroll = if down {
                        self.scroll.saturating_add(3)
                    } else {
                        self.scroll.saturating_sub(3)
                    };
                }
            }
            _ => {}
        }
        Action::None
    }

    fn buttons(&mut self, frame: &mut Frame, area: Rect, controls: &[(String, Control)]) {
        let widths: Vec<u16> = controls
            .iter()
            .map(|(label, _)| (Line::from(label.as_str()).width() as u16 + 4).min(area.width))
            .collect();
        let (mut start, mut y) = (0, area.y);
        while start < controls.len() && y + 3 <= area.bottom() {
            let (mut end, mut used) = (start, 0);
            while end < controls.len() {
                let needed = widths[end] + u16::from(end > start);
                if used + needed > area.width {
                    break;
                }
                used += needed;
                end += 1;
            }
            let mut x = area.x + (area.width - used) / 2;
            for index in start..end {
                let (label, control) = &controls[index];
                let width = widths[index];
                let selected = matches!(control, Control::Go(page) if *page == self.page)
                    || (*control == Control::ViewSelected && self.selected_only)
                    || (*control == Control::HelpTopic(self.help_topic) && self.page == Page::Help)
                    || (*control == Control::Stay && !self.exit_selected)
                    || (*control == Control::ConfirmExit && self.exit_selected);
                let selected = selected
                    || (*control == Control::UpdateLater && !self.update_selected)
                    || (*control == Control::InstallUpdate && self.update_selected);
                let rect = Rect::new(x, y, width, 3);
                let style = if selected {
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(FOREGROUND).bg(BACKGROUND)
                };
                frame.render_widget(
                    Paragraph::new(label.as_str())
                        .alignment(Alignment::Center)
                        .style(style)
                        .block(panel("").border_style(Style::default().fg(if selected {
                            ACCENT
                        } else {
                            EDGE
                        }))),
                    rect,
                );
                self.hits.push((rect, *control));
                x += width + 1;
            }
            start = end;
            y += 3;
        }
    }

    fn navigation(&self, width: u16) -> Vec<(String, Control)> {
        let pages = [
            ("Home", Page::Home),
            ("Tweaks", Page::Browse),
            ("Backups", Page::Backups),
            ("Hardware", Page::Info),
            ("FPS", Page::Settings),
            ("Tools", Page::Tools),
            ("Help", Page::Help),
            ("Updates", Page::Updates),
        ];
        let all: Vec<_> = pages
            .iter()
            .map(|(label, page)| ((*label).into(), Control::Go(*page)))
            .collect();
        if button_height(&all, width) == 3 {
            return all;
        }
        let current = pages
            .iter()
            .position(|(_, page)| *page == self.page)
            .unwrap_or({
                if self.page == Page::WhatsNew {
                    7
                } else if self.page == Page::HardwareDetails {
                    3
                } else if self.backup_review
                    || matches!(self.page, Page::Restore | Page::ConfirmBackup)
                {
                    2
                } else {
                    1
                }
            });
        [
            (
                (current + pages.len() - 1) % pages.len(),
                "Previous section",
            ),
            (current, pages[current].0),
            ((current + 1) % pages.len(), "Next section"),
        ]
        .into_iter()
        .map(|(index, label)| (label.into(), Control::Go(pages[index].1)))
        .collect()
    }

    fn list_targets(
        &mut self,
        area: Rect,
        offset: usize,
        count: usize,
        control: fn(usize) -> Control,
    ) {
        for (row, index) in (offset..count).take(usize::from(area.height)).enumerate() {
            self.hits.push((
                Rect::new(area.x, area.y + row as u16, area.width, 1),
                control(index),
            ));
        }
    }

    fn actions(&self) -> Vec<(String, Control)> {
        let controls: Vec<(String, Control)> = match self.page {
            Page::Home => vec![
                ("Explore tweaks".into(), Control::Go(Page::Browse)),
                ("Recommended".into(), Control::Go(Page::Recommended)),
                ("Backups".into(), Control::Go(Page::Backups)),
                ("Exit".into(), Control::Quit),
            ],
            Page::Browse => vec![
                (format!("Review {}", self.selected.len()), Control::Review),
                ("Search".into(), Control::Search),
                ("Details".into(), Control::Details),
                ("Setups".into(), Control::Go(Page::Setups)),
                ("Recommended".into(), Control::Go(Page::Recommended)),
            ],
            Page::Review => vec![
                (
                    if self.backup_review {
                        "Restore backup"
                    } else {
                        "Apply reviewed changes"
                    }
                    .into(),
                    Control::Apply,
                ),
                ("Back to tweaks".into(), Control::Go(Page::Browse)),
            ],
            Page::ConfirmAdvanced => vec![
                ("Confirm advanced changes".into(), Control::ConfirmAdvanced),
                ("Cancel".into(), Control::Go(Page::Review)),
            ],
            Page::Restore => vec![
                ("Restore saved originals".into(), Control::Restore),
                ("Cancel".into(), Control::Go(Page::Home)),
            ],
            Page::Tools => vec![
                ("Open selected tool".into(), Control::OpenTool),
                ("Back".into(), Control::Go(Page::Home)),
            ],
            Page::FpsConsent => vec![
                ("Download and enable FPS".into(), Control::EnableFps),
                ("Cancel".into(), Control::Go(Page::Settings)),
            ],
            Page::Info => vec![
                ("Details".into(), Control::OpenHardware),
                ("Refresh".into(), Control::RefreshHardware),
            ],
            Page::HardwareDetails => vec![
                ("All hardware".into(), Control::Go(Page::Info)),
                ("Refresh".into(), Control::RefreshHardware),
            ],
            Page::Backups => vec![
                ("Review saved".into(), Control::ReviewHistory),
                ("Refresh".into(), Control::RefreshBackups),
                ("Save backup".into(), Control::SaveBackup),
                ("Open backup".into(), Control::OpenBackup),
                ("Undo last".into(), Control::Go(Page::Restore)),
            ],
            Page::ConfirmBackup => vec![
                ("Restore now".into(), Control::RestoreBackup),
                ("Cancel".into(), Control::Go(Page::Review)),
            ],
            Page::Setups => vec![
                ("Gaming".into(), Control::Preset(0)),
                ("Quiet".into(), Control::Preset(1)),
                ("Privacy".into(), Control::Preset(2)),
                ("Clear".into(), Control::ClearSelection),
                ("Back".into(), Control::Go(Page::Browse)),
            ],
            Page::Details => vec![
                (
                    if self
                        .focused_tweak()
                        .is_some_and(|tweak| self.selected.contains(tweak.id))
                    {
                        "Unselect"
                    } else {
                        "Select"
                    }
                    .into(),
                    Control::ToggleTweak,
                ),
                (
                    (if self.detail_origin == Page::Recommended {
                        "Back to recommendations"
                    } else {
                        "Back to tweaks"
                    })
                    .into(),
                    Control::BackToTweaks,
                ),
            ],
            Page::Recommended => vec![
                (format!("Review {}", self.selected.len()), Control::Review),
                ("Details".into(), Control::Details),
                ("Clear".into(), Control::ClearSelection),
                ("Back".into(), Control::Go(Page::Home)),
            ],
            Page::Settings => vec![("Exit".into(), Control::Quit)],
            Page::Updates => vec![
                ("Check again".into(), Control::CheckUpdate),
                ("View update".into(), Control::ShowUpdate),
                ("What's new".into(), Control::Go(Page::WhatsNew)),
            ],
            Page::WhatsNew => vec![
                ("What's new".into(), Control::Go(Page::WhatsNew)),
                ("Updates".into(), Control::Go(Page::Updates)),
                ("Home".into(), Control::Go(Page::Home)),
            ],
            Page::Help => vec![
                ("Scroll up".into(), Control::ScrollArticle(false)),
                ("Scroll down".into(), Control::ScrollArticle(true)),
                ("Exit".into(), Control::Quit),
            ],
            _ => vec![("Exit".into(), Control::Quit)],
        };
        controls
    }

    fn footer(&self, width: u16) -> Vec<Line<'static>> {
        let hint = match self.page {
            Page::Browse if self.searching => "Type to search. Enter finishes. Esc clears.",
            Page::Browse => "Space select / Enter review / V selected / ? help",
            Page::Review if self.backup_review => {
                "Review current and saved values before restoring."
            }
            Page::Review => "Review current and desired values before applying.",
            Page::Settings if self.editing_game => {
                "Type the game's filename. Choose Add game when ready."
            }
            Page::Settings => "Click a setting to change it. See Help for keys.",
            Page::Home => "Choose a section / ? help",
            Page::Details => "Space select / Esc back / PgUp PgDn scroll",
            Page::Info => "Arrows select / Enter details / U refresh",
            Page::HardwareDetails => "Esc back / PgUp PgDn scroll / U refresh",
            Page::Help => "Click topics / Wheel scrolls / Left Right topics",
            Page::Recommended => "Space select / D details / Enter review",
            _ => "Scroll for more. Keyboard controls are in Help.",
        };
        control_lines(&[hint], width)
    }

    pub fn draw(&mut self, frame: &mut Frame) {
        self.draw_content(frame);
        if self.ascii {
            for cell in &mut frame.buffer_mut().content {
                let symbol = match cell.symbol() {
                    "╭" | "╮" | "╰" | "╯" | "┌" | "┐" | "└" | "┘" => "+",
                    "─" => "-",
                    "│" => "|",
                    "✓" => "x",
                    "●" => "*",
                    "⚠" => "!",
                    "→" => ">",
                    "↶" => "<",
                    _ => continue,
                };
                cell.set_symbol(symbol);
            }
        }
    }

    fn draw_content(&mut self, frame: &mut Frame) {
        if self.page == Page::Recommended {
            self.seed_recommendations();
        }
        self.hits.clear();
        let area = frame.area();
        frame.render_widget(
            Block::default().style(Style::default().bg(BACKGROUND).fg(FOREGROUND)),
            area,
        );
        if area.width < 56 || area.height < 20 {
            frame.render_widget(
                Paragraph::new(
                    wrap_words(
                        "NightOwl\n\nResize this window\nMinimum: 56x20\n\nCtrl+Q exit / --list",
                        area.width.saturating_sub(2) as usize,
                    )
                    .join("\n"),
                )
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: true }),
                centered(area, area.width.saturating_sub(2), 8),
            );
            self.draw_modal(frame);
            self.draw_update_modal(frame);
            return;
        }
        let bounds = centered(area, area.width.min(160), area.height.min(56));
        let outer = panel("");
        let inner = outer.inner(bounds);
        frame.render_widget(outer, bounds);
        let navigation = self.navigation(inner.width);
        let actions = self.actions();
        let rows = Layout::vertical([
            Constraint::Length(2),
            Constraint::Length(button_height(&navigation, inner.width)),
            Constraint::Min(3),
            Constraint::Length(button_height(&actions, inner.width) + 1),
        ])
        .split(inner);
        let status = if self.demo {
            "Preview / read-only"
        } else if self.admin {
            "Windows / Administrator"
        } else {
            "Windows / Standard user"
        };
        let (indicator, color) = self.indicator();
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(vec![
                    Span::styled(
                        format!(" NightOwl {}", env!("CARGO_PKG_VERSION")),
                        Style::default().fg(FOREGROUND).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(format!("   {status}"), Style::default().fg(MUTED)),
                    Span::styled(format!("  ● {indicator}"), Style::default().fg(color)),
                ]),
                Line::from(
                    if self.scanning || self.settings_busy || self.operation_busy {
                        if self.scanning {
                            " Reading installed hardware...".to_owned()
                        } else {
                            " Working...".to_owned()
                        }
                    } else if self.hint.is_empty() {
                        String::new()
                    } else {
                        format!(" {}", self.hint)
                    },
                ),
            ])
            .style(Style::default().fg(MUTED)),
            rows[0],
        );
        self.buttons(frame, rows[1], &navigation);
        match self.page {
            Page::Home => self.home(frame, rows[2]),
            Page::Browse => self.browse(frame, rows[2]),
            Page::Review => self.review(frame, rows[2]),
            Page::Recommended => self.recommended(frame, rows[2]),
            Page::Info => self.info(frame, rows[2]),
            Page::HardwareDetails => self.hardware_details(frame, rows[2]),
            Page::Tools => self.tools(frame, rows[2]),
            Page::Help => self.help(frame, rows[2]),
            Page::Message => scroll_text(frame, rows[2], "Result", &self.message, &mut self.scroll),
            Page::Restore => scroll_text(frame, rows[2], "Restore saved changes", "NightOwl restores the exact values saved for this Windows user and PC.\n\nOnly settings attempted by NightOwl are eligible. An externally changed value is a conflict and is left alone. Completed restorations are not repeated.\n\nChoose Restore saved originals to continue, or Cancel to return.", &mut self.scroll),
            Page::Settings => self.settings(frame, rows[2]),
            Page::FpsConsent => scroll_text(frame, rows[2], "Enable automatic FPS?", "First use downloads PresentMon from its official release and verifies its checksum.\n\nNightOwl measures recognized games and your added executable names while the visible tray companion runs. Capture may require administrator privileges and adds some overhead.\n\nChoose Download and enable FPS to prepare PresentMon, enable capture and start the companion. You can keep using the terminal during the download.\n\nCancel leaves preferences unchanged. Turn Automatic FPS off on the FPS page to stop capture.", &mut self.scroll),
            Page::ConfirmAdvanced => scroll_text(frame, rows[2], "Confirm advanced changes", "Some selected settings disable Windows features or change system behavior.\n\nYou have already reviewed their current values, desired values and trade-offs. Confirm only if you want these advanced changes. Originals are saved before writing; a failed write triggers recovery.\n\nChoose Confirm advanced changes to continue, or Cancel to return to the review.", &mut self.scroll),
            Page::Backups => self.backups(frame,rows[2]),
            Page::Updates => self.updates(frame,rows[2]),
            Page::WhatsNew => scroll_text(frame,rows[2],"What's new",crate::update::WHATS_NEW,&mut self.scroll),
            Page::ConfirmBackup => scroll_text(frame, rows[2], "Restore this backup?", "The saved values will replace the current settings shown in your review.\n\nNightOwl saves the current values for Undo last before writing and verifies each result. If values have changed since review, reopen the backup.\n\nPower restores may select the saved plan. Present battery/DC values stay unchanged. Some captured settings require an administrator console. Interrupted operations need recovery first; earlier completed originals are kept as automatic backups.\n\nChoose Restore now only when you are ready. Cancel returns to the preview.", &mut self.scroll),
            Page::Setups => scroll_text(frame, rows[2], "Quick setups", "Gaming\nSelect Game Mode and a small set of graphics preferences.\n\nQuiet desktop\nSelect a quieter desktop with fewer visual effects.\n\nPrivacy\nSelect documented suggestion and advertising preferences.\n\nA setup only selects settings. Review every change before applying it.", &mut self.scroll),
            Page::Details => {
                let text = self.focused_tweak()
                    .map(|tweak| if self.detail_origin == Page::Recommended { self.recommendation_details(tweak) } else { details_text(tweak, self.values.get(tweak.id), self.demo) })
                    .unwrap_or_else(|| "No setting selected.".into());
                scroll_text(frame, rows[2], "Setting details", &text, &mut self.scroll);
            }
        }
        let footer = Layout::vertical([
            Constraint::Length(button_height(&actions, inner.width)),
            Constraint::Length(1),
        ])
        .split(rows[3]);
        self.buttons(frame, footer[0], &actions);
        frame.render_widget(
            Paragraph::new(self.footer(inner.width)).style(Style::default().fg(MUTED)),
            footer[1],
        );
        self.draw_modal(frame);
        self.draw_update_modal(frame);
    }

    fn home(&mut self, frame: &mut Frame, area: Rect) {
        let hero_height = if area.height >= 22 && area.width >= 82 {
            18
        } else if area.height >= 15 && area.width >= 60 {
            11
        } else {
            0
        };
        let rows = Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(hero_height),
            Constraint::Length(4),
            Constraint::Fill(2),
        ])
        .split(area);
        if hero_height > 0 {
            self.hero(frame, rows[1]);
        }
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(if self.selected.is_empty() {
                    format!(
                        "{} settings to explore. Make Windows yours.",
                        self.catalog.len()
                    )
                } else {
                    format!("{} selected. Ready for your review.", self.selected.len())
                })
                .style(Style::default().fg(ACCENT)),
                Line::from("Start with Recommended. Uncheck anything.")
                    .style(Style::default().fg(FOREGROUND)),
                Line::from("Review > Apply. Nothing changes until Apply.")
                    .style(Style::default().fg(MUTED)),
                Line::from("Enter: Recommended / Mouse: buttons / ?: Help")
                    .style(Style::default().fg(MUTED)),
            ])
            .alignment(Alignment::Center),
            rows[2],
        );
    }

    fn update_preferences(&mut self, preferences: Preferences) {
        if preferences
            .games
            .iter()
            .any(|game| game.eq_ignore_ascii_case(&self.game))
        {
            self.game.clear();
        }
        self.preferences = preferences;
        self.preferences_ready = true;
    }

    fn advance_animation(&mut self, elapsed: Duration) -> bool {
        let next = elapsed.as_millis() as u64 / OWL_FRAME_MS;
        if self.page != Page::Home || next == self.tick {
            return false;
        }
        self.tick = next;
        true
    }

    fn hero(&self, frame: &mut Frame, area: Rect) {
        let wide = area.height >= 16 && area.width >= 80;
        let art = owl::art(self.tick, wide);
        let body = owl::body_spans(self.tick, wide);
        let lines: Vec<Line> = art
            .lines()
            .zip(body)
            .map(|(line, body)| {
                let mut spans = Vec::new();
                let mut column = 0;
                for part in body {
                    spans.push(Span::styled(
                        &line[column..part.start],
                        Style::default().fg(FOREGROUND),
                    ));
                    spans.push(Span::styled(
                        &line[part.clone()],
                        Style::default().fg(ACCENT),
                    ));
                    column = part.end;
                }
                spans.push(Span::styled(
                    &line[column..],
                    Style::default().fg(FOREGROUND),
                ));
                Line::from(spans)
            })
            .collect();
        frame.render_widget(Paragraph::new(lines).alignment(Alignment::Center), area);
    }

    fn browse(&mut self, frame: &mut Frame, area: Rect) {
        let rows = Layout::vertical([Constraint::Length(4), Constraint::Min(3)]).split(area);
        let heading = if self.query.is_empty() && !self.searching {
            format!(
                "{} / {} shown / {} selected",
                if self.selected_only {
                    "Selected settings"
                } else {
                    Category::ALL[self.category].label()
                },
                self.visible().len(),
                self.selected.len()
            )
        } else {
            format!("Search: {}", self.query)
        };
        frame.render_widget(
            Paragraph::new(heading)
                .alignment(Alignment::Left)
                .style(Style::default().fg(ACCENT)),
            Rect::new(rows[0].x, rows[0].y, rows[0].width, 1),
        );
        if self.searching || !self.query.is_empty() {
            frame.render_widget(Paragraph::new("Search: "), rows[0]);
            input_text(
                frame,
                Rect::new(rows[0].x + 8, rows[0].y, rows[0].width.saturating_sub(8), 1),
                &self.query,
                self.searching,
            );
        }
        self.buttons(
            frame,
            Rect::new(rows[0].x, rows[0].y + 1, rows[0].width, 3),
            &[
                (
                    "Prev".into(),
                    Control::Category(
                        (self.category + Category::ALL.len() - 1) % Category::ALL.len(),
                    ),
                ),
                (
                    "Next".into(),
                    Control::Category((self.category + 1) % Category::ALL.len()),
                ),
                (
                    (if self.selected_only {
                        "All tweaks"
                    } else {
                        "Selected"
                    })
                    .into(),
                    Control::ViewSelected,
                ),
                ("Clear".into(), Control::ClearSelection),
            ],
        );
        let area = rows[1];
        let single = area.height < 10 || area.width < 84;
        let (list, details) = if area.width >= 100 && !single {
            let columns = Layout::horizontal([
                Constraint::Length(23),
                Constraint::Percentage(43),
                Constraint::Min(30),
            ])
            .spacing(1)
            .split(area);
            let categories = Category::ALL.iter().enumerate().map(|(index, category)| {
                let count = self
                    .catalog
                    .iter()
                    .filter(|tweak| tweak.category == *category && self.selected.contains(tweak.id))
                    .count();
                ListItem::new(
                    Line::from(format!(
                        "{}{}",
                        if *category == Category::Background {
                            "Memory & tasks"
                        } else {
                            category.label()
                        },
                        if count > 0 {
                            format!(" ({count})")
                        } else {
                            String::new()
                        }
                    ))
                    .alignment(Alignment::Left),
                )
                .style(if index == self.category && !self.selected_only {
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(MUTED)
                })
            });
            let mut state = ListState::default().with_selected(Some(self.category));
            frame.render_stateful_widget(
                List::new(categories).block(panel("Categories")),
                columns[0],
                &mut state,
            );
            self.list_targets(
                panel("").inner(columns[0]),
                state.offset(),
                Category::ALL.len(),
                Control::Category,
            );
            (columns[1], columns[2])
        } else if !single {
            let columns =
                Layout::horizontal([Constraint::Percentage(48), Constraint::Percentage(52)])
                    .spacing(1)
                    .split(area);
            (columns[0], columns[1])
        } else {
            (area, Rect::default())
        };
        let visible = self.visible();
        let items: Vec<ListItem> = visible
            .iter()
            .map(|tweak| {
                let selected = self.selected.contains(tweak.id);
                let spans = vec![
                    Span::styled(
                        if selected { "[✓] " } else { "[ ] " },
                        Style::default().fg(if selected { ACCENT } else { MUTED }),
                    ),
                    Span::raw(format!(
                        "{}{}",
                        tweak.name,
                        if tweak.admin && !self.admin { " *" } else { "" }
                    )),
                ];
                ListItem::new(Line::from(spans))
            })
            .collect();
        let description = if let Some(tweak) = visible.get(self.cursor) {
            let values = self.values.get(tweak.id);
            details_text(tweak, values, self.demo)
        } else if self.selected_only {
            "No selected settings. Choose All tweaks to explore, or pick a quick setup.".into()
        } else if !self.query.is_empty() {
            "No matching settings. Choose Search to edit the query.\n\nSearch includes every category, setting ID, effect and target.".into()
        } else {
            "No reversible settings in this category. Open Tools for Windows maintenance.\n\nWindows chooses TRIM or defragmentation for the detected media. NightOwl leaves SSD maintenance enabled.".into()
        };
        let count = items.len();
        let mut state = ListState::default().with_selected(if visible.is_empty() {
            None
        } else {
            Some(self.cursor.min(visible.len() - 1))
        });
        frame.render_stateful_widget(
            List::new(items)
                .block(panel(&format!(
                    "{} / {}",
                    if self.selected_only {
                        "Selected"
                    } else {
                        "Choose tweaks"
                    },
                    count
                )))
                .highlight_symbol("> ")
                .highlight_style(Style::default().fg(FOREGROUND).add_modifier(Modifier::BOLD)),
            list,
            &mut state,
        );
        self.list_targets(panel("").inner(list), state.offset(), count, Control::Tweak);
        if count == 0 {
            frame.render_widget(
                Paragraph::new(if self.selected_only {
                    "No selected settings"
                } else {
                    "No matching settings"
                })
                .style(Style::default().fg(MUTED)),
                panel("").inner(list),
            );
        }
        if !details.is_empty() {
            scroll_text(frame, details, "Details", &description, &mut self.scroll);
        }
    }

    fn review(&mut self, frame: &mut Frame, area: Rect) {
        let ready = self
            .plan
            .iter()
            .filter(|row| row.status == PlanStatus::Change)
            .count();
        let already = self
            .plan
            .iter()
            .filter(|row| row.status == PlanStatus::AlreadySet)
            .count();
        let unavailable = self.plan.len() - ready - already;
        let rows = Layout::vertical([Constraint::Length(1), Constraint::Min(3)]).split(area);
        frame.render_widget(
            Paragraph::new(format!(
                "{ready} ready / {already} already set / {unavailable} unavailable"
            ))
            .style(Style::default().fg(ACCENT)),
            rows[0],
        );
        let area = rows[1];
        let (list, details) = if area.width >= 84 {
            let columns =
                Layout::horizontal([Constraint::Percentage(40), Constraint::Percentage(60)])
                    .spacing(1)
                    .split(area);
            (columns[0], columns[1])
        } else {
            let rows =
                Layout::vertical([Constraint::Percentage(38), Constraint::Min(4)]).split(area);
            (rows[0], rows[1])
        };
        let items: Vec<_> = self
            .plan
            .iter()
            .map(|row| {
                let (label, color) = match row.status {
                    PlanStatus::Change => ("Ready", ACCENT),
                    PlanStatus::AlreadySet => ("Set", SUCCESS),
                    PlanStatus::Unavailable(_) => ("Skip", WARNING),
                };
                ListItem::new(
                    Line::from(vec![
                        Span::styled(format!("{label} "), Style::default().fg(color)),
                        Span::raw(row.tweak.name),
                    ])
                    .alignment(Alignment::Left),
                )
            })
            .collect();
        let count = items.len();
        let mut state = ListState::default().with_selected(if self.plan.is_empty() {
            None
        } else {
            Some(self.cursor.min(self.plan.len() - 1))
        });
        frame.render_stateful_widget(
            List::new(items)
                .block(panel("Reviewed selection"))
                .highlight_symbol("> ")
                .highlight_style(Style::default().fg(FOREGROUND).add_modifier(Modifier::BOLD)),
            list,
            &mut state,
        );
        self.list_targets(
            panel("").inner(list),
            state.offset(),
            count,
            Control::ReviewRow,
        );
        let mut text = self
            .plan
            .get(self.cursor)
            .map(|row| details_text(&row.tweak, Some(row), self.demo))
            .unwrap_or_else(|| "No reviewed selection.".into());
        text.push_str(&format!("\n\n{ready} changes ready. Unavailable and already-set entries are skipped.\n{}\n{}", if self.backup_review { "Choose Restore backup to continue to confirmation. Current values are saved for Undo last." } else { "Choose Apply reviewed changes to save originals and verify the changes. Advanced settings ask for confirmation." }, self.message));
        scroll_text(
            frame,
            details,
            "Current and desired values",
            &text,
            &mut self.scroll,
        );
    }

    fn tools(&mut self, frame: &mut Frame, area: Rect) {
        let (list, details) = if area.width >= 84 {
            let columns =
                Layout::horizontal([Constraint::Percentage(48), Constraint::Percentage(52)])
                    .split(area);
            (columns[0], columns[1])
        } else {
            let rows =
                Layout::vertical([Constraint::Percentage(55), Constraint::Min(4)]).split(area);
            (rows[0], rows[1])
        };
        let mut state = ListState::default().with_selected(Some(self.tool));
        let items: Vec<_> = system::GUIDES
            .iter()
            .map(|(name, _)| ListItem::new(Line::from((*name).to_owned())))
            .collect();
        let count = items.len();
        frame.render_stateful_widget(
            List::new(items)
                .block(panel("Windows tools"))
                .highlight_symbol("> ")
                .highlight_style(Style::default().fg(FOREGROUND).add_modifier(Modifier::BOLD)),
            list,
            &mut state,
        );
        self.list_targets(panel("").inner(list), state.offset(), count, Control::Tool);
        let text = format!(
            "{}\n\n{}{}",
            system::GUIDES[self.tool].0,
            system::GUIDES[self.tool].1,
            if self.demo {
                "\n\nDemo: opening tools is disabled."
            } else {
                "\n\nChoose Open selected tool to continue."
            }
        );
        scroll_text(frame, details, "What opens", &text, &mut self.scroll);
    }

    fn settings(&mut self, frame: &mut Frame, area: Rect) {
        let preferences = [
            (
                "Auto FPS",
                self.preferences.automatic_fps,
                Control::AutomaticFps,
            ),
            ("Startup", self.preferences.autostart, Control::Autostart),
            ("Tray", self.preferences.background, Control::Background),
        ];
        let controls_for = |compact| {
            preferences
                .into_iter()
                .map(|(label, enabled, control)| {
                    let state = if !self.preferences_ready {
                        "N/A"
                    } else if enabled {
                        "On"
                    } else {
                        "Off"
                    };
                    let text = if compact {
                        let label = match control {
                            Control::AutomaticFps => "FPS",
                            Control::Autostart => "Start",
                            _ => "Tray",
                        };
                        format!("{label} {state}")
                    } else {
                        format!("{label}: {state}")
                    };
                    (text, control)
                })
                .collect::<Vec<_>>()
        };
        let mut controls = controls_for(false);
        if button_height(&controls, area.width) > 3 {
            controls = controls_for(true);
        }
        let rows = Layout::vertical([
            Constraint::Length(button_height(&controls, area.width)),
            Constraint::Min(3),
            Constraint::Length(3),
        ])
        .split(area);
        self.buttons(frame, rows[0], &controls);
        let text = format!("{}\n{}\n\n{}\n\nAutomatic FPS asks before downloading the official PresentMon tool. It measures game frames while the visible tray companion runs.\n\nClick the field to add an exact filename such as game.exe. Recognized Steam and Epic games can be detected automatically.\n\nGames watched:\n{}", self.settings_notice, self.settings_status, if self.demo { "This Linux session is read-only. Native game capture requires Windows." } else { "The tray menu can stop the companion and capture at any time. Windows startup is optional." }, if self.preferences.games.is_empty() { "No custom games added.".into() } else { self.preferences.games.join("\n") });
        scroll_text(
            frame,
            rows[1],
            "FPS and background",
            &text,
            &mut self.scroll,
        );
        let input_row = Layout::horizontal([Constraint::Min(12), Constraint::Length(12)])
            .spacing(1)
            .split(rows[2]);
        let field = panel(if self.editing_game {
            "Game filename / typing"
        } else {
            "Game filename / click to type"
        });
        let inner = field.inner(input_row[0]);
        frame.render_widget(field, input_row[0]);
        input_text(
            frame,
            inner,
            if self.game.is_empty() && !self.editing_game {
                "game.exe"
            } else {
                &self.game
            },
            self.editing_game,
        );
        self.hits.push((input_row[0], Control::EditGame));
        self.buttons(
            frame,
            input_row[1],
            &[("Add game".into(), Control::AddGame)],
        );
    }
}

fn conflicting(a: &Operation, b: &Operation) -> bool {
    match (a, b) {
        (Operation::PowerPlan { .. }, Operation::PowerPlan { .. }) => true,
        (
            Operation::PowerValue {
                subgroup: a_group,
                setting: a_setting,
                ..
            },
            Operation::PowerValue {
                subgroup: b_group,
                setting: b_setting,
                ..
            },
        ) => a_group.eq_ignore_ascii_case(b_group) && a_setting.eq_ignore_ascii_case(b_setting),
        _ => false,
    }
}

fn plan_status(status: &PlanStatus) -> String {
    match status {
        PlanStatus::Change => "Ready".into(),
        PlanStatus::AlreadySet => "Already set".into(),
        PlanStatus::Unavailable(reason) => format!("Unavailable: {reason}"),
    }
}

fn registry_value(value: &RegistryValue) -> String {
    if value.kind == 4 && value.bytes.len() == 4 {
        let number = u32::from_le_bytes(value.bytes.as_slice().try_into().unwrap());
        return format!("REG_DWORD {number} (0x{number:08X})");
    }
    if value.kind == 1 && value.bytes.len().is_multiple_of(2) {
        let units: Vec<u16> = value
            .bytes
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .collect();
        if let Ok(text) = String::from_utf16(&units) {
            return format!("REG_SZ {text:?} (UTF-16LE)");
        }
    }
    format!(
        "registry type {}; bytes [{}]",
        value.kind,
        value
            .bytes
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join(" ")
    )
}

fn snapshot(value: &Snapshot) -> String {
    match value {
        Snapshot::Registry { value: None } => "Absent (value not present)".into(),
        Snapshot::Registry { value: Some(value) } => registry_value(value),
        Snapshot::PowerPlan { guid } => format!("scheme {guid}"),
        Snapshot::PowerValue { value } => {
            format!("scheme {}; AC {}; DC {}", value.scheme, value.ac, value.dc)
        }
        Snapshot::Service { startup, running } => format!("startup {startup}; running {running}"),
    }
}

fn target(operation: &Operation) -> String {
    match operation {
        Operation::Registry {
            hive, key, name, ..
        } => format!(
            "{}\\{key}\\{name}",
            if *hive == Hive::User { "HKCU" } else { "HKLM" }
        ),
        Operation::PowerPlan { .. } => "Active Windows power scheme".into(),
        Operation::PowerValue {
            subgroup, setting, ..
        } => format!("Power subgroup {subgroup}; setting {setting}"),
        Operation::Service { name, .. } => format!("Windows service {name}"),
    }
}

fn desired(operation: &Operation) -> String {
    match operation {
        Operation::Registry { value, .. } => registry_value(value),
        Operation::PowerPlan { guid } => format!("scheme {guid}"),
        Operation::PowerValue { ac, .. } => {
            format!("AC {ac}; DC unchanged; active scheme unchanged")
        }
        Operation::Service { startup, stop, .. } => format!(
            "startup {startup}; running {}",
            if *stop { "false" } else { "unchanged" }
        ),
    }
}

fn details_text(tweak: &Tweak, row: Option<&PlanRow>, demo: bool) -> String {
    let current = row
        .and_then(|row| row.before.as_ref())
        .map(snapshot)
        .unwrap_or_else(|| {
            if demo {
                "Not read in demo".into()
            } else {
                "Unavailable / not read".into()
            }
        });
    let after = row
        .and_then(|row| row.after.as_ref())
        .map(snapshot)
        .unwrap_or_else(|| desired(&tweak.operation));
    let status = row
        .map(|row| format!("\n{}", plan_status(&row.status)))
        .unwrap_or_default();
    format!(
        "{}\nCurrent: {current}\nDesired: {after}{status}\n\n{} / {}\n\n{}\n\n{}\n\nTarget: {}\n\n{}{}Source: {}\nID: {}",
        tweak.name,
        tweak.category.label(),
        tweak.risk.label(),
        tweak.description,
        tweak.caution,
        target(&tweak.operation),
        if tweak.admin {
            "Requires administrator.\n".to_owned()
        } else {
            String::new()
        },
        if tweak.restart {
            "Restart the affected app, sign out or restart Windows as required.\n".to_owned()
        } else {
            String::new()
        },
        tweak.source,
        tweak.id
    )
}

fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for source in text.split('\n') {
        let mut current = String::new();
        for word in source.split_whitespace() {
            if !current.is_empty()
                && Line::from(current.as_str()).width() + 1 + Line::from(word).width() > width
            {
                lines.push(std::mem::take(&mut current));
            }
            if !current.is_empty() {
                current.push(' ');
            }
            let word = Line::from(word);
            for grapheme in word.styled_graphemes(Style::default()) {
                if !current.is_empty()
                    && Line::from(current.as_str()).width() + Line::from(grapheme.symbol).width()
                        > width
                {
                    lines.push(std::mem::take(&mut current));
                }
                current.push_str(grapheme.symbol);
            }
        }
        lines.push(current);
    }
    lines
}

fn input_text(frame: &mut Frame, area: Rect, text: &str, editing: bool) {
    if area.is_empty() {
        return;
    }
    let width = Line::from(text).width();
    let cursor = width;
    let visible = usize::from(area.width.saturating_sub(1));
    let offset = width.saturating_sub(visible).min(cursor);
    frame.render_widget(Paragraph::new(text).scroll((0, offset as u16)), area);
    if editing {
        frame.set_cursor_position((
            area.x + cursor.saturating_sub(offset).min(visible) as u16,
            area.y,
        ));
    }
}

fn button_height(controls: &[(String, Control)], width: u16) -> u16 {
    if controls.is_empty() || width == 0 {
        return 0;
    }
    let mut rows = 1;
    let mut used = 0;
    for (label, _) in controls {
        let needed = (Line::from(label.as_str()).width() as u16 + 4).min(width);
        if used > 0 && used + needed > width {
            rows += 1;
            used = 0;
        }
        used += needed + 1;
    }
    rows * 3
}

fn control_lines(controls: &[&str], width: u16) -> Vec<Line<'static>> {
    wrap_words(&controls.join(" / "), usize::from(width))
        .into_iter()
        .map(Line::from)
        .collect()
}

fn scroll_text(frame: &mut Frame, area: Rect, title: &str, text: &str, scroll: &mut u16) {
    let inner = panel(title).inner(area);
    let lines = wrap_words(text, usize::from(inner.width));
    let maximum = lines
        .len()
        .saturating_sub(usize::from(inner.height))
        .min(usize::from(u16::MAX)) as u16;
    *scroll = (*scroll).min(maximum);
    let title = if maximum > 0 {
        format!(
            "{title} [{}/{}]",
            scroll.saturating_add(1),
            maximum.saturating_add(1)
        )
    } else {
        title.to_owned()
    };
    frame.render_widget(
        Paragraph::new(lines.join("\n"))
            .block(panel(&title))
            .alignment(Alignment::Left)
            .scroll((*scroll, 0)),
        area,
    );
}

fn panel(title: &str) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(EDGE))
        .title(title.to_owned())
        .title_alignment(Alignment::Left)
}

pub fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

pub fn preview(width: u16, height: u16, tick: u64) -> Result<String> {
    let mut app = App::new(crate::catalog::all(), SystemInfo::preview(), true, false);
    app.tick = tick;
    let mut terminal = Terminal::new(TestBackend::new(width, height))?;
    terminal.draw(|frame| app.draw(frame))?;
    let buffer = terminal.backend().buffer();
    let mut text = String::new();
    for row in 0..height {
        for col in 0..width {
            text.push_str(buffer[(col, row)].symbol());
        }
        text.push('\n');
    }
    Ok(text)
}

struct SettingsResult {
    preferences: Option<Preferences>,
    status: String,
    error: Option<String>,
    read_only: bool,
}

enum BackupTask {
    Apply(Vec<PlanRow>),
    Save,
    Open,
    Restore(BackupPlan),
    Undo,
    History,
    ReviewHistory(PathBuf),
}

enum BackupOutcome {
    Applied(usize),
    Cancelled,
    Saved(PathBuf, BackupInfo),
    Reviewed(PathBuf, BackupPlan),
    Restored(usize),
    History(Vec<BackupHistoryEntry>),
}

fn completed_backup(
    worker: std::thread::JoinHandle<std::result::Result<BackupOutcome, String>>,
) -> std::result::Result<BackupOutcome, String> {
    worker.join().unwrap_or_else(|_| Err("The backup worker stopped unexpectedly. Your backup is retained. Open Backups / Undo last to check recovery.".into()))
}

fn backup_work<B: Backend>(
    engine: Engine<B>,
    task: BackupTask,
    progress: mpsc::Sender<OperationEvent>,
) -> Result<BackupOutcome> {
    let report = |event| {
        let _ = progress.send(event);
    };
    match task {
        BackupTask::History => Ok(BackupOutcome::History(engine.list_backups()?)),
        BackupTask::ReviewHistory(path) => Ok(BackupOutcome::Reviewed(
            path.clone(),
            engine.review_backup(&path)?,
        )),
        BackupTask::Apply(rows) => Ok(BackupOutcome::Applied(
            engine.apply_with_progress(&rows, report)?,
        )),
        BackupTask::Save => {
            let Some(path) = crate::dialogs::backup_file(true, &engine.backup_directory())? else {
                return Ok(BackupOutcome::Cancelled);
            };
            let info = engine.create_backup(&path)?;
            Ok(BackupOutcome::Saved(path, info))
        }
        BackupTask::Open => {
            let Some(path) = crate::dialogs::backup_file(false, &engine.backup_directory())? else {
                return Ok(BackupOutcome::Cancelled);
            };
            let plan = engine.review_backup(&path)?;
            Ok(BackupOutcome::Reviewed(path, plan))
        }
        BackupTask::Restore(plan) => Ok(BackupOutcome::Restored(
            engine.apply_backup_with_progress(&plan, report)?,
        )),
        BackupTask::Undo => Ok(BackupOutcome::Restored(
            engine.restore_with_progress(report)?,
        )),
    }
}

fn update_settings(action: SettingAction) -> SettingsResult {
    let read_only = matches!(action, SettingAction::Read);
    let result = (|| -> Result<()> {
        match action {
            SettingAction::Read => {}
            SettingAction::AutomaticFps(enabled) => resident::set_automatic_fps(enabled)?,
            SettingAction::Autostart(enabled) => resident::set_autostart(enabled)?,
            SettingAction::Background(enabled) => resident::set_background(enabled)?,
            SettingAction::AddGame(name) => {
                anyhow::ensure!(
                    resident::valid_game(&name),
                    "Use an exact executable name without paths or arguments"
                );
                Preferences::update(|p| {
                    if !p.games.iter().any(|game| game.eq_ignore_ascii_case(&name)) {
                        p.games.push(name);
                    }
                    Ok(())
                })?;
            }
        }
        Ok(())
    })();
    let error = result.err().map(|error| format!("{error:#}"));
    match Preferences::load() {
        Ok(preferences) => SettingsResult {
            preferences: Some(preferences),
            status: resident::status(),
            error,
            read_only,
        },
        Err(load) => SettingsResult {
            preferences: None,
            status: resident::status(),
            error: Some(error.unwrap_or_else(|| format!("{load:#}"))),
            read_only,
        },
    }
}

fn read_current<B: Backend>(app: &mut App, engine: Option<&Engine<B>>) {
    if app.demo
        || app.operation_busy
        || !matches!(app.page, Page::Browse | Page::Details | Page::Recommended)
    {
        return;
    }
    let Some(tweak) = app.focused_tweak().cloned() else {
        return;
    };
    if app.values.contains_key(tweak.id) {
        return;
    }
    let Some(engine) = engine else {
        return;
    };
    let values = engine
        .backend()
        .check_applicability(&tweak)
        .and_then(|()| engine.backend().read(&tweak))
        .and_then(|before| Snapshot::desired(&tweak, &before).map(|after| (before, after)));
    let row = match values {
        Ok((before, after)) => PlanRow {
            status: if before == after {
                PlanStatus::AlreadySet
            } else {
                PlanStatus::Change
            },
            tweak: tweak.clone(),
            before: Some(before),
            after: Some(after),
        },
        Err(error) => PlanRow {
            tweak: tweak.clone(),
            before: None,
            after: None,
            status: PlanStatus::Unavailable(format!("{error:#}")),
        },
    };
    app.values.insert(tweak.id, row);
}

struct TerminalGuard;
impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(
            io::stdout(),
            DisableMouseCapture,
            LeaveAlternateScreen,
            crossterm::cursor::Show
        );
    }
}

pub fn run<B: Backend + Clone + Send + 'static>(
    engine: Option<Engine<B>>,
    catalog: Vec<Tweak>,
) -> Result<()> {
    if !io::stdout().is_terminal() || !io::stdin().is_terminal() {
        anyhow::bail!("Use --preview or --list when the terminal is redirected");
    }
    enable_raw_mode()?;
    let guard = TerminalGuard;
    execute!(
        io::stdout(),
        EnterAlternateScreen,
        EnableMouseCapture,
        crossterm::cursor::Hide
    )?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let demo = engine.is_none();
    let admin = engine
        .as_ref()
        .is_some_and(|engine| engine.backend().is_admin());
    let mut app = App::new(catalog, SystemInfo::pending(), demo, admin);
    app.ascii = cfg!(windows)
        && std::env::var_os("WT_SESSION").is_none()
        && std::env::var_os("TERM_PROGRAM").is_none();
    app.scanning = true;
    if !demo {
        match crate::update::first_open() {
            Ok(true) => app.news_offer = true,
            Err(error) => app.update_notice = format!("Could not save What's new state: {error:#}"),
            Ok(false) => {}
        }
    }
    if !demo {
        match crate::update::take_notice() {
            Ok(Some(notice)) => {
                app.notify(notice);
            }
            Err(error) => {
                app.notify(format!(
                    "Could not read the previous update result: {error:#}"
                ));
            }
            Ok(None) => {}
        }
    }
    let (hardware_tx, hardware_rx) = mpsc::channel();
    let sender = hardware_tx.clone();
    std::thread::spawn(move || {
        let _ = sender.send(system::collect());
    });
    let (settings_tx, settings_rx) = mpsc::channel();
    let (progress_tx, progress_rx) = mpsc::channel();
    let mut update_worker: Option<
        std::thread::JoinHandle<std::result::Result<crate::update::Staged, String>>,
    > = None;
    let (update_tx, update_rx) = mpsc::channel();
    if !demo {
        app.update_checking = true;
        let sender = update_tx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(crate::update::check().map_err(|e| format!("{e:#}")));
        });
    }
    let mut backup_worker: Option<
        std::thread::JoinHandle<std::result::Result<BackupOutcome, String>>,
    > = None;
    let mut backup_plan: Option<BackupPlan> = None;
    if !demo {
        app.settings_busy = true;
        let sender = settings_tx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(update_settings(SettingAction::Read));
        });
    }
    let start = Instant::now();
    let mut last_status = Instant::now();
    let mut dirty = true;
    loop {
        if let Ok(result) = update_rx.try_recv() {
            app.receive_update(result);
            dirty = true;
        }
        if update_worker.as_ref().is_some_and(|w| w.is_finished()) {
            let result = update_worker.take().unwrap().join().unwrap_or_else(|_| {
                Err(
                    "The update worker stopped unexpectedly; your current executable is retained."
                        .into(),
                )
            });
            let result = result.and_then(|staged| {
                let recovery = engine
                    .as_ref()
                    .ok_or_else(|| "Updates require a Windows session".to_owned())?
                    .prepare_update()
                    .map_err(|e| format!("{e:#}"))?;
                let result = crate::update::start_install(&staged).map_err(|e| format!("{e:#}"));
                drop(recovery);
                result
            });
            match result {
                Ok(()) => break,
                Err(error) => {
                    app.update_installing = false;
                    app.update_offer = false;
                    app.show(Page::Updates);
                    app.update_notice=format!("Update preparation failed: {error}\nYour current version and recovery files are retained. Check again to retry.");
                    dirty = true;
                }
            }
        }
        for event in progress_rx.try_iter() {
            app.operation_event(event);
            dirty = true;
        }
        if backup_worker
            .as_ref()
            .is_some_and(|worker| worker.is_finished())
        {
            let result = completed_backup(backup_worker.take().unwrap());
            for event in progress_rx.try_iter() {
                app.operation_event(event);
            }
            app.operation_busy = false;
            match result {
                Ok(BackupOutcome::History(entries)) => {
                    app.backup_history_notice = format!(
                        "{} saved backups. Select one and choose Review saved.",
                        entries.len()
                    );
                    app.backup_history = entries;
                    app.cursor = app.cursor.min(app.backup_history.len().saturating_sub(1));
                }
                Ok(BackupOutcome::Cancelled) => app.hint = "Cancelled. Nothing changed.".into(),
                Ok(BackupOutcome::Applied(count)) => {
                    app.selected.clear();
                    app.values.clear();
                    app.finish_operation(Ok(count));
                }
                Ok(BackupOutcome::Saved(path, info)) => {
                    app.backup_summary = format!(
                        "Saved {} settings to:\n{}\n\n{}",
                        info.saved,
                        path.display(),
                        info.skipped.join("\n")
                    );
                    app.hint =
                        "Backup saved and verified. Windows settings were not changed.".into();
                    app.show(Page::Backups);
                }
                Ok(BackupOutcome::Reviewed(path, plan)) => {
                    app.plan = plan.rows().to_vec();
                    app.message = format!(
                        "Backup: {}\n{}",
                        path.display(),
                        plan.info().skipped.join("\n")
                    );
                    app.backup_review = true;
                    backup_plan = Some(plan);
                    app.show(Page::Review);
                    app.hint = "Backup opened. Review before restoring.".into();
                }
                Ok(BackupOutcome::Restored(count)) => {
                    app.values.clear();
                    backup_plan = None;
                    app.backup_review = false;
                    app.finish_operation(Ok(count));
                }
                Err(error) if app.page == Page::Backups && app.operation.is_none() => {
                    app.status_error = true;
                    app.backup_history_notice = format!("Backup operation failed: {error}");
                    app.hint =
                        "Backup operation failed. Files are retained; Refresh retries history."
                            .into();
                }
                Err(error) => {
                    app.values.clear();
                    if app.operation.is_some() {
                        app.finish_operation(Err(error));
                    } else {
                        app.status_error = true;
                        app.notify(format!("The operation did not complete: {error}\n\nYour saved backup is retained. Use Backups / Undo last if recovery needs attention."));
                    }
                }
            }
            dirty = true;
        }
        if let Ok(info) = hardware_rx.try_recv() {
            app.replace_info(info);
            app.scanning = false;
            dirty = true;
        }
        if let Ok(result) = settings_rx.try_recv() {
            app.settings_busy = false;
            app.settings_status = result.status;
            if let Some(error) = result.error {
                app.status_error = true;
                app.settings_notice = error;
            } else if !result.read_only {
                app.status_error = false;
                app.settings_notice = "Preferences saved and read back successfully.".into();
            }
            if let Some(preferences) = result.preferences {
                app.update_preferences(preferences);
            } else {
                app.preferences_ready = false;
            }
            last_status = Instant::now();
            dirty = true;
        }
        if app.page == Page::Settings
            && !demo
            && !app.settings_busy
            && last_status.elapsed() >= Duration::from_secs(2)
        {
            app.settings_busy = true;
            let sender = settings_tx.clone();
            std::thread::spawn(move || {
                let _ = sender.send(update_settings(SettingAction::Read));
            });
            last_status = Instant::now();
        }
        let offered = app.update_offer;
        app.maybe_offer_update();
        dirty |= offered != app.update_offer;
        dirty |= app.advance_animation(start.elapsed());
        if dirty {
            read_current(&mut app, engine.as_ref());
            terminal.draw(|frame| app.draw(frame))?;
            dirty = false;
        }
        let delay = if app.page == Page::Home {
            OWL_FRAME_MS - start.elapsed().as_millis() as u64 % OWL_FRAME_MS
        } else {
            250
        };
        if !event::poll(Duration::from_millis(delay))? {
            continue;
        }
        let action = match event::read()? {
            Event::Key(key) if key.kind == KeyEventKind::Release => continue,
            Event::Key(key) => app.key(key),
            Event::Mouse(event)
                if matches!(
                    event.kind,
                    MouseEventKind::Down(MouseButton::Left)
                        | MouseEventKind::ScrollDown
                        | MouseEventKind::ScrollUp
                ) =>
            {
                app.mouse(event)
            }
            Event::Resize(_, _) => Action::None,
            _ => continue,
        };
        dirty = true;
        match action {
            Action::None => {}
            Action::CheckUpdate => {
                app.update_checking = true;
                let sender = update_tx.clone();
                std::thread::spawn(move || {
                    let _ = sender.send(crate::update::check().map_err(|e| format!("{e:#}")));
                });
            }
            Action::StageUpdate => {
                if app.operation_busy || app.settings_busy {
                    app.update_notice =
                        "Wait for the current operation to finish before updating.".into();
                    continue;
                }
                let Some(release) = app.update_release.clone() else {
                    continue;
                };
                let ready = engine
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("Updates require Windows"))
                    .and_then(|e| e.prepare_update());
                match ready {
                    Err(error) => {
                        app.update_offer = false;
                        app.show(Page::Updates);
                        app.update_notice = format!("Update blocked: {error:#}");
                        continue;
                    }
                    Ok(lock) => drop(lock),
                }
                app.update_installing = true;
                app.update_notice =
                    "Downloading the reviewed release and verifying its checksum...".into();
                update_worker = Some(std::thread::spawn(move || {
                    crate::update::stage(&release).map_err(|e| format!("{e:#}"))
                }));
            }
            Action::Quit => {
                if app.operation_busy || app.settings_busy {
                    app.hint = "Finishing the current operation before closing.".into();
                } else {
                    break;
                }
            }
            Action::RefreshHardware => {
                app.scanning = true;
                let sender = hardware_tx.clone();
                std::thread::spawn(move || {
                    let _ = sender.send(system::collect());
                });
            }
            Action::OpenTool(tool) => {
                if let Err(error) = system::open_guide(tool) {
                    app.status_error = true;
                    app.notify(format!("Tool could not open: {error:#}"));
                }
            }
            Action::Settings(action) => {
                app.settings_busy = true;
                app.settings_notice = "Working...".into();
                if app.page == Page::FpsConsent {
                    app.show(Page::Settings);
                }
                let sender = settings_tx.clone();
                std::thread::spawn(move || {
                    let _ = sender.send(update_settings(action));
                });
            }
            Action::Review => {
                let ids: Vec<&str> = app.selected.iter().copied().collect();
                let plan = if app.demo {
                    Ok(app
                        .catalog
                        .iter()
                        .filter(|tweak| app.selected.contains(tweak.id))
                        .map(|tweak| PlanRow {
                            tweak: tweak.clone(),
                            before: None,
                            after: None,
                            status: PlanStatus::Unavailable("Demo / no Windows changes".into()),
                        })
                        .collect())
                } else if let Some(engine) = &engine {
                    engine.plan(&ids)
                } else {
                    unreachable!()
                };
                match plan {
                    Ok(plan) => {
                        app.plan = plan;
                        backup_plan = None;
                        app.backup_review = false;
                        app.message.clear();
                        app.show(Page::Review);
                    }
                    Err(error) => {
                        app.status_error = true;
                        app.notify(format!("Review failed: {error:#}"));
                    }
                }
            }
            Action::Apply(confirmed) => {
                if let Some(engine) = engine.as_ref().filter(|_| !app.operation_busy) {
                    if !confirmed
                        && app.plan.iter().any(|row| {
                            row.status == PlanStatus::Change && row.tweak.risk == Risk::Advanced
                        })
                    {
                        app.show(Page::ConfirmAdvanced);
                        app.hint = "Review advanced changes and confirm when ready.".into();
                    } else {
                        let plan = app.plan.clone();
                        app.begin_operation("Applying changes", &plan);
                        let engine = engine.clone();
                        let progress = progress_tx.clone();
                        backup_worker = Some(std::thread::spawn(move || {
                            backup_work(engine, BackupTask::Apply(plan), progress)
                                .map_err(|error| format!("{error:#}"))
                        }));
                    }
                }
            }
            Action::SaveBackup
            | Action::OpenBackup
            | Action::RestoreBackup
            | Action::Restore
            | Action::ListBackups
            | Action::ReviewHistory(_) => {
                if let Some(engine) = engine.as_ref().filter(|_| !app.operation_busy) {
                    let task = match action {
                        Action::ListBackups => BackupTask::History,
                        Action::ReviewHistory(path) => BackupTask::ReviewHistory(path),
                        Action::SaveBackup => BackupTask::Save,
                        Action::OpenBackup => BackupTask::Open,
                        Action::Restore => BackupTask::Undo,
                        Action::RestoreBackup => {
                            let Some(plan) = backup_plan.clone() else {
                                app.notify("Open and review a backup before restoring it.");
                                continue;
                            };
                            BackupTask::Restore(plan)
                        }
                        _ => unreachable!(),
                    };
                    match &task {
                        BackupTask::Restore(plan) => {
                            app.begin_operation("Restoring backup", plan.rows())
                        }
                        BackupTask::Undo => app.begin_operation("Restoring originals", &[]),
                        _ => {}
                    }
                    app.operation_busy = true;
                    app.hint = "Working... Complete the file picker if it is open.".into();
                    let engine = engine.clone();
                    let progress = progress_tx.clone();
                    backup_worker = Some(std::thread::spawn(move || {
                        backup_work(engine, task, progress).map_err(|error| format!("{error:#}"))
                    }));
                }
            }
        }
    }
    terminal.show_cursor()?;
    let background = app.preferences_ready && app.preferences.background;
    drop(terminal);
    drop(guard);
    if background {
        println!(
            "NightOwl terminal closed. The background companion continues in the system tray."
        );
    }
    Ok(())
}
