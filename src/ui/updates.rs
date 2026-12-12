use super::*;

impl App {
    pub(super) fn receive_update(
        &mut self,
        result: std::result::Result<crate::update::Release, String>,
    ) {
        self.update_checking = false;
        match result {
            Ok(release) => {
                match release.newer_than(env!("CARGO_PKG_VERSION")) {
                    Ok(true) => {
                        self.update_notice=format!("{} is available. Review its changes before installing.",release.tag);
                        self.update_release=Some(release);
                        self.update_pending_offer=true;
                    }
                    Ok(false) => { self.update_notice=format!("You're up to date: {}. Latest stable release: {}.",env!("CARGO_PKG_VERSION"),release.tag); self.update_release=None; }
                    Err(error) => self.update_notice=format!("Version check failed: {error:#}"),
                }
            }
            Err(error) => self.update_notice=format!("Update check failed: {error}\nUse Check again to retry. You can keep using NightOwl."),
        }
    }

    pub(super) fn maybe_offer_update(&mut self) {
        if self.update_pending_offer
            && !self.operation_busy
            && !self.settings_busy
            && self.operation.is_none()
            && !self.exit_prompt
            && !self.searching
            && !self.editing_game
            && !self.news_offer
        {
            self.update_offer = true;
            self.update_selected = false;
            self.update_scroll = 0;
            self.update_pending_offer = false;
        }
    }

    pub(super) fn update_key(&mut self, key: KeyEvent) -> Option<Action> {
        if self.news_offer {
            match key.code {
                KeyCode::Enter | KeyCode::Esc => {
                    self.news_offer = false;
                    self.update_scroll = 0;
                }
                KeyCode::Down | KeyCode::PageDown => {
                    self.update_scroll = self.update_scroll.saturating_add(3)
                }
                KeyCode::Up | KeyCode::PageUp => {
                    self.update_scroll = self.update_scroll.saturating_sub(3)
                }
                KeyCode::Home => self.update_scroll = 0,
                KeyCode::End => self.update_scroll = u16::MAX,
                _ => {}
            }
            return Some(Action::None);
        }
        if self.update_installing {
            return Some(Action::None);
        }
        if !self.update_offer {
            return None;
        }
        match key.code {
            KeyCode::Esc => self.update_offer = false,
            KeyCode::Left | KeyCode::Right | KeyCode::Tab | KeyCode::BackTab => {
                self.update_selected = !self.update_selected
            }
            KeyCode::Enter => {
                return Some(self.update_control(if self.update_selected {
                    Control::InstallUpdate
                } else {
                    Control::UpdateLater
                }))
            }
            KeyCode::Down | KeyCode::PageDown => {
                self.update_scroll = self.update_scroll.saturating_add(3)
            }
            KeyCode::Up | KeyCode::PageUp => {
                self.update_scroll = self.update_scroll.saturating_sub(3)
            }
            KeyCode::Home => self.update_scroll = 0,
            KeyCode::End => self.update_scroll = u16::MAX,
            _ => {}
        }
        Some(Action::None)
    }

    pub(super) fn update_control(&mut self, control: Control) -> Action {
        if self.news_offer {
            if control == Control::CloseNews {
                self.news_offer = false;
                self.update_scroll = 0;
            }
            return Action::None;
        }
        if self.update_installing {
            return Action::None;
        }
        match control {
            Control::CheckUpdate if !self.update_checking && !self.demo => {
                return Action::CheckUpdate
            }
            Control::ShowUpdate if self.update_release.is_some() => {
                self.update_offer = true;
                self.update_selected = false;
                self.update_scroll = 0;
            }
            Control::UpdateLater => self.update_offer = false,
            Control::InstallUpdate if self.update_offer && self.update_release.is_some() => {
                return self.effect(Action::StageUpdate)
            }
            _ => {}
        }
        Action::None
    }

    pub(super) fn updates(&mut self, frame: &mut Frame, area: Rect) {
        let text=format!("Installed: v{}\n\n{}\n\n{}\n\nUpdates come from BeruCrypt02/NightOwl on GitHub. Only stable Windows x64 releases are offered. Review before downloading; Later keeps your current version.\n\nWhat's new is bundled with NightOwl and works offline.",env!("CARGO_PKG_VERSION"),if self.update_checking { "Checking GitHub..." } else { &self.update_notice },self.update_release.as_ref().map(|r|format!("Available: {} / {:.1} MiB\nPublished: {}",r.tag,r.size as f64/1048576.0,r.published)).unwrap_or_default());
        scroll_text(frame, area, "Updates", &text, &mut self.scroll);
    }

    pub(super) fn draw_update_modal(&mut self, frame: &mut Frame) {
        if !self.update_offer && !self.update_installing && !self.news_offer {
            return;
        }
        self.hits.clear();
        let bounds = frame.area();
        for cell in &mut frame.buffer_mut().content {
            cell.set_fg(EDGE);
        }
        let area = centered(bounds, 96, bounds.height.saturating_sub(2).min(32));
        frame.render_widget(Clear, area);
        let block = panel(if self.news_offer {
            " What's new in NightOwl "
        } else if self.update_installing {
            " Preparing update "
        } else {
            " A new NightOwl is ready "
        })
        .style(Style::default().bg(BACKGROUND).fg(FOREGROUND))
        .border_style(Style::default().fg(ACCENT));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let rows = Layout::vertical([
            Constraint::Length(2),
            Constraint::Min(1),
            Constraint::Length(3),
        ])
        .split(inner);
        let title = if self.news_offer {
            format!("Welcome to NightOwl {}", env!("CARGO_PKG_VERSION"))
        } else {
            self.update_release
                .as_ref()
                .map(|r| {
                    format!(
                        "v{}  ->  {}    {:.1} MiB",
                        env!("CARGO_PKG_VERSION"),
                        r.tag,
                        r.size as f64 / 1048576.0
                    )
                })
                .unwrap_or_default()
        };
        frame.render_widget(
            Paragraph::new(title).style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            rows[0],
        );
        let text = if self.news_offer {
            crate::update::WHATS_NEW.into()
        } else if self.update_installing {
            format!("{}\n\nDownload and verification are running. Keep NightOwl open. It will close and restart only after the verified update is ready. If preparation fails, the current executable stays in place.",self.update_notice)
        } else {
            format!("What changes\n{}\n\nInstall downloads and verifies the release, closes this console and the tray companion, keeps the old executable, then restarts NightOwl. Your settings, preferences and recovery backups stay in place.\n\nLater keeps this version. PgUp/PgDn or mouse wheel scrolls.",self.update_release.as_ref().map(|r|r.notes.as_str()).unwrap_or("Release notes unavailable."))
        };
        let lines = wrap_words(&text, usize::from(rows[1].width));
        self.update_scroll = self.update_scroll.min(
            lines
                .len()
                .saturating_sub(usize::from(rows[1].height))
                .min(usize::from(u16::MAX)) as u16,
        );
        frame.render_widget(
            Paragraph::new(lines.join("\n")).scroll((self.update_scroll, 0)),
            rows[1],
        );
        if self.news_offer {
            self.buttons(
                frame,
                rows[2],
                &[("Start NightOwl".into(), Control::CloseNews)],
            );
        } else if self.update_installing {
            frame.render_widget(
                Paragraph::new("Downloading / verifying...")
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(ACCENT)),
                rows[2],
            );
        } else {
            self.buttons(
                frame,
                rows[2],
                &[
                    ("Later".into(), Control::UpdateLater),
                    ("Install & restart".into(), Control::InstallUpdate),
                ],
            );
        }
    }
}
