use super::*;

pub(super) struct OperationView {
    title: &'static str,
    rows: Vec<PlanRow>,
    phases: BTreeMap<&'static str, OperationPhase>,
    current: Option<OperationEvent>,
    outcome: Option<std::result::Result<usize, String>>,
    pub(super) scroll: u16,
}

impl App {
    pub(super) fn request_exit(&mut self) -> Action {
        if self.operation_busy || self.settings_busy || self.update_installing {
            self.hint = "Wait for the current operation to finish before exiting.".into();
        } else {
            self.exit_prompt = true;
            self.exit_selected = false;
        }
        Action::None
    }

    pub(super) fn begin_operation(&mut self, title: &'static str, rows: &[PlanRow]) {
        self.operation_busy = true;
        self.status_error = false;
        self.operation_failed = false;
        self.exit_prompt = false;
        self.operation = Some(OperationView {
            title,
            rows: rows.to_vec(),
            phases: BTreeMap::new(),
            current: None,
            outcome: None,
            scroll: 0,
        });
    }

    pub(super) fn operation_event(&mut self, event: OperationEvent) {
        let Some(view) = self.operation.as_mut() else {
            return;
        };
        if !view.rows.iter().any(|row| row.tweak.id == event.id) {
            if let Some(tweak) = self.catalog.iter().find(|tweak| tweak.id == event.id) {
                view.rows.push(PlanRow {
                    tweak: tweak.clone(),
                    before: None,
                    after: None,
                    status: PlanStatus::Change,
                });
            }
        }
        view.phases.insert(event.id, event.phase);
        view.current = Some(event);
        view.scroll = 0;
    }

    pub(super) fn finish_operation(&mut self, result: std::result::Result<usize, String>) {
        self.operation_busy = false;
        self.status_error = result.is_err();
        self.operation_failed = result.is_err();
        let title = self.operation.as_ref().map(|view| view.title).unwrap_or("");
        self.hint = if self.status_error {
            "Operation failed. Check the result and Undo last before continuing."
        } else if result == Ok(0) {
            if title.starts_with("Restoring") {
                "Nothing to restore. No settings were changed."
            } else {
                "No settings needed changes."
            }
        } else {
            "Operation complete. Values read back and recovery data saved."
        }
        .into();
        self.message = match &result {
            Ok(0) if title.starts_with("Restoring") => "Nothing to restore. No settings were changed.".into(),
            Ok(0) => "No settings needed changes.".into(),
            Ok(count) if title.starts_with("Applying") => format!("{count} settings changed and verified by readback.\n\nRestart affected apps or Windows when required. Saved originals are available in Backups / Undo last."),
            Ok(count) => format!("{count} settings restored and verified by readback.\n\nRestart affected apps or Windows when required."),
            Err(error) => format!("Operation failed: {error}\n\nCheck Backups / Undo last before another operation. Your recovery data is retained."),
        };
        self.show(Page::Message);
        if let Some(view) = self.operation.as_mut() {
            view.outcome = Some(result);
            view.scroll = 0;
        }
    }

    pub(super) fn indicator(&self) -> (&'static str, Color) {
        if self.operation_busy || self.settings_busy || self.scanning {
            ("Working", ACCENT)
        } else if self.status_error || self.operation_failed {
            ("Failed", WARNING)
        } else if self
            .operation
            .as_ref()
            .is_some_and(|view| matches!(view.outcome, Some(Ok(_))))
        {
            if self
                .operation
                .as_ref()
                .is_some_and(|view| matches!(view.outcome, Some(Ok(0))))
            {
                ("No changes", MUTED)
            } else {
                ("Verified", SUCCESS)
            }
        } else if self.demo {
            ("Preview", MUTED)
        } else {
            ("Ready", SUCCESS)
        }
    }

