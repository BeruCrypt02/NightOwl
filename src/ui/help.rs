use super::*;

struct HelpTopic {
    title: &'static str,
    sections: &'static [(&'static str, &'static str)],
    keys: &'static [(&'static str, &'static str)],
}

const TOPICS: [HelpTopic; 8] = [
    HelpTopic {
        title: "Get started",
        sections: &[
            ("Choose a topic", "Click a topic or scroll over the topic list to switch topics. On narrow terminals, click Prev and Next. Scroll over this article or use Scroll up and Scroll down to read more. Left and Right also switch topics."),
            ("Select > Review > Apply", "Start in Tweaks, read the effect and trade-off, then review your choices before applying. Opening NightOwl, choosing a setup and selecting a setting do not change Windows."),
            ("Keep originals", "Undo last covers the latest operation. Before another verified batch replaces it, earlier originals are saved in NightOwl's backups folder. Open backup starts there. Interrupted operations still require recovery first."),
            ("Explore the other pages", "Hardware reads local component information. FPS controls the optional capture and visible tray companion. Keyboard lists shortcuts; Limits & safety explains platform and performance limits."),
            ("Recommended", "Recommended reads observed hardware and selects optional preferences for review. Read each reason and effect, uncheck anything, then choose Review. It does not apply changes or promise higher FPS."),
            ("Updates", "Updates checks official stable GitHub releases. A popup explains changes and download size before Install & restart; Later is selected first. Offline checks can be retried. What's new is bundled and opens after an upgrade."),
        ],
        keys: &[
            ("B", "Open Tweaks."),
            ("H / ?", "Home / Help."),
        ],
    },
    HelpTopic {
        title: "Select & review",
        sections: &[
            ("1. Choose settings", "Open Tweaks. Click a row or press Space: [ ] becomes [✓]. Selection alone changes nothing. Setups select a group for your review."),
            ("2. Read the trade-off", "Details explains the effect, caution, source and target. Selected gathers choices across categories. Clear removes selections without changing Windows."),
            ("3. Review, then apply", "Review compares current and proposed values. Already-set and unavailable entries are identified; unavailable settings are skipped. Apply reviewed changes saves originals before writing. Advanced changes ask for another confirmation."),
        ],
        keys: &[
            ("Space", "Select or unselect a setting, including in Details."),
            ("Enter", "Review selected settings from Tweaks."),
            ("V / D", "Show Selected / open Details."),
            ("/", "Search all categories; Enter finishes, Esc clears."),
        ],
    },
    HelpTopic {
        title: "Progress & results",
        sections: &[
            ("Working", "Yellow means an operation is in progress: saving originals, writing, reading back or recovering. Progress follows completed work. Wait for the result before starting another change or exiting."),
            ("Verified", "Green means the operation completed its readback checks and saved recovery state. It confirms the stored setting, not a performance gain or that Windows accepted a policy."),
            ("Failed", "Red means the operation failed. Read its error and recovery details. Successful rollback does not turn a failed apply into success. Keep recovery data if anything remains unresolved."),
            ("Follow-up", "Apply any requested restart or sign-out. Preview mode never writes Windows settings and cannot report a real Windows success."),
        ],
        keys: &[],
    },
    HelpTopic {
        title: "Backups & Undo",
        sections: &[
            ("Save current settings", "Backups > Save backup reads supported settings into an authenticated .nightowl file. Choose a separate safe location. Unreadable entries are reported; an existing file is not silently replaced."),
            ("Restore a snapshot", "Open backup only previews current and saved values. Restore backup asks for confirmation, saves the current values for Undo last, writes and verifies. A backup belongs to this Windows account and PC."),
            ("Undo the last operation", "Undo last restores saved originals for settings NightOwl attempted. Values changed elsewhere are conflicts and are left alone. Unconfirmed interrupted writes may need manual review. Keep recovery.dpapi until recovery is verified."),
            ("Before another batch", "Verified batches can continue; earlier originals are saved and verified in %LOCALAPPDATA%\\NightOwl\\backups before the recovery record is replaced. Open backup previews them. Interrupted operations must finish recovery first. Backups save settings, not personal files or a Windows disk image. Battery/DC values stay unchanged."),
            ("Saved history", "Backups lists earlier automatic snapshots with authenticated dates and saved-setting counts. Use arrows or click a row, then Review saved. Restore still needs review and confirmation. Invalid files show their reason and are kept."),
        ],
        keys: &[
            ("K", "Open Backups."),
            ("S / O", "Save / open a backup on the Backups page."),
            ("R", "Open Undo last; review before restoring."),
        ],
    },
    HelpTopic {
        title: "Hardware",
        sections: &[
            ("Read what is observed", "Hardware collects local, read-only component information. Cards show the available results; missing permissions, providers and sensors are reported rather than guessed."),
            ("Open a card", "Select a card and choose Details for its full report. Esc returns to that card. Scroll to reach every card; Refresh replaces the inventory and cached details."),
            ("Collection limits", "Windows collection has a 30-second budget and a 4 MiB output limit. Firmware may omit memory, battery or adapter details. An inventory cannot inspect every physical component or sensor."),
        ],
        keys: &[
            ("I", "Open Hardware."),
            ("Arrows", "Select a hardware card."),
            ("Enter / Esc", "Open details / return to the cards."),
            ("U", "Refresh hardware."),
        ],
    },
    HelpTopic {
        title: "FPS & tray",
        sections: &[
            ("Enable capture", "Open FPS and choose Auto FPS. First use asks before downloading official PresentMon 2.6.1 and verifies its pinned SHA-256. Capture requires the visible tray companion; permissions may require an administrator console."),
            ("Choose games", "Steam and Epic games are recognized by install path. For another game, add its exact executable name, such as game.exe, without a path or arguments. Capture follows the foreground game."),
            ("Read the overlay", "The small movable card shows measured frame intervals and history. Missing frames show waiting. Drag to move; right-click hides it until the game loses and regains foreground. Prefer borderless or windowed games."),
            ("Background is separate", "The tray companion survives terminal closure. Click its owl to reopen; its menu can exit the background app. Background, Start with Windows and Automatic FPS are separate switches. Turn capture off when not needed; it has overhead."),
        ],
        keys: &[
            ("F", "Open FPS preferences."),
            ("F3", "Toggle Automatic FPS on the FPS page."),
            ("F4 / F5", "Toggle startup / background on the FPS page."),
            ("G", "Edit a game name; Enter adds it, Esc stops editing."),
        ],
    },
    HelpTopic {
        title: "Keyboard",
        sections: &[
            ("Mouse or keyboard", "Buttons and topic names are clickable. On narrow terminals, Previous section and Next section reach every page. In text fields, ordinary letters are input until you finish editing."),
            ("Exit confirmation", "Q outside text fields or Ctrl+Q requests exit. Stay is selected first; Stay or Esc returns to the same page. Choose Exit to close the terminal interface. An active write or recovery must finish first. The tray may keep running."),
        ],
        keys: &[
            ("B / H", "Tweaks / Home."),
            ("I / F / T", "Hardware / FPS / Tools."),
            ("K / R / ?", "Backups / Undo last / Help."),
            ("Space / Enter", "Select / review in Tweaks."),
            ("Left / Right", "Change category in Tweaks or topic in Help."),
            ("Tab / Shift+Tab", "Next / previous category or Help topic."),
            ("Up / Down", "Move through lists or scroll an article."),
            ("PgUp / PgDn", "Scroll long text; the mouse wheel also scrolls."),
            ("Home / End", "Top / bottom of long text."),
            ("1 / 2 / 3", "Select a setup in Tweaks or Setups."),
            ("1-8", "Open a Help topic while in Help."),
            ("Q / Ctrl+Q", "Request exit; confirm Stay or Exit."),
            ("N", "Open Recommended."),
        ],
    },
    HelpTopic {
        title: "Limits & safety",
        sections: &[
            ("Availability varies", "Tuning requires x64 Windows 10 build 17763+ or Windows 11. Some settings need an administrator terminal in the same account. Windows build, edition, components and managed policies affect support."),
            ("Measure the result", "No setting adds VRAM or guarantees higher FPS. A verified stored preference is not proof of policy enforcement. Compare the same warmed-up game scene before and after a change, with matching settings and a restored baseline."),
            ("Respect Windows security", "NightOwl does not bypass UAC, disable Defender, add antivirus exclusions, inject into games or install a driver. Releases are unsigned; verify checksums and review warnings. Do not disable protection to run it."),
            ("Preview and external tools", "Linux supports hardware discovery and the terminal demo. Windows changes, tray and FPS require Windows. Tools opens separate Windows utilities; their actions and changes made by other applications are outside NightOwl's recovery records."),
        ],
        keys: &[],
    },
];

