use super::*;
use crate::system::HardwareSection;

pub(super) struct HardwareView {
    cards: Vec<HardwareSection>,
    selected: usize,
    top_row: usize,
    columns: usize,
    rows_visible: usize,
    summary_width: u16,
    summaries: Vec<Vec<String>>,
    detail_key: Option<(usize, u16)>,
    pub(super) detail_lines: Vec<String>,
}

impl HardwareView {
    pub(super) fn invalidate_language(&mut self) {
        self.summary_width = 0;
        self.detail_key = None;
    }
    pub(super) fn new(info: SystemInfo) -> Self {
        let mut cards = info.sections;
        if cards.is_empty() {
            let available = |values: Vec<String>| {
                if values.is_empty() {
                    vec!["No readable data reported yet.".into()]
                } else {
                    values
                }
            };
            cards = vec![
                HardwareSection {
                    name: "Operating system".into(),
                    entries: available(vec![info.os]),
                },
                HardwareSection {
                    name: "CPU".into(),
                    entries: available(if info.cpu.is_empty() {
                        vec![]
                    } else {
                        vec![info.cpu]
                    }),
                },
                HardwareSection {
                    name: "Graphics".into(),
                    entries: available(info.gpu),
                },
                HardwareSection {
                    name: "Memory".into(),
                    entries: vec![info
                        .memory_gib
                        .map(|value| format!("{value:.1} GiB detected"))
                        .unwrap_or_else(|| "Memory capacity unavailable.".into())],
                },
                HardwareSection {
                    name: "Disks".into(),
                    entries: available(info.disks),
                },
            ];
        }
        if !info.notes.is_empty() {
            cards.push(HardwareSection {
                name: "Collection notes".into(),
                entries: info.notes,
            });
        }
        Self {
            cards,
            selected: 0,
            top_row: 0,
            columns: 1,
            rows_visible: 1,
            summary_width: 0,
            summaries: Vec::new(),
            detail_key: None,
            detail_lines: Vec::new(),
        }
    }

    fn select(&mut self, index: usize) {
        self.selected = index.min(self.cards.len().saturating_sub(1));
        let row = self.selected / self.columns;
        if row < self.top_row {
            self.top_row = row;
        } else if row >= self.top_row + self.rows_visible {
            self.top_row = row + 1 - self.rows_visible;
        }
    }

    fn step(&mut self, delta: isize) {
        self.select(self.selected.saturating_add_signed(delta));
    }
}

impl App {
    pub(super) fn replace_info(&mut self, info: SystemInfo) {
        self.recommendations = recommend::build(&info, &self.catalog, self.admin);
        let previous = self.hardware.cards[self.hardware.selected].name.clone();
        let mut hardware = HardwareView::new(info);
        if let Some(index) = hardware.cards.iter().position(|card| card.name == previous) {
            hardware.selected = index;
        } else if self.page == Page::HardwareDetails {
            self.show(Page::Info);
        }
        self.hardware = hardware;
        if self.page == Page::HardwareDetails {
            self.scroll = 0;
        }
    }

    pub(super) fn hardware_key(&mut self, code: KeyCode) -> Option<Action> {
        if self.page != Page::Info {
            return None;
        }
        let columns = self.hardware.columns as isize;
        let view = (self.hardware.columns * self.hardware.rows_visible) as isize;
        match code {
            KeyCode::Down | KeyCode::Char('j') => self.hardware.step(columns),
            KeyCode::Up | KeyCode::Char('k') => self.hardware.step(-columns),
            KeyCode::Right => self.hardware.step(1),
            KeyCode::Left => self.hardware.step(-1),
            KeyCode::PageDown => self.hardware.step(view),
            KeyCode::PageUp => self.hardware.step(-view),
            KeyCode::Home => self.hardware.select(0),
            KeyCode::End => self.hardware.select(usize::MAX),
            KeyCode::Enter => self.show(Page::HardwareDetails),
            _ => return None,
        }
        Some(Action::None)
    }

    pub(super) fn hardware_control(&mut self, control: Control) {
        match control {
            Control::HardwareCard(index) => {
                self.hardware.select(index);
                self.show(Page::HardwareDetails);
            }
            Control::OpenHardware => self.show(Page::HardwareDetails),
            _ => {}
        }
    }

    pub(super) fn hardware_wheel(&mut self, down: bool) {
        let hardware = &mut self.hardware;
        let maximum = hardware
            .cards
            .len()
            .div_ceil(hardware.columns)
            .saturating_sub(hardware.rows_visible);
        hardware.top_row = if down {
            hardware.top_row.saturating_add(1).min(maximum)
        } else {
            hardware.top_row.saturating_sub(1)
        };
        let first = hardware.top_row * hardware.columns;
        let last = ((hardware.top_row + hardware.rows_visible) * hardware.columns)
            .min(hardware.cards.len())
            - 1;
        hardware.selected = hardware.selected.clamp(first, last);
    }

