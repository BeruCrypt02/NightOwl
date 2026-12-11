use super::*;

impl App {
    pub(super) fn seed_recommendations(&mut self) {
        if self.scanning || self.recommendations_seeded {
            return;
        }
        let ids: Vec<_> = self
            .recommendations
            .items
            .iter()
            .map(|item| item.id)
            .collect();
        for id in ids {
            if !self
                .values
                .get(id)
                .is_some_and(|row| matches!(row.status, PlanStatus::Unavailable(_)))
            {
                self.select(id);
            }
        }
        self.recommendations_seeded = true;
        self.hint =
            "Suggestions selected for review. Your manual selections are kept. Nothing applied."
                .into();
    }

    pub(super) fn recommendation_details(&self, tweak: &Tweak) -> String {
        let reason = self
            .recommendations
            .items
            .iter()
            .find(|item| item.id == tweak.id)
            .map(|item| item.reason)
            .unwrap_or("");
        format!(
            "Why this suggestion\n{reason}\n\n{}\n\nObserved hardware\n{}\n\n{}",
            details_text(tweak, self.values.get(tweak.id), self.demo),
            self.recommendations.facts.join("\n"),
            self.recommendations.notes.join("\n\n")
        )
    }

    pub(super) fn recommended(&mut self, frame: &mut Frame, area: Rect) {
        if self.scanning {
            scroll_text(frame, area, "Recommended", "Reading installed hardware...\n\nSuggestions will appear when the inventory finishes. No settings are being changed.", &mut self.scroll);
            return;
        }
        let rows = Layout::vertical([Constraint::Length(3), Constraint::Min(1)]).split(area);
        let memory = self
            .recommendations
            .facts
            .iter()
            .find(|fact| fact.starts_with("Reported RAM:") || fact.starts_with("RAM:"))
            .map(String::as_str)
            .unwrap_or("RAM: unavailable or invalid");
        frame.render_widget(
            Paragraph::new(vec![
                Line::styled(
                    i18n::line(&format!(
                        "Recommended / {} suggestions / {} selected",
                        self.recommendations.items.len(),
                        self.selected.len()
                    )),
                    Style::default().fg(ACCENT),
                ),
                Line::from(i18n::line(memory)),
                Line::from(i18n::line(
                    "Uncheck anything. Details explains why. Review checks availability.",
                )),
            ])
            .alignment(text_alignment()),
            rows[0],
        );
        let (list, details) = if rows[1].width >= 88 && rows[1].height >= 8 {
            let columns =
                Layout::horizontal([Constraint::Percentage(42), Constraint::Percentage(58)])
                    .spacing(1)
                    .split(rows[1]);
            (columns[0], columns[1])
        } else {
            (rows[1], Rect::default())
        };
        let items: Vec<_> = self
            .recommendations
            .items
            .iter()
            .filter_map(|item| {
                let tweak = self.catalog.iter().find(|tweak| tweak.id == item.id)?;
                let check = if self.selected.contains(item.id) {
                    "[✓] "
                } else {
                    "[ ] "
                };
                let name = i18n::line(tweak.name);
                let spans = if i18n::rtl() {
                    vec![
                        Span::raw(name),
                        Span::styled(check, Style::default().fg(ACCENT)),
                    ]
                } else {
                    vec![
                        Span::styled(check, Style::default().fg(ACCENT)),
                        Span::raw(name),
                    ]
                };
                Some(ListItem::new(Line::from(spans).alignment(text_alignment())))
            })
            .collect();
        let mut state = ListState::default().with_selected(if items.is_empty() {
            None
        } else {
            Some(self.cursor.min(items.len() - 1))
        });
        let count = items.len();
        frame.render_stateful_widget(
            List::new(items)
                .block(panel("Suggested preferences"))
                .highlight_symbol("> ")
                .highlight_style(Style::default().fg(FOREGROUND).add_modifier(Modifier::BOLD)),
            list,
            &mut state,
        );
        self.list_targets(
            panel("").inner(list),
            state.offset(),
            count,
            Control::Recommendation,
        );
        if count == 0 {
            frame.render_widget(Paragraph::new(wrap_words("No supported suggestions are available. Explore Tweaks and review any manual choices.", panel("").inner(list).width as usize).join("\n")).alignment(text_alignment()), panel("").inner(list));
        }
        if !details.is_empty() {
            let text = self
                .focused_tweak()
                .map(|tweak| self.recommendation_details(tweak))
                .unwrap_or_else(|| self.recommendations.notes.join("\n\n"));
            scroll_text(
                frame,
                details,
                "Why and what changes",
                &text,
                &mut self.scroll,
            );
        }
    }
}