    pub(super) fn modal_key(&mut self, key: KeyEvent) -> Option<Action> {
        if self.exit_prompt {
            match key.code {
                KeyCode::Left | KeyCode::Right | KeyCode::Tab | KeyCode::BackTab => {
                    self.exit_selected = !self.exit_selected;
                }
                KeyCode::Esc | KeyCode::Char('n' | 'N') => self.exit_prompt = false,
                KeyCode::Enter if self.exit_selected => return Some(Action::Quit),
                KeyCode::Enter => self.exit_prompt = false,
                _ => {}
            }
            return Some(Action::None);
        }
        if let Some(view) = self.operation.as_mut() {
            match key.code {
                KeyCode::Char('r' | 'R')
                    if !self.operation_busy && matches!(view.outcome, Some(Err(_))) =>
                {
                    self.operation = None;
                    self.show(Page::Restore);
                }
                KeyCode::Esc | KeyCode::Enter if !self.operation_busy => self.operation = None,
                KeyCode::Down | KeyCode::PageDown => view.scroll = view.scroll.saturating_add(3),
                KeyCode::Up | KeyCode::PageUp => view.scroll = view.scroll.saturating_sub(3),
                KeyCode::Home => view.scroll = 0,
                KeyCode::End => view.scroll = u16::MAX,
                _ => {}
            }
            return Some(Action::None);
        }
        None
    }

