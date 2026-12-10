use crate::{
    engine::Engine,
    model::{
        Backend, Category, Hive, Operation, PlanRow, PlanStatus, RegistryValue, Risk, Snapshot,
        Tweak,
    },
    resident::{self, Preferences},
    system::{self, SystemInfo},
};
use anyhow::Result;
use crossterm::{
    event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::{CrosstermBackend, TestBackend},
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Color, Style},
    symbols::border,
    text::Line,
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap},
    Frame, Terminal,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, IsTerminal},
    sync::mpsc,
    time::{Duration, Instant},
};

const BACKGROUND: Color = Color::Rgb(16, 17, 16);
const FOREGROUND: Color = Color::Rgb(225, 222, 212);
const MUTED: Color = Color::Rgb(137, 141, 135);
const ACCENT: Color = Color::Rgb(209, 169, 88);
const EDGE: Color = Color::Rgb(61, 64, 58);
const OWL_WIDE: [&str; 4] = [
    include_str!("../assets/owl-wide-0.txt"),
    include_str!("../assets/owl-wide-1.txt"),
    include_str!("../assets/owl-wide-2.txt"),
    include_str!("../assets/owl-wide-3.txt"),
];
const OWL_SMALL: [&str; 4] = [
    include_str!("../assets/owl-small-0.txt"),
    include_str!("../assets/owl-small-1.txt"),
    include_str!("../assets/owl-small-2.txt"),
    include_str!("../assets/owl-small-3.txt"),
];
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
const HELP: &str = "BROWSE\nUp/Down or J/K: move through tweaks\nLeft/Right or Tab/Shift+Tab: category\nSpace: select or deselect\n/: search all categories by name, ID, effect or target\nWhile searching, letters (including Q) are text. Enter finishes typing; Esc clears the search.\n1: Gaming basics; 2: Quiet desktop; 3: Privacy basics\nPresets replace the selection with ordinary preferences. They never apply anything.\nEnter: read current values and review the selection\nS: show the selected tweak's source\n\nREADING\nPgUp/PgDn: scroll details, review, hardware, help and results\nHome/End: beginning/end of the text\nUp/Down: choose a review row or a Windows tool\n\nAPPLY AND RECOVERY\nA: apply only from review\nShift+A: explicitly confirm an Advanced selection\nR: review recovery; Y restores saved originals\nUnavailable and already-set entries are skipped. Original values are saved and read back. Externally changed values are recovery conflicts and remain untouched.\n\nOTHER PAGES\nI: read-only detected hardware\nT: Windows tools and measurement guidance\nF: FPS, background and startup preferences\nF3: enable/disable automatic FPS (first enable offers the PresentMon download)\nF4: toggle Windows autostart\nF5: toggle the tray companion\nF6: save the animation preference\nOn the FPS page, type the exact game.exe filename and Enter to add it. Letters are input; Ctrl+Q exits.\nP: pause/resume this terminal's owl without saving\n?: this keyboard reference\nEsc: return to browsing\nQ or Ctrl+Q: close the terminal. An enabled tray companion continues running.\n\nNothing applies when you open NightOwl. Machine changes require administrator privileges in the same Windows account. Demo mode never opens tools or writes settings or preferences. Hardware discovery is read-only.\nNo tweak adds VRAM or guarantees an FPS increase. Compare the same warmed-up game scene before and after changes.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Browse,
    Review,
    Info,
    Tools,
    Help,
    Message,
    Restore,
    Settings,
    FpsConsent,
}

#[derive(Debug)]
enum SettingAction {
    Read,
    AutomaticFps(bool),
    Autostart(bool),
    Background(bool),
    Animation(bool),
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
}

pub struct App {
    catalog: Vec<Tweak>,
    info: SystemInfo,
    category: usize,
    cursor: usize,
    selected: BTreeSet<&'static str>,
    page: Page,
    plan: Vec<PlanRow>,
    values: BTreeMap<&'static str, PlanRow>,
    message: String,
    hint: String,
    tool: usize,
    scroll: u16,
    query: String,
    searching: bool,
    paused: bool,
    tick: u64,
    demo: bool,
    admin: bool,
    preferences: Preferences,
    preferences_ready: bool,
    settings_busy: bool,
    settings_status: String,
    settings_notice: String,
    game: String,
}

