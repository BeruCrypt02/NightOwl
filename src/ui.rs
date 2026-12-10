use crate::{
    engine::Engine,
    model::{Backend, Category, Operation, PlanRow, PlanStatus, Risk, Tweak},
    system::{self, SystemInfo},
};
use anyhow::Result;
use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::{CrosstermBackend, TestBackend},
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    symbols::border,
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap},
    Frame, Terminal,
};
use std::{
    collections::BTreeSet,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Browse,
    Review,
    Info,
    Tools,
    Help,
    Message,
    Restore,
}

pub struct App {
    catalog: Vec<Tweak>,
    info: SystemInfo,
    category: usize,
    cursor: usize,
    selected: BTreeSet<&'static str>,
    page: Page,
    plan: Vec<PlanRow>,
    message: String,
    tool: usize,
    paused: bool,
    tick: u64,
    demo: bool,
    admin: bool,
}

impl App {
    pub fn new(catalog: Vec<Tweak>, info: SystemInfo, demo: bool, admin: bool) -> Self {
        Self {
            catalog,
            info,
            category: 0,
            cursor: 0,
            selected: BTreeSet::new(),
            page: Page::Browse,
            plan: Vec::new(),
            message: String::new(),
            tool: 0,
            paused: false,
            tick: 0,
            demo,
            admin,
        }
    }

    fn visible(&self) -> Vec<&Tweak> {
        self.catalog
            .iter()
            .filter(|item| item.category == Category::ALL[self.category])
            .collect()
    }

    fn toggle(&mut self) {
        let visible = self.visible();
        if let Some(item) = visible.get(self.cursor) {
            let id = item.id;
            let power = matches!(item.operation, Operation::PowerPlan { .. });
            if !self.selected.remove(id) {
                if power {
                    for tweak in &self.catalog {
                        if matches!(tweak.operation, Operation::PowerPlan { .. }) {
                            self.selected.remove(tweak.id);
                        }
                    }
                }
                self.selected.insert(id);
            }
        }
    }

    fn notify(&mut self, message: impl Into<String>) {
        self.message = message.into();
        self.page = Page::Message;
    }