    pub(super) fn draw_modal(&mut self, frame: &mut Frame) {
        if !self.exit_prompt && self.operation.is_none() {
            return;
        }
        self.hits.clear();
        let bounds = frame.area();
        for y in bounds.y..bounds.bottom() {
            for x in bounds.x..bounds.right() {
                frame.buffer_mut()[(x, y)].set_fg(EDGE);
            }
        }
        if self.exit_prompt {
            let area = centered(bounds, 64, 12);
            frame.render_widget(Clear, area);
            let block = panel(" Exit NightOwl? ")
                .style(Style::default().bg(BACKGROUND).fg(FOREGROUND))
                .border_style(Style::default().fg(ACCENT));
            let inner = block.inner(area);
            frame.render_widget(block, area);
            let rows = Layout::vertical([Constraint::Min(1), Constraint::Length(3)]).split(inner);
            let message = if self.demo {
                "Are you sure you want to exit NightOwl?\n\nPreview does not apply Windows changes or create recovery files."
            } else if self.preferences_ready && self.preferences.background {
                "Are you sure you want to close NightOwl?\n\nApplied settings stay in place. The tray companion will keep running."
            } else {
                "Are you sure you want to exit NightOwl?\n\nApplied settings stay in place. Your saved recovery data is kept."
            };
            frame.render_widget(
                Paragraph::new(
                    vec![
                        Line::styled(
                            "⚠  Confirm exit",
                            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                        ),
                        Line::from(""),
                    ]
                    .into_iter()
                    .chain(
                        wrap_words(message, usize::from(inner.width))
                            .into_iter()
                            .map(Line::from),
                    )
                    .collect::<Vec<_>>(),
                )
                .alignment(Alignment::Left),
                rows[0],
            );
            self.buttons(
                frame,
                rows[1],
                &[
                    ("Stay".into(), Control::Stay),
                    ("Exit".into(), Control::ConfirmExit),
                ],
            );
            return;
        }
        let view = self.operation.as_mut().unwrap();
        let area = centered(bounds, 104, bounds.height.saturating_sub(4).min(28));
        frame.render_widget(Clear, area);
        let (label, color) = match &view.outcome {
            Some(Ok(0)) => ("No changes needed", MUTED),
            Some(Ok(_)) => ("Operation complete", SUCCESS),
            Some(Err(_)) => ("Operation failed", WARNING),
            None => (view.title, ACCENT),
        };
        let title = format!(" ● {label} ");
        let block = panel(&title)
            .style(Style::default().bg(BACKGROUND).fg(FOREGROUND))
            .border_style(Style::default().fg(color));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let rows = Layout::vertical([Constraint::Min(1), Constraint::Length(3)]).split(inner);
        let width = usize::from(rows[0].width.saturating_sub(2));
        let mut lines = Vec::new();
        let mut add = |text: String, color: Color| {
            lines.extend(
                wrap_words(&text, width)
                    .into_iter()
                    .map(|line| Line::styled(line, Style::default().fg(color))),
            );
        };
        match &view.outcome {
            Some(Ok(count)) => {
                if *count == 0 {
                    add(
                        if view.title.starts_with("Restoring") {
                            "Nothing to restore. No settings were changed."
                        } else {
                            "No settings needed changes."
                        }
                        .into(),
                        MUTED,
                    );
                } else if view.title.starts_with("Applying") {
                    add(
                        format!("✓ {count} settings changed and verified by readback."),
                        SUCCESS,
                    );
                    add("Restart affected apps or Windows when required. Saved originals are available in Backups / Undo last.".into(), MUTED);
                } else {
                    add(
                        format!("✓ {count} settings restored and verified by readback."),
                        SUCCESS,
                    );
                    add(
                        "Restart affected apps or Windows when required.".into(),
                        MUTED,
                    );
                }
            }
            Some(Err(error)) => {
                add(format!("⚠ {error}"), WARNING);
                add("Use Backups / Undo last to check recovery. A failed operation is not a successful tweak.".into(), MUTED);
            }
            None => {
                if let Some(event) = &view.current {
                    let state = phase_label(event.phase);
                    add(
                        format!("{state} / {} of {} verified", event.completed, event.total),
                        ACCENT,
                    );
                } else {
                    add(
                        "Preparing / validating reviewed values and saving originals...".into(),
                        ACCENT,
                    );
                }
                add(
                    "Keep NightOwl open until verification and recovery finish.".into(),
                    MUTED,
                );
            }
        }
        add(String::new(), FOREGROUND);
        if let Some(event) = &view.current {
            if let Some(row) = view.rows.iter().find(|row| row.tweak.id == event.id) {
                add(row.tweak.name.into(), FOREGROUND);
                add(target(&row.tweak.operation), MUTED);
                add(format!("Value: {}", snapshot(&event.value)), FOREGROUND);
                add(String::new(), FOREGROUND);
            }
        }
        let skipped = view
            .rows
            .iter()
            .filter(|row| row.status != PlanStatus::Change)
            .count();
        if skipped > 0 {
            add(
                format!("{skipped} unchanged or unavailable / no writes"),
                MUTED,
            );
        }
        for row in &view.rows {
            let (state, color) = match view.phases.get(row.tweak.id) {
                Some(OperationPhase::Verified) => ("✓ Verified", SUCCESS),
                Some(OperationPhase::Restored) => ("↶ Restored", ACCENT),
                Some(phase) => (phase_label(*phase), ACCENT),
                None if row.status != PlanStatus::Change => ("Skipped", MUTED),
                None if view.outcome.is_some() => ("Not attempted", MUTED),
                None => ("Waiting", MUTED),
            };
            add(format!("{state}  {}", row.tweak.name), color);
        }
        view.scroll = view
            .scroll
            .min(lines.len().saturating_sub(usize::from(rows[0].height)) as u16);
        frame.render_widget(
            Paragraph::new(lines)
                .alignment(Alignment::Left)
                .scroll((view.scroll, 0)),
            rows[0],
        );
        if view.outcome.is_some() {
            let failed = matches!(view.outcome, Some(Err(_)));
            let mut controls = vec![("Done".into(), Control::CloseOperation)];
            if failed {
                controls.push(("Undo last / R".into(), Control::Go(Page::Restore)));
            }
            self.buttons(frame, rows[1], &controls);
        } else {
            frame.render_widget(
                Paragraph::new("● Working / PgUp PgDn scroll")
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(ACCENT)),
                rows[1],
            );
        }
    }
}

fn phase_label(phase: OperationPhase) -> &'static str {
    match phase {
        OperationPhase::Writing => "Writing",
        OperationPhase::Verified => "Verified",
        OperationPhase::Restoring => "Restoring",
        OperationPhase::Restored => "Restored",
    }
}