impl App {
    pub(super) fn help_key(&mut self, code: KeyCode) -> Option<Action> {
        if self.page != Page::Help {
            return None;
        }
        let current = self.help_topic.min(TOPICS.len() - 1);
        let topic = match code {
            KeyCode::Right | KeyCode::Tab => (current + 1) % TOPICS.len(),
            KeyCode::Left | KeyCode::BackTab => (current + TOPICS.len() - 1) % TOPICS.len(),
            KeyCode::Char(number @ '1'..='8') => number as usize - '1' as usize,
            _ => return None,
        };
        Some(self.activate(Control::HelpTopic(topic)))
    }

    pub(super) fn help(&mut self, frame: &mut Frame, area: Rect) {
        self.help_topic = self.help_topic.min(TOPICS.len() - 1);
        let topic = &TOPICS[self.help_topic];
        let article = if area.width >= 88 && area.height >= 12 {
            let columns = Layout::horizontal([Constraint::Length(26), Constraint::Min(30)])
                .spacing(1)
                .split(area);
            let items = TOPICS.iter().enumerate().map(|(index, topic)| {
                ListItem::new(Line::from(format!("{}  {}", index + 1, topic.title)))
            });
            let block = panel("Topics");
            let inner = block.inner(columns[0]);
            let mut state = ListState::default().with_selected(Some(self.help_topic));
            frame.render_stateful_widget(
                List::new(items)
                    .block(block)
                    .highlight_style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
                    .highlight_symbol("> "),
                columns[0],
                &mut state,
            );
            self.list_targets(inner, state.offset(), TOPICS.len(), Control::HelpTopic);
            self.hits.push((columns[0], Control::HelpTopics));
            columns[1]
        } else {
            let rows = Layout::vertical([Constraint::Length(3), Constraint::Min(1)]).split(area);
            self.buttons(
                frame,
                rows[0],
                &[
                    (
                        "Prev".into(),
                        Control::HelpTopic((self.help_topic + TOPICS.len() - 1) % TOPICS.len()),
                    ),
                    (
                        format!("{}/{} {}", self.help_topic + 1, TOPICS.len(), topic.title),
                        Control::HelpTopic(self.help_topic),
                    ),
                    (
                        "Next".into(),
                        Control::HelpTopic((self.help_topic + 1) % TOPICS.len()),
                    ),
                ],
            );
            rows[1]
        };
        let inner = panel("").inner(article);
        let mut lines = Vec::new();
        for (heading, body) in topic.sections {
            if !lines.is_empty() {
                lines.push(Line::default());
            }
            let status_color = match *heading {
                "Working" => Some(Color::Yellow),
                "Verified" => Some(Color::Green),
                "Failed" => Some(Color::Red),
                _ => None,
            };
            lines.push(Line::styled(
                if status_color.is_some() {
                    format!("● {heading}")
                } else {
                    (*heading).to_owned()
                },
                Style::default()
                    .fg(status_color.unwrap_or(ACCENT))
                    .add_modifier(Modifier::BOLD),
            ));
            lines.extend(
                wrap_words(body, usize::from(inner.width))
                    .into_iter()
                    .map(Line::from),
            );
        }
        if !topic.keys.is_empty() {
            lines.push(Line::default());
            lines.push(Line::styled(
                "Keys",
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ));
            let key_width = 16.min(usize::from(inner.width) / 2);
            for (key, action) in topic.keys {
                for (index, line) in
                    wrap_words(action, usize::from(inner.width).saturating_sub(key_width))
                        .into_iter()
                        .enumerate()
                {
                    lines.push(Line::from(vec![
                        Span::styled(
                            format!("{:<key_width$}", if index == 0 { key } else { "" }),
                            Style::default().fg(ACCENT),
                        ),
                        Span::raw(line),
                    ]));
                }
            }
        }
        let maximum = lines
            .len()
            .saturating_sub(usize::from(inner.height))
            .min(usize::from(u16::MAX)) as u16;
        self.scroll = self.scroll.min(maximum);
        let title = if maximum > 0 {
            format!(
                "{} [{}/{}]",
                topic.title,
                self.scroll.saturating_add(1),
                maximum.saturating_add(1)
            )
        } else {
            topic.title.to_owned()
        };
        frame.render_widget(
            Paragraph::new(lines)
                .block(panel(&title))
                .alignment(Alignment::Left)
                .scroll((self.scroll, 0)),
            article,
        );
        self.hits.push((article, Control::HelpArticle));
    }
}