    pub(super) fn info(&mut self, frame: &mut Frame, area: Rect) {
        let header = Rect::new(area.x, area.y, area.width, 2.min(area.height));
        let grid = Rect::new(
            area.x,
            header.bottom(),
            area.width,
            area.height.saturating_sub(header.height),
        );
        let hardware = &mut self.hardware;
        hardware.columns = if area.width >= 84 { 2 } else { 1 };
        let total_rows = hardware.cards.len().div_ceil(hardware.columns).max(1);
        let card_height = grid.height.min(7);
        let stride = card_height + 1;
        hardware.rows_visible = ((grid.height + 1) / stride).max(1) as usize;
        hardware.top_row = hardware
            .top_row
            .min(total_rows.saturating_sub(hardware.rows_visible));
        hardware.select(hardware.selected);
        let status = if self.scanning {
            "Refreshing..."
        } else {
            "Read-only"
        };
        let range = if total_rows > hardware.rows_visible {
            format!(
                " / {}-{} shown",
                hardware.top_row * hardware.columns + 1,
                ((hardware.top_row + hardware.rows_visible) * hardware.columns)
                    .min(hardware.cards.len())
            )
        } else {
            String::new()
        };
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(vec![
                    Span::styled(
                        i18n::line("Hardware"),
                        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        i18n::line(&format!(
                            "  {} sections / {status}{range}",
                            hardware.cards.len()
                        )),
                        Style::default().fg(MUTED),
                    ),
                ]),
                Line::styled(
                    i18n::line("Click a card for details / Scroll to explore"),
                    Style::default().fg(MUTED),
                ),
            ]),
            header,
        );
        let gap = if hardware.columns == 2 { 2 } else { 0 };
        let width = (grid.width - gap) / hardware.columns as u16;
        let summary_width = width.saturating_sub(4);
        if hardware.summary_width != summary_width {
            hardware.summaries = hardware
                .cards
                .iter()
                .map(|card| {
                    card.entries
                        .iter()
                        .take(2)
                        .flat_map(|entry| wrap_words(entry, usize::from(summary_width)))
                        .take(3)
                        .collect()
                })
                .collect();
            hardware.summary_width = summary_width;
        }
        for (index, card) in hardware.cards.iter().enumerate() {
            let row = index / hardware.columns;
            if row < hardware.top_row || row >= hardware.top_row + hardware.rows_visible {
                continue;
            }
            let column = index % hardware.columns;
            let rect = Rect::new(
                grid.x + column as u16 * (width + gap),
                grid.y + (row - hardware.top_row) as u16 * stride,
                width,
                card_height,
            );
            let selected = index == hardware.selected;
            let color = if selected { ACCENT } else { FOREGROUND };
            let block =
                panel("").border_style(Style::default().fg(if selected { ACCENT } else { EDGE }));
            let inner = block.inner(rect);
            frame.render_widget(block, rect);
            let content = Rect::new(inner.x + 1, inner.y, summary_width, inner.height);
            if !content.is_empty() {
                frame.render_widget(
                    Paragraph::new(i18n::line(&card.name))
                        .alignment(text_alignment())
                        .style(Style::default().fg(color).add_modifier(Modifier::BOLD)),
                    Rect::new(content.x, content.y, content.width, 1),
                );
                let body = content.height.saturating_sub(2);
                let lines: Vec<_> = hardware.summaries[index]
                    .iter()
                    .take(usize::from(body))
                    .enumerate()
                    .map(|(row, line)| {
                        Line::styled(
                            line.as_str(),
                            Style::default().fg(if row == 0 { FOREGROUND } else { MUTED }),
                        )
                    })
                    .collect();
                frame.render_widget(
                    Paragraph::new(lines).alignment(text_alignment()),
                    Rect::new(content.x, content.y + 1, content.width, body),
                );
                if content.height >= 2 {
                    frame.render_widget(
                        Paragraph::new(i18n::line(&format!(
                            "{} readings / Open details →",
                            card.entries.len()
                        )))
                        .alignment(text_alignment())
                        .style(Style::default().fg(if selected { ACCENT } else { MUTED })),
                        Rect::new(content.x, content.bottom() - 1, content.width, 1),
                    );
                }
            }
            self.hits.push((rect, Control::HardwareCard(index)));
        }
    }

    pub(super) fn hardware_details(&mut self, frame: &mut Frame, area: Rect) {
        let inner = panel("").inner(area);
        let hardware = &mut self.hardware;
        let card = &hardware.cards[hardware.selected];
        let key = (hardware.selected, inner.width);
        if hardware.detail_key != Some(key) {
            hardware.detail_lines = card
                .entries
                .iter()
                .flat_map(|entry| wrap_words(entry, usize::from(inner.width)))
                .collect();
            hardware.detail_key = Some(key);
        }
        let maximum = hardware
            .detail_lines
            .len()
            .saturating_sub(usize::from(inner.height))
            .min(usize::from(u16::MAX)) as u16;
        self.scroll = self.scroll.min(maximum);
        frame.render_widget(
            panel(&format!(
                " {} [{}/{}] ",
                card.name,
                self.scroll + 1,
                maximum + 1
            )),
            area,
        );
        let lines: Vec<Line> = hardware
            .detail_lines
            .iter()
            .skip(usize::from(self.scroll))
            .take(usize::from(inner.height))
            .map(|line| Line::from(line.as_str()))
            .collect();
        frame.render_widget(Paragraph::new(lines).alignment(text_alignment()), inner);
    }
}
