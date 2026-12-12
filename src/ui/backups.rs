use super::*;

impl App {
    pub(super) fn backups(&mut self, frame: &mut Frame, area: Rect) {
        if self.backup_history.is_empty() {
            let status = if self.demo {
                "Demo: saved history is unavailable. Open NightOwl on Windows to load backups."
            } else if self.backup_history_notice.is_empty() {
                "No saved backups yet. Earlier originals appear here after another completed batch."
            } else {
                &self.backup_history_notice
            };
            let text = format!(
                "{status}\n\nSave backup captures supported Windows settings to a new .nightowl file. Open backup lets you choose a file to review.\n\nEarlier batches are kept in NightOwl's backups folder. Refresh reloads that folder.\n\nUndo last restores the originals from the last operation. Interrupted operations need recovery first.\n\n{}",
                self.backup_summary
            );
            scroll_text(frame, area, "Backup & Restore", &text, &mut self.scroll);
            return;
        }
        self.cursor = self.cursor.min(self.backup_history.len() - 1);
        let header_height = if area.height >= 10 { 2 } else { 0 };
        let rows =
            Layout::vertical([Constraint::Length(header_height), Constraint::Min(1)]).split(area);
        if header_height > 0 {
            frame.render_widget(
                Paragraph::new(vec![
                    Line::styled(
                        format!(
                            "Saved history / {} files / Enter reviews selected",
                            self.backup_history.len()
                        ),
                        Style::default().fg(ACCENT),
                    ),
                    Line::styled(
                        self.backup_history_notice.as_str(),
                        Style::default().fg(MUTED),
                    ),
                ]),
                rows[0],
            );
        }
        let (list, details) = if rows[1].width >= 100 && rows[1].height >= 10 {
            let columns =
                Layout::horizontal([Constraint::Percentage(62), Constraint::Percentage(38)])
                    .spacing(1)
                    .split(rows[1]);
            (columns[0], columns[1])
        } else {
            let parts = Layout::vertical([Constraint::Percentage(55), Constraint::Percentage(45)])
                .split(rows[1]);
            (parts[0], parts[1])
        };
        let items: Vec<_> = self
            .backup_history
            .iter()
            .map(|entry| {
                let name = entry
                    .path
                    .file_name()
                    .unwrap_or(entry.path.as_os_str())
                    .to_string_lossy();
                let (text, color) = match &entry.info {
                    Ok(info) => (
                        format!(
                            "{}  {} saved / {} skipped  {name}",
                            backup_date(info.created),
                            info.saved,
                            info.skipped.len()
                        ),
                        FOREGROUND,
                    ),
                    Err(error) => (format!("{name}  Invalid: {error}"), WARNING),
                };
                ListItem::new(Line::styled(text, Style::default().fg(color)))
            })
            .collect();
        let mut state = ListState::default().with_selected(Some(self.cursor));
        frame.render_stateful_widget(
            List::new(items)
                .block(panel("Saved backups"))
                .highlight_symbol("> ")
                .highlight_style(Style::default().add_modifier(Modifier::BOLD)),
            list,
            &mut state,
        );
        self.list_targets(
            panel("").inner(list),
            state.offset(),
            self.backup_history.len(),
            Control::BackupEntry,
        );
        let entry = &self.backup_history[self.cursor];
        let text = match &entry.info {
            Ok(info) => format!(
                "{}\n{}\n{} saved / {} skipped\n\nEnter or Review saved checks the current and saved values before confirmation.\n\n{}\n\n{}",
                entry.path.display(),
                backup_date(info.created),
                info.saved,
                info.skipped.len(),
                info.skipped.join("\n"),
                self.backup_summary
            ),
            Err(error) => format!(
                "{}\n\nInvalid: {error}\n\nThis file cannot be reviewed. Refresh retries validation; Open backup can select another file.\n\n{}",
                entry.path.display(), self.backup_summary
            ),
        };
        scroll_text(frame, details, "Selected backup", &text, &mut self.scroll);
    }
}

fn backup_date(created: u64) -> String {
    if created > 253_402_300_799 {
        return "Date outside supported range".into();
    }
    let days = created / 86_400 + 719_468;
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let march_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * march_month + 2) / 5 + 1;
    let month = if march_month < 10 {
        march_month + 3
    } else {
        march_month - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    let time = created % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        time / 3600,
        time / 60 % 60,
        time % 60
    )
}