impl App {
    pub fn new(catalog: Vec<Tweak>, info: SystemInfo, demo: bool, admin: bool) -> Self {
        let mut preferences = Preferences::default();
        if demo {
            preferences.background = false;
        }
        Self {
            catalog,
            info,
            category: 0,
            cursor: 0,
            selected: BTreeSet::new(),
            page: Page::Browse,
            plan: Vec::new(),
            values: BTreeMap::new(),
            message: String::new(),
            hint: String::new(),
            tool: 0,
            scroll: 0,
            query: String::new(),
            searching: false,
            paused: false,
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
        }
    }

    fn visible(&self) -> Vec<&Tweak> {
        let query = self.query.to_lowercase();
        self.catalog
            .iter()
            .filter(|item| {
                if query.is_empty() {
                    return item.category == Category::ALL[self.category];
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

    fn toggle(&mut self) {
        if let Some(id) = self.visible().get(self.cursor).map(|tweak| tweak.id) {
            if !self.selected.remove(id) {
                self.select(id);
            }
        }
    }

    fn preset(&mut self, index: usize) {
        let (name, ids) = PRESETS[index];
        self.selected.clear();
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
        self.hint = format!("{name}: selected only. Enter reviews; nothing applied.");
    }

    fn show(&mut self, page: Page) {
        self.page = page;
        self.cursor = 0;
        self.scroll = 0;
        self.searching = false;
    }

    fn notify(&mut self, message: impl Into<String>) {
        self.message = message.into();
        self.show(Page::Message);
    }

    fn effect(&mut self, action: Action) -> Action {
        if self.demo {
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
            self.settings_notice =
                "Preferences are unavailable. Reopen F to retry reading them.".into();
            Action::None
        } else {
            self.effect(Action::Settings(action))
        }
    }

    fn move_cursor(&mut self, down: bool) {
        let length = match self.page {
            Page::Browse => self.visible().len(),
            Page::Review => self.plan.len(),
            Page::Tools => system::GUIDES.len(),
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
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('q' | 'Q'))
        {
            return Action::Quit;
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
                KeyCode::Esc => self.show(Page::Browse),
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
                KeyCode::F(6) => {
                    return self.setting(SettingAction::Animation(!self.preferences.animation))
                }
                KeyCode::Enter => {
                    if resident::valid_game(&self.game) {
                        return self.setting(SettingAction::AddGame(self.game.clone()));
                    }
                    self.settings_notice = "Enter an exact executable name, e.g. game.exe, without a path or arguments.".into();
                }
                KeyCode::Backspace => {
                    self.game.pop();
                }
                KeyCode::Char(c)
                    if !c.is_control()
                        && self.game.encode_utf16().count() + c.len_utf16() <= 200
                        && !key
                            .modifiers
                            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    self.game.push(c);
                }
                KeyCode::PageDown => self.scroll = self.scroll.saturating_add(5),
                KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(5),
                KeyCode::Home => self.scroll = 0,
                KeyCode::End => self.scroll = u16::MAX,
                KeyCode::Down => self.move_cursor(true),
                KeyCode::Up => self.move_cursor(false),
                _ => {}
            }
            return Action::None;
        }
        match key.code {
            KeyCode::Char('q' | 'Q') => return Action::Quit,
            KeyCode::Char('p' | 'P') => self.paused = !self.paused,
            KeyCode::Esc => {
                if self.page == Page::FpsConsent {
                    self.show(Page::Settings);
                } else if self.page == Page::Browse && !self.query.is_empty() {
                    self.query.clear();
                    self.cursor = 0;
                    self.scroll = 0;
                } else {
                    self.show(Page::Browse);
                }
            }
            KeyCode::Char('?') => self.show(Page::Help),
            KeyCode::Char('i' | 'I') => self.show(Page::Info),
            KeyCode::Char('t' | 'T') => self.show(Page::Tools),
            KeyCode::Char('r' | 'R') => self.show(Page::Restore),
            KeyCode::Char('f' | 'F') => {
                self.show(Page::Settings);
                return self.setting(SettingAction::Read);
            }
            KeyCode::Char('/') if self.page == Page::Browse => {
                self.searching = true;
                self.scroll = 0;
            }
            KeyCode::Char('1'..='3') if self.page == Page::Browse => {
                if let KeyCode::Char(c) = key.code {
                    self.preset(c as usize - '1' as usize);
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
            KeyCode::Char(' ') if self.page == Page::Browse => self.toggle(),
            KeyCode::Enter if self.page == Page::Tools => {
                return self.effect(Action::OpenTool(self.tool))
            }
            KeyCode::Enter if self.page == Page::Browse => {
                if self.selected.is_empty() {
                    self.hint = "Choose a tweak with Space or a starter preset with 1/2/3.".into();
                } else {
                    return Action::Review;
                }
            }
            KeyCode::Enter if self.page == Page::FpsConsent => {
                return self.setting(SettingAction::AutomaticFps(true))
            }
            KeyCode::Char('a' | 'A') if self.page == Page::Review => {
                return self.effect(Action::Apply(key.modifiers.contains(KeyModifiers::SHIFT)))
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
        self.cursor = 0;
        self.scroll = 0;
    }

    fn footer(&self, width: u16) -> Vec<Line<'static>> {
        let exit = if self.preferences_ready && self.preferences.background {
            "Q exit to tray"
        } else {
            "Q exit"
        };
        let controls = match self.page {
            Page::Browse if self.searching => vec![
                "Type search",
                "Enter finish",
                "Esc clear",
                "Up/Down move",
                "Ctrl+Q exit",
            ],
            Page::Browse => vec![
                "Up/Down move",
                "Tab category",
                "Space select",
                "Enter review",
                "/ search",
                "1/2/3 presets",
                "PgUp/Dn details",
                "S source",
                "T tools",
                "I hardware",
                "F FPS/background",
                "P pause",
                "R restore",
                "? help",
                exit,
            ],
            Page::Review => vec![
                "Up/Down choose",
                "PgUp/Dn details",
                "A apply",
                "Shift+A advanced",
                "Esc return",
                exit,
            ],
            Page::Restore => vec!["Y restore originals", "PgUp/Dn scroll", "Esc cancel", exit],
            Page::Tools => vec![
                "Up/Down choose",
                "Enter open tool",
                "PgUp/Dn details",
                "Esc return",
                exit,
            ],
            Page::Settings => vec![
                "Type game.exe",
                "Enter add",
                "F3 auto FPS",
                "F4 autostart",
                "F5 background",
                "F6 animation",
                "PgUp/Dn scroll",
                "Esc return",
                "Ctrl+Q exit",
            ],
            Page::FpsConsent => vec!["Enter download + enable", "Esc cancel", exit],
            _ => vec![
                "Up/Down scroll",
                "PgUp/Dn scroll",
                "Home/End",
                "Esc return",
                "P pause",
                "? help",
                exit,
            ],
        };
        control_lines(&controls, width)
    }

    pub fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        frame.render_widget(
            Block::default().style(Style::default().bg(BACKGROUND).fg(FOREGROUND)),
            area,
        );
        if area.width < 56 || area.height < 20 {
            frame.render_widget(
                Paragraph::new(
                    "NightOwl\n\nResize this window\nMinimum: 56x20\n\nCtrl+Q exit / --list",
                )
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: true }),
                centered(area, area.width.saturating_sub(2), 8),
            );
            return;
        }
        let bounds = centered(area, area.width.min(160), area.height.min(56));
        let title = format!(" NightOwl {} ", env!("CARGO_PKG_VERSION"));
        let outer = panel(&title).title_alignment(Alignment::Center);
        let inner = outer.inner(bounds);
        frame.render_widget(outer, bounds);
        let footer = self.footer(inner.width);
        let hero_height = if inner.height >= 40 && inner.width >= 82 {
            18
        } else if inner.height >= 31 && inner.width >= 60 {
            11
        } else {
            0
        };
        let rows = Layout::vertical([
            Constraint::Length(hero_height),
            Constraint::Length(2),
            Constraint::Min(6),
            Constraint::Length(footer.len() as u16),
        ])
        .split(inner);
        if hero_height > 0 {
            self.hero(frame, rows[0]);
        }
        let status = if self.demo {
            "Demo / read-only"
        } else if self.admin {
            "Administrator"
        } else {
            "Standard user / * requires admin"
        };
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(format!("{} selected | {status}", self.selected.len())),
                Line::from(self.hint.clone()),
            ])
            .style(Style::default().fg(MUTED)),
            rows[1],
        );
        match self.page {
            Page::Browse => self.browse(frame, rows[2]),
            Page::Review => self.review(frame, rows[2]),
            Page::Info => self.info(frame, rows[2]),
            Page::Tools => self.tools(frame, rows[2]),
            Page::Help => scroll_text(frame, rows[2], "Keyboard shortcuts", HELP, &mut self.scroll),
            Page::Message => scroll_text(frame, rows[2], "Result", &self.message, &mut self.scroll),
            Page::Restore => scroll_text(frame, rows[2], "Restore saved changes", "NightOwl restores the exact values saved for this Windows user and PC.\n\nOnly settings attempted by NightOwl are eligible. An externally changed value is a conflict and is left alone. Completed restorations are not repeated.\n\nY restores saved originals. Esc returns without changes.", &mut self.scroll),
            Page::Settings => self.settings(frame, rows[2]),
            Page::FpsConsent => scroll_text(frame, rows[2], "Enable automatic FPS?", "Enabling automatic FPS downloads PresentMon from its official release on first use. This is a separate measurement dependency.\n\nNightOwl will watch recognized games and your exact executable names while the tray companion runs, then start FPS capture for a detected game. Capture may require administrator privileges and can add overhead.\n\nEnter downloads/prepares PresentMon, enables automatic FPS and starts background mode. The download runs in the background; you can continue using the terminal. Esc cancels without changing preferences.\n\nYou can disable capture with F3 and stop the companion with F5.", &mut self.scroll),
        }
        frame.render_widget(
            Paragraph::new(footer).style(Style::default().fg(ACCENT)),
            rows[3],
        );
    }

    fn hero(&self, frame: &mut Frame, area: Rect) {
        let phase = ((self.tick / 2) % 4) as usize;
        let rows = Layout::vertical([Constraint::Length(2), Constraint::Min(1)]).split(area);
        frame.render_widget(
            Paragraph::new("Windows tuning, on your terms")
                .alignment(Alignment::Center)
                .style(Style::default().fg(MUTED)),
            rows[0],
        );
        let art = if rows[1].height >= 16 && area.width >= 80 {
            OWL_WIDE[phase]
        } else {
            OWL_SMALL[phase]
        };
        frame.render_widget(Paragraph::new(art).alignment(Alignment::Center), rows[1]);
    }

    fn browse(&mut self, frame: &mut Frame, area: Rect) {
        let rows = Layout::vertical([Constraint::Length(2), Constraint::Min(4)]).split(area);
        let heading = if self.query.is_empty() && !self.searching {
            format!(
                "{} | Tab category | / search all",
                Category::ALL[self.category].label()
            )
        } else {
            format!(
                "Search all: {}{}",
                self.query,
                if self.searching { "_" } else { "" }
            )
        };
        frame.render_widget(
            Paragraph::new(heading)
                .wrap(Wrap { trim: true })
                .style(Style::default().fg(ACCENT)),
            rows[0],
        );
        let area = rows[1];
        let (list, details) = if area.width >= 100 {
            let columns = Layout::horizontal([
                Constraint::Length(24),
                Constraint::Percentage(38),
                Constraint::Min(30),
            ])
            .split(area);
            let categories = Category::ALL.iter().enumerate().map(|(index, category)| {
                ListItem::new(format!(
                    "{}{}",
                    if index == self.category { "> " } else { "  " },
                    category.label()
                ))
                .style(Style::default().fg(if index == self.category {
                    ACCENT
                } else {
                    MUTED
                }))
            });
            frame.render_widget(List::new(categories).block(panel("Categories")), columns[0]);
            (columns[1], columns[2])
        } else if area.width >= 84 {
            let columns =
                Layout::horizontal([Constraint::Percentage(48), Constraint::Percentage(52)])
                    .split(area);
            (columns[0], columns[1])
        } else {
            let rows =
                Layout::vertical([Constraint::Percentage(45), Constraint::Min(4)]).split(area);
            (rows[0], rows[1])
        };
        let visible = self.visible();
        let items: Vec<ListItem> = visible
            .iter()
            .map(|tweak| {
                let mark = if self.selected.contains(tweak.id) {
                    "[x]"
                } else {
                    "[ ]"
                };
                let label = format!(
                    "{mark} {}{}",
                    tweak.name,
                    if tweak.admin && !self.admin { " *" } else { "" }
                );
                ListItem::new(
                    wrap_words(&label, usize::from(list.width.saturating_sub(4))).join("\n"),
                )
            })
            .collect();
        let description = if let Some(tweak) = visible.get(self.cursor) {
            let values = self.values.get(tweak.id);
            details_text(tweak, values, self.demo)
        } else if !self.query.is_empty() {
            "No matching tweaks. / edits the search; Esc clears it.\n\nSearch includes every category, tweak ID, effect and target.".into()
        } else {
            "No reversible tweaks in this category. T opens Windows tools and guidance.\n\nFor storage, Windows chooses TRIM or defragmentation for the detected media. NightOwl leaves SSD maintenance enabled.".into()
        };
        let mut state = ListState::default().with_selected(if visible.is_empty() {
            None
        } else {
            Some(self.cursor.min(visible.len() - 1))
        });
        frame.render_stateful_widget(
            List::new(items)
                .block(panel("Choose tweaks"))
                .highlight_symbol("> ")
                .highlight_style(Style::default().bg(Color::Rgb(36, 38, 34)).fg(ACCENT)),
            list,
            &mut state,
        );
        scroll_text(frame, details, "Details", &description, &mut self.scroll);
    }

    fn review(&mut self, frame: &mut Frame, area: Rect) {
        let (list, details) = if area.width >= 84 {
            let columns =
                Layout::horizontal([Constraint::Percentage(40), Constraint::Percentage(60)])
                    .split(area);
            (columns[0], columns[1])
        } else {
            let rows =
                Layout::vertical([Constraint::Percentage(38), Constraint::Min(4)]).split(area);
            (rows[0], rows[1])
        };
        let items = self.plan.iter().map(|row| {
            ListItem::new(
                wrap_words(
                    &format!("{} / {}", row.tweak.name, plan_status(&row.status)),
                    usize::from(list.width.saturating_sub(4)),
                )
                .join("\n"),
            )
        });
        let mut state = ListState::default().with_selected(if self.plan.is_empty() {
            None
        } else {
            Some(self.cursor.min(self.plan.len() - 1))
        });
        frame.render_stateful_widget(
            List::new(items)
                .block(panel("Reviewed selection"))
                .highlight_symbol("> ")
                .highlight_style(Style::default().fg(ACCENT)),
            list,
            &mut state,
        );
        let ready = self
            .plan
            .iter()
            .filter(|row| row.status == PlanStatus::Change)
            .count();
        let mut text = self
            .plan
            .get(self.cursor)
            .map(|row| details_text(&row.tweak, Some(row), self.demo))
            .unwrap_or_else(|| "No reviewed selection.".into());
        text.push_str(&format!("\n\n{ready} changes ready. Unavailable and already-set entries are skipped.\nA saves authenticated originals, writes settings and verifies readback. Errors trigger recovery. Advanced selections require Shift+A.\n{}", self.message));
        scroll_text(
            frame,
            details,
            "Current and desired values",
            &text,
            &mut self.scroll,
        );
    }

    fn info(&mut self, frame: &mut Frame, area: Rect) {
        let mut lines = vec![self.info.os.clone(), self.info.cpu.clone()];
        lines.extend(self.info.gpu.iter().cloned());
        if let Some(ram) = self.info.memory_gib {
            lines.push(format!("Memory: {ram:.1} GiB detected"));
        }
        lines.extend(self.info.disks.iter().cloned());
        lines.extend(self.info.notes.iter().map(|note| format!("Note: {note}")));
        lines.push("\nHardware discovery is read-only and runs in a worker. Write support is checked separately for each setting; unavailable discovery is never a made-up measurement.".into());
        scroll_text(
            frame,
            area,
            "Detected hardware",
            &lines.join("\n"),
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
        frame.render_stateful_widget(
            List::new(system::GUIDES.iter().map(|(name, _)| {
                ListItem::new(
                    wrap_words(name, usize::from(list.width.saturating_sub(4))).join("\n"),
                )
            }))
            .block(panel("Windows tools"))
            .highlight_symbol("> ")
            .highlight_style(Style::default().fg(ACCENT)),
            list,
            &mut state,
        );
        let text = format!(
            "{}\n\n{}{}",
            system::GUIDES[self.tool].0,
            system::GUIDES[self.tool].1,
            if self.demo {
                "\n\nDemo: opening tools is disabled."
            } else {
                "\n\nEnter opens this Windows tool for your review."
            }
        );
        scroll_text(frame, details, "What opens", &text, &mut self.scroll);
    }

    fn settings(&mut self, frame: &mut Frame, area: Rect) {
        let rows = Layout::vertical([Constraint::Min(4), Constraint::Length(3)]).split(area);
        let p = &self.preferences;
        let state = |value| if value { "ON" } else { "OFF" };
        let flags = if self.preferences_ready {
            format!("F3 Automatic FPS: {}\nF4 Windows autostart: {}\nF5 Background tray: {}\nF6 Owl animation: {}", state(p.automatic_fps), state(p.autostart), state(p.background), state(p.animation))
        } else {
            "Persistent preferences unavailable in this session.".into()
        };
        let text = format!("{flags}\n\n{}\n{}\n{}\n\nF3 offers the official PresentMon download on first enable. Automatic FPS requires background mode. Disabling background also disables capture.\n\nExact executable names (case-insensitive):\n{}\n\nType the game's filename in the field below, e.g. game.exe. Enter adds it to the saved watch list; paths and arguments are rejected. Recognized games can also be detected by the companion.\n\nQ is text in this field. Ctrl+Q closes the terminal; an enabled companion keeps running in the tray.", self.settings_status, if self.settings_busy { "Working in background; the terminal remains usable." } else { "" }, self.settings_notice, if p.games.is_empty() { "No custom names saved.".into() } else { p.games.join("\n") });
        scroll_text(
            frame,
            rows[0],
            "FPS / background preferences",
            &text,
            &mut self.scroll,
        );
        let width = usize::from(rows[1].width.saturating_sub(4));
        let typed: String = self
            .game
            .chars()
            .rev()
            .take(width.saturating_sub(1))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        frame.render_widget(
            Paragraph::new(format!("{typed}_")).block(panel("Exact game.exe / Enter adds")),
            rows[1],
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
    format!("{}\nCurrent: {current}\nDesired: {after}{status}\n\n{} / {}\n\n{}\n\n{}\n\nTarget: {}\n\n{}{}Source: {}\nID: {}", tweak.name, tweak.category.label(), tweak.risk.label(), tweak.description, tweak.caution, target(&tweak.operation), if tweak.admin { "Requires administrator.\n" } else { "" }, if tweak.restart { "Restart the affected app / sign out / restart Windows as required.\n" } else { "" }, tweak.source, tweak.id)
}

fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for source in text.split('\n') {
        let mut line = String::new();
        for word in source.split_whitespace() {
            let mut chars = word.chars().peekable();
            if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            while chars.peek().is_some() {
                if line.chars().count() == width {
                    lines.push(std::mem::take(&mut line));
                }
                line.push(chars.next().unwrap());
            }
        }
        lines.push(line);
    }
    lines
}

fn control_lines(controls: &[&str], width: u16) -> Vec<Line<'static>> {
    let mut rows = Vec::new();
    let mut line = String::new();
    for control in controls {
        if !line.is_empty() && line.len() + 2 + control.len() > usize::from(width) {
            rows.push(Line::from(std::mem::take(&mut line)));
        }
        if !line.is_empty() {
            line.push_str("  ");
        }
        line.push_str(control);
    }
    if !line.is_empty() {
        rows.push(Line::from(line));
    }
    rows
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
            .scroll((*scroll, 0)),
        area,
    );
}