    pub fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        frame.render_widget(
            Block::default().style(Style::default().bg(BACKGROUND).fg(FOREGROUND)),
            area,
        );
        if area.width < 68 || area.height < 25 {
            let text = "NightOwl\n\nResize this window to at least 68 columns by 25 rows.\n\nQ exits. The --list command works without an interactive terminal.";
            frame.render_widget(
                Paragraph::new(text)
                    .alignment(Alignment::Center)
                    .wrap(Wrap { trim: true })
                    .style(Style::default().fg(FOREGROUND)),
                centered(area, area.width.saturating_sub(4), 10),
            );
            return;
        }
        let bounds = centered(
            area,
            area.width.saturating_sub(4).min(124),
            area.height.saturating_sub(2).min(45),
        );
        let outer = panel(" NightOwl ").title_alignment(Alignment::Center);
        let inner = outer.inner(bounds);
        frame.render_widget(outer, bounds);
        let compact = inner.height < 34;
        let hero_height = if compact { 8 } else { 18 };
        let rows = Layout::vertical([
            Constraint::Length(hero_height),
            Constraint::Length(2),
            Constraint::Min(8),
            Constraint::Length(2),
        ])
        .split(inner);
        self.hero(frame, rows[0], compact);
        let status = if self.demo {
            "Preview / Windows changes unavailable"
        } else if self.admin {
            "Administrator / machine settings available"
        } else {
            "Standard user / machine settings require Run as administrator"
        };
        let count = format!("{} choices selected   |   {}", self.selected.len(), status);
        frame.render_widget(
            Paragraph::new(count)
                .alignment(Alignment::Center)
                .style(Style::default().fg(MUTED)),
            rows[1],
        );
        match self.page {
            Page::Browse => self.browse(frame, rows[2]),
            Page::Review => self.review(frame, rows[2]),
            Page::Info => self.info(frame, rows[2]),
            Page::Tools => self.tools(frame, rows[2]),
            Page::Help => self.text(frame, rows[2], "Controls", "Arrow keys / J K: move     Left / Right / Tab: category\nSpace: select or deselect     Enter: review selection\nA: apply from review only     R: review restoration\nI: detected hardware     T: Windows tools     P: pause owl\nEsc: return     Q: exit\n\nEvery tweak has an effect, a trade-off and a source. Nothing applies when you open NightOwl. Administrative settings require an elevated console using the same Windows account. Restart/sign-out requirements appear per setting.\n\nNo tweak can add VRAM or guarantee a specific FPS increase. Use PresentMon and the same game scene to compare."),
            Page::Message => self.text(frame, rows[2], "Result", &self.message),
            Page::Restore => self.text(frame, rows[2], "Restore saved changes", "NightOwl will restore the exact values saved for this Windows user and PC.\n\nOnly settings attempted by NightOwl are eligible. An externally changed value is a conflict and is left alone. Completed restorations are not repeated.\n\nPress Y to restore, or Esc to return without changes."),
        }
        let footer = match self.page {
            Page::Browse => "Arrows navigate   Space select   Enter review   T tools   I hardware   P pause   ? help   Q exit",
            Page::Review => "A apply reviewed changes   Esc return   Q exit",
            Page::Restore => "Y restore originals   Esc cancel   Q exit",
            Page::Tools => "Arrows choose   Enter open Windows tool   Esc return   Q exit",
            _ => "Esc return   P pause owl   Q exit",
        };
        frame.render_widget(
            Paragraph::new(footer)
                .alignment(Alignment::Center)
                .style(Style::default().fg(ACCENT))
                .wrap(Wrap { trim: true }),
            rows[3],
        );
    }

    fn hero(&self, frame: &mut Frame, area: Rect, compact: bool) {
        let phase = ((self.tick / 2) % 4) as usize;
        if compact {
            let split =
                Layout::horizontal([Constraint::Percentage(45), Constraint::Percentage(55)])
                    .split(area);
            let art = OWL_SMALL[phase];
            frame.render_widget(
                Paragraph::new(art)
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(FOREGROUND)),
                split[0],
            );
            frame.render_widget(
                Paragraph::new(vec![
                    Line::from(""),
                    Line::from(Span::styled(
                        "N I G H T O W L",
                        Style::default().fg(FOREGROUND).add_modifier(Modifier::BOLD),
                    )),
                    Line::from("Windows tuning, on your terms"),
                    Line::from(""),
                    Line::from(Span::styled(&self.info.os, Style::default().fg(MUTED))),
                ])
                .alignment(Alignment::Center),
                split[1],
            );
        } else {
            let rows = Layout::vertical([Constraint::Length(2), Constraint::Min(10)]).split(area);
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(
                        "N I G H T O W L",
                        Style::default().fg(FOREGROUND).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        "   /   Windows tuning, on your terms",
                        Style::default().fg(MUTED),
                    ),
                ]))
                .alignment(Alignment::Center),
                rows[0],
            );
            let art = if area.width >= 84 {
                OWL_WIDE[phase]
            } else {
                OWL_SMALL[phase]
            };
            let lines: Vec<Line> = art
                .lines()
                .enumerate()
                .map(|(row, line)| {
                    let color = if row > 8 && row < 13 {
                        ACCENT
                    } else {
                        FOREGROUND
                    };
                    Line::from(Span::styled(line, Style::default().fg(color)))
                })
                .collect();
            frame.render_widget(Paragraph::new(lines).alignment(Alignment::Center), rows[1]);
        }
    }

    fn browse(&self, frame: &mut Frame, area: Rect) {
        let columns = Layout::horizontal([
            Constraint::Length(22),
            Constraint::Min(20),
            Constraint::Percentage(36),
        ])
        .split(area);
        let categories = Category::ALL.iter().enumerate().map(|(i, category)| {
            let color = if i == self.category { ACCENT } else { MUTED };
            let prefix = if i == self.category { "> " } else { "  " };
            ListItem::new(format!("{prefix}{}", category.label())).style(Style::default().fg(color))
        });
        frame.render_widget(List::new(categories).block(panel("Categories")), columns[0]);
        let visible = self.visible();
        let items: Vec<ListItem> = visible
            .iter()
            .map(|tweak| {
                let mark = if self.selected.contains(tweak.id) {
                    "[x]"
                } else {
                    "[ ]"
                };
                let suffix = if tweak.admin && !self.admin { " *" } else { "" };
                ListItem::new(format!("{mark} {}{suffix}", tweak.name))
            })
            .collect();
        let mut state = ListState::default().with_selected(if visible.is_empty() {
            None
        } else {
            Some(self.cursor)
        });
        frame.render_stateful_widget(
            List::new(items)
                .block(panel("Choose tweaks"))
                .highlight_style(Style::default().bg(Color::Rgb(36, 38, 34)).fg(FOREGROUND))
                .highlight_symbol("> "),
            columns[1],
            &mut state,
        );
        if let Some(tweak) = visible.get(self.cursor) {
            let mut lines = vec![
                Line::from(Span::styled(tweak.name, Style::default().fg(ACCENT))),
                Line::from(""),
                Line::from(tweak.description),
                Line::from(""),
                Line::from(Span::styled(
                    tweak.risk.label(),
                    Style::default().fg(ACCENT),
                )),
                Line::from(tweak.caution),
                Line::from(""),
            ];
            if tweak.admin {
                lines.push(Line::from("* Requires administrator"));
            }
            if tweak.restart {
                lines.push(Line::from("Restart / sign out / restart app"));
            }
            lines.push(Line::from("S shows the source URL"));
            frame.render_widget(
                Paragraph::new(lines)
                    .block(panel("Before you choose"))
                    .wrap(Wrap { trim: true }),
                columns[2],
            );
        } else {
            let text = "Use T for storage tools: Disk Cleanup and Optimize Drives. Windows chooses TRIM or defragmentation for the detected media.\n\nThere is no generic reversible registry switch that makes an SSD faster. NightOwl leaves SSD maintenance enabled.";
            frame.render_widget(
                Paragraph::new(text)
                    .block(panel("Windows storage tools"))
                    .wrap(Wrap { trim: true }),
                columns[1],
            );
        }
    }

    fn review(&self, frame: &mut Frame, area: Rect) {
        let rows = Layout::vertical([Constraint::Min(5), Constraint::Length(4)]).split(area);
        let items = self.plan.iter().map(|row| {
            let status = match &row.status {
                PlanStatus::Change => "Ready".to_owned(),
                PlanStatus::AlreadySet => "Already set".to_owned(),
                PlanStatus::Unavailable(reason) => format!("Unavailable: {reason}"),
            };
            ListItem::new(format!("{}  /  {status}", row.tweak.name))
        });
        let mut state = ListState::default().with_selected(if self.plan.is_empty() {
            None
        } else {
            Some(self.cursor.min(self.plan.len() - 1))
        });
        frame.render_stateful_widget(
            List::new(items)
                .block(panel("Reviewed selection"))
                .highlight_style(Style::default().fg(ACCENT)),
            rows[0],
            &mut state,
        );
        let count = self
            .plan
            .iter()
            .filter(|row| row.status == PlanStatus::Change)
            .count();
        frame.render_widget(Paragraph::new(format!("{count} changes ready. Unavailable and already-set entries are skipped.\nA saves authenticated originals, writes each setting, then verifies it. Errors trigger recovery.\nAdvanced options can disable features. Esc returns without changing anything.")).style(Style::default().fg(MUTED)).wrap(Wrap { trim: true }), rows[1]);
    }

    fn info(&self, frame: &mut Frame, area: Rect) {
        let mut lines = vec![self.info.os.clone(), self.info.cpu.clone()];
        lines.extend(self.info.gpu.iter().cloned());
        if let Some(ram) = self.info.memory_gib {
            lines.push(format!("Memory: {ram:.1} GiB detected"));
        }
        lines.extend(self.info.disks.iter().cloned());
        lines.extend(
            self.info
                .notes
                .iter()
                .map(|note| format!("Unavailable: {note}")),
        );
        lines.push(String::new());
        lines.push(
            "Write support is checked per setting. Missing components are not a successful tweak."
                .into(),
        );
        self.text(frame, area, "Detected hardware", &lines.join("\n"));
    }

    fn tools(&self, frame: &mut Frame, area: Rect) {
        let columns = Layout::horizontal([Constraint::Percentage(48), Constraint::Percentage(52)])
            .split(area);
        let mut state = ListState::default().with_selected(Some(self.tool));
        frame.render_stateful_widget(
            List::new(system::GUIDES.iter().map(|(name, _)| ListItem::new(*name)))
                .block(panel("Windows tools and measurement"))
                .highlight_symbol("> ")
                .highlight_style(Style::default().fg(ACCENT)),
            columns[0],
            &mut state,
        );
        self.text(frame, columns[1], "What opens", system::GUIDES[self.tool].1);
    }

    fn text(&self, frame: &mut Frame, area: Rect, title: &str, text: &str) {
        frame.render_widget(
            Paragraph::new(text)
                .block(panel(title))
                .wrap(Wrap { trim: true }),
            area,
        );
    }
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
    let mut app = App::new(
        catalog,
        if demo {
            SystemInfo::preview()
        } else {
            SystemInfo::pending()
        },
        demo,
        admin,
    );
    app.paused = !animation;
    let (sender, receiver) = mpsc::channel();
    if !demo {
        std::thread::spawn(move || {
            let _ = sender.send(system::collect());
        });
    }
    let start = Instant::now();
    let mut dirty = true;
    loop {
        if let Ok(info) = receiver.try_recv() {
            app.info = info;
            dirty = true;
        }
        if !app.paused {
            app.tick = start.elapsed().as_millis() as u64 / 150;
        }
        if dirty || !app.paused {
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
        if key.kind == KeyEventKind::Release {
            continue;
        }
        dirty = true;
        match key.code {
            KeyCode::Char('q' | 'Q') => break,
            KeyCode::Char('p' | 'P') => app.paused = !app.paused,
            KeyCode::Esc => {
                app.page = Page::Browse;
                app.cursor = 0;
            }
            KeyCode::Char('?') => app.page = Page::Help,
            KeyCode::Char('i' | 'I') => app.page = Page::Info,
            KeyCode::Char('t' | 'T') => app.page = Page::Tools,
            KeyCode::Char('r' | 'R') => app.page = Page::Restore,
            KeyCode::Char('s' | 'S') if app.page == Page::Browse => {
                if let Some(tweak) = app.visible().get(app.cursor) {
                    app.notify(format!(
                        "{}\n\n{}\n\n{}",
                        tweak.name, tweak.source, tweak.caution
                    ));
                }
            }
            KeyCode::Right | KeyCode::Tab if app.page == Page::Browse => {
                app.category = (app.category + 1) % Category::ALL.len();
                app.cursor = 0;
            }
            KeyCode::Left | KeyCode::BackTab if app.page == Page::Browse => {
                app.category = (app.category + Category::ALL.len() - 1) % Category::ALL.len();
                app.cursor = 0;
            }
            KeyCode::Down | KeyCode::Char('j') => match app.page {
                Page::Browse => {
                    app.cursor = (app.cursor + 1).min(app.visible().len().saturating_sub(1))
                }
                Page::Review => app.cursor = (app.cursor + 1).min(app.plan.len().saturating_sub(1)),
                Page::Tools => app.tool = (app.tool + 1).min(system::GUIDES.len() - 1),
                _ => {}
            },
            KeyCode::Up | KeyCode::Char('k') => match app.page {
                Page::Tools => app.tool = app.tool.saturating_sub(1),
                _ => app.cursor = app.cursor.saturating_sub(1),
            },
            KeyCode::Char(' ') if app.page == Page::Browse => app.toggle(),
            KeyCode::Enter if app.page == Page::Tools => {
                if let Err(error) = system::open_guide(app.tool) {
                    app.notify(error.to_string());
                }
            }
            KeyCode::Enter if app.page == Page::Browse => {
                if app.selected.is_empty() {
                    app.notify("Choose at least one tweak with Space before reviewing.");
                } else if let Some(engine) = &engine {
                    let ids: Vec<&str> = app.selected.iter().copied().collect();
                    match engine.plan(&ids) {
                        Ok(plan) => {
                            app.plan = plan;
                            app.cursor = 0;
                            app.page = Page::Review;
                        }
                        Err(error) => app.notify(format!("Review failed: {error:#}")),
                    }
                } else {
                    app.notify("This interface preview cannot change Windows. The Windows release checks each selected setting on your PC.");
                }
            }
            KeyCode::Char('a' | 'A') if app.page == Page::Review => {
                if let Some(engine) = &engine {
                    let advanced = app.plan.iter().any(|row| {
                        row.status == PlanStatus::Change && row.tweak.risk == Risk::Advanced
                    });
                    if advanced && key.modifiers != event::KeyModifiers::SHIFT {
                        app.notify("Advanced selections disable Windows features. Review them again and press Shift+A to confirm those trade-offs.");
                    } else {
                        let plan = app.plan.clone();
                        app.notify("Saving authenticated originals and applying the reviewed selection. Please wait...");
                        terminal.draw(|frame| app.draw(frame))?;
                        match engine.apply(&plan) {
                            Ok(count) => { app.selected.clear(); app.notify(format!("{count} settings applied and read back.\n\nRestart the affected app, sign out or restart Windows when the selected options require it. Verify functional behavior and measure the same game scene.\n\nR restores the saved originals.")); }
                            Err(error) => app.notify(format!("Apply did not complete: {error:#}\n\nCheck recovery status with R. A failed operation is not a successful tweak.")),
                        }
                    }
                }
            }
            KeyCode::Char('y' | 'Y') if app.page == Page::Restore => {
                if let Some(engine) = &engine {
                    app.notify("Restoring saved originals. Please wait...");
                    terminal.draw(|frame| app.draw(frame))?;
                    match engine.restore() { Ok(count) => app.notify(format!("{count} saved settings restored and verified.")), Err(error) => app.notify(format!("Recovery needs attention: {error:#}\n\nThe saved session is retained for retry. Conflicting external changes were not overwritten.")) }
                } else {
                    app.notify("Preview mode has no saved Windows session.");
                }
            }
            _ => {}
        }
    }
    terminal.show_cursor()?;
    drop(terminal);
    drop(guard);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_is_centered_and_clamped() {
        assert_eq!(
            centered(Rect::new(0, 0, 160, 60), 120, 40),
            Rect::new(20, 10, 120, 40)
        );
        assert_eq!(
            centered(Rect::new(0, 0, 40, 10), 120, 40),
            Rect::new(0, 0, 40, 10)
        );
    }

    #[test]
    fn frames_are_ascii_and_owl_actually_moves() {
        let first = preview(132, 48, 0).unwrap();
        let next = preview(132, 48, 2).unwrap();
        assert!(first.is_ascii());
        assert!(next.is_ascii());
        assert_ne!(first, next);
        assert!(first.contains("NightOwl") && first.contains("Categories"));
        assert!(!first.contains("i5-3470") && !first.contains("Target:"));
    }

    #[test]
    fn small_terminal_has_actionable_message_without_panicking() {
        assert!(preview(50, 12, 0).unwrap().contains("Resize this window"));
        assert!(preview(80, 30, 0).unwrap().contains("Choose tweaks"));
    }

    #[test]
    fn selecting_a_power_plan_clears_the_other_selection() {
        let mut app = App::new(crate::catalog::all(), SystemInfo::preview(), true, false);
        app.category = 2;
        app.toggle();
        app.cursor = 1;
        app.toggle();
        assert_eq!(app.selected.len(), 1);
        assert!(app.selected.contains("power-balanced"));
    }
}