fn panel(title: &str) -> Block<'_> {
    Block::default()
        .borders(Borders::ALL)
        .border_set(border::Set {
            top_left: "+",
            top_right: "+",
            bottom_left: "+",
            bottom_right: "+",
            vertical_left: "|",
            vertical_right: "|",
            horizontal_top: "-",
            horizontal_bottom: "-",
        })
        .border_style(Style::default().fg(EDGE))
        .title(title)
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

fn update_settings(action: SettingAction) -> SettingsResult {
    let read_only = matches!(action, SettingAction::Read);
    let result = (|| -> Result<()> {
        match action {
            SettingAction::Read => {}
            SettingAction::AutomaticFps(enabled) => resident::set_automatic_fps(enabled)?,
            SettingAction::Autostart(enabled) => resident::set_autostart(enabled)?,
            SettingAction::Background(enabled) => resident::set_background(enabled)?,
            SettingAction::Animation(enabled) => {
                Preferences::update(|p| {
                    p.animation = enabled;
                    Ok(())
                })?;
            }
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
    if app.demo || app.page != Page::Browse {
        return;
    }
    let Some(tweak) = app.visible().get(app.cursor).copied().cloned() else {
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
        let _ = execute!(io::stdout(), LeaveAlternateScreen, crossterm::cursor::Show);
    }
}

pub fn run<B: Backend>(
    engine: Option<Engine<B>>,
    catalog: Vec<Tweak>,
    animation: bool,
) -> Result<()> {
    if !io::stdout().is_terminal() || !io::stdin().is_terminal() {
        anyhow::bail!("Use --preview or --list when the terminal is redirected");
    }
    enable_raw_mode()?;
    let guard = TerminalGuard;
    execute!(io::stdout(), EnterAlternateScreen, crossterm::cursor::Hide)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let demo = engine.is_none();
    let admin = engine
        .as_ref()
        .is_some_and(|engine| engine.backend().is_admin());
    let mut app = App::new(catalog, SystemInfo::pending(), demo, admin);
    app.paused = !animation;
    let (hardware_tx, hardware_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = hardware_tx.send(system::collect());
    });
    let (settings_tx, settings_rx) = mpsc::channel();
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
        if let Ok(info) = hardware_rx.try_recv() {
            app.info = info;
            dirty = true;
        }
        if let Ok(result) = settings_rx.try_recv() {
            app.settings_busy = false;
            app.settings_status = result.status;
            if let Some(error) = result.error {
                app.settings_notice = error;
            } else if !result.read_only {
                app.settings_notice = "Preferences saved and read back successfully.".into();
            }
            if let Some(preferences) = result.preferences {
                if !app.preferences_ready || preferences.animation != app.preferences.animation {
                    app.paused = !animation || !preferences.animation;
                }
                if preferences
                    .games
                    .iter()
                    .any(|game| game.eq_ignore_ascii_case(&app.game))
                {
                    app.game.clear();
                }
                app.preferences = preferences;
                app.preferences_ready = true;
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
        if !app.paused {
            app.tick = start.elapsed().as_millis() as u64 / 150;
        }
        if dirty || !app.paused {
            read_current(&mut app, engine.as_ref());
            terminal.draw(|frame| app.draw(frame))?;
            dirty = false;
        }
        if !event::poll(Duration::from_millis(if app.paused { 250 } else { 150 }))? {
            continue;
        }
        let Event::Key(key) = event::read()? else {
            dirty = true;
            continue;
        };
        dirty = true;
        match app.key(key) {
            Action::None => {}
            Action::Quit => break,
            Action::OpenTool(tool) => {
                if let Err(error) = system::open_guide(tool) {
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
                        app.message.clear();
                        app.show(Page::Review);
                    }
                    Err(error) => app.notify(format!("Review failed: {error:#}")),
                }
            }
            Action::Apply(confirmed) => {
                if let Some(engine) = &engine {
                    if !confirmed
                        && app.plan.iter().any(|row| {
                            row.status == PlanStatus::Change && row.tweak.risk == Risk::Advanced
                        })
                    {
                        app.message = "Advanced selections can disable Windows features. Press Shift+A after reviewing those trade-offs.".into();
                        app.hint =
                            "Advanced selection: Shift+A explicitly confirms. Esc cancels.".into();
                    } else {
                        let plan = app.plan.clone();
                        app.notify("Saving authenticated originals and applying the reviewed selection. Please wait...");
                        terminal.draw(|frame| app.draw(frame))?;
                        match engine.apply(&plan) {
                            Ok(count) => { app.selected.clear(); app.notify(format!("{count} settings applied and read back.\n\nRestart the affected app, sign out or restart Windows when required. Verify behavior and measure the same game scene.\n\nR restores the saved originals.")); }
                            Err(error) => app.notify(format!("Apply did not complete: {error:#}\n\nCheck recovery with R. A failed operation is not a successful tweak.")),
                        }
                        app.values.clear();
                    }
                }
            }
            Action::Restore => {
                if let Some(engine) = &engine {
                    app.notify("Restoring saved originals. Please wait...");
                    terminal.draw(|frame| app.draw(frame))?;
                    match engine.restore() { Ok(count) => app.notify(format!("{count} saved settings restored and verified.")), Err(error) => app.notify(format!("Recovery needs attention: {error:#}\n\nThe saved session is retained for retry. Conflicting external changes were not overwritten.")) }
                    app.values.clear();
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
