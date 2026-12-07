use std::io;
use std::time::Duration;

use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyModifiers,
    MouseButton, MouseEvent, MouseEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;
use zerotsoa_core::compat::{CompatLevel, HostProfile, evaluate_index_entry};
use zerotsoa_core::lockfile::{DriftState, Lockfile, check_entry_drift};
use zerotsoa_core::paths::ZeroTsoaPaths;
use zerotsoa_core::registry::{ApiV1Index, ApiV1IndexEntry, SearchFilter, SearchSort, search_entries};

use crate::banner;
use crate::search_ui::ORANGE;

const TYPE_CYCLE: &[Option<&str>] = &[
    None,
    Some("dotfiles"),
    Some("wm"),
    Some("bar"),
    Some("widgets"),
    Some("launcher"),
    Some("notifications"),
    Some("gtk-theme"),
    Some("icons"),
    Some("cursors"),
    Some("colorscheme"),
    Some("login"),
    Some("lockscreen"),
    Some("boot"),
    Some("extension"),
    Some("tool"),
    Some("resource"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TuiPage {
    Discover,
    Detail,
    InstallGuide,
    Installed,
    Compat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TuiAction {
    Quit,
    Install {
        id: String,
        dry_run: bool,
        link: bool,
    },
    UninstallOne(String),
    UninstallAll,
}

pub struct GuidedTuiApp {
    pub index: ApiV1Index,
    pub host: HostProfile,
    pub paths: ZeroTsoaPaths,
    pub lock: Lockfile,
    pub page: TuiPage,
    pub query: String,
    pub only_compatible: bool,
    pub type_idx: usize,
    pub sort: SearchSort,
    pub selected: usize,
    pub list_state: ListState,
    pub installed_selected: usize,
    pub installed_state: ListState,
    pub install_use_link: bool,
    pub logo_lines: Vec<String>,
    // Clickable hitboxes updated each frame
    filter_rect: Rect,
    type_rect: Rect,
    sort_rect: Rect,
    list_rect: Rect,
    btn_discover: Rect,
    btn_installed: Rect,
    btn_compat: Rect,
    btn_primary: Rect,
    btn_secondary: Rect,
    btn_quit: Rect,
}

impl GuidedTuiApp {
    pub fn new(
        index: ApiV1Index,
        host: HostProfile,
        paths: ZeroTsoaPaths,
        lock: Lockfile,
        only_compatible: bool,
    ) -> Self {
        let mut list_state = ListState::default();
        list_state.select(Some(0));
        let mut installed_state = ListState::default();
        if !lock.entries.is_empty() {
            installed_state.select(Some(0));
        }
        Self {
            index,
            host,
            paths,
            lock,
            page: TuiPage::Discover,
            query: String::new(),
            only_compatible,
            type_idx: 0,
            sort: SearchSort::Votes,
            selected: 0,
            list_state,
            installed_selected: 0,
            installed_state,
            install_use_link: false,
            logo_lines: banner::render_static_lines(),
            filter_rect: Rect::default(),
            type_rect: Rect::default(),
            sort_rect: Rect::default(),
            list_rect: Rect::default(),
            btn_discover: Rect::default(),
            btn_installed: Rect::default(),
            btn_compat: Rect::default(),
            btn_primary: Rect::default(),
            btn_secondary: Rect::default(),
            btn_quit: Rect::default(),
        }
    }

    pub fn current_type_label(&self) -> &'static str {
        TYPE_CYCLE[self.type_idx].unwrap_or("all")
    }

    pub fn current_sort_label(&self) -> &'static str {
        match self.sort {
            SearchSort::Votes => "votes",
            SearchSort::Stars => "stars",
            SearchSort::Updated => "date",
        }
    }

    pub fn current_filter_label(&self) -> &'static str {
        if self.only_compatible {
            "compatible"
        } else {
            "all OS"
        }
    }

    pub fn filtered_entries(&self) -> Vec<&ApiV1IndexEntry> {
        let filter = SearchFilter {
            query: if self.query.trim().is_empty() {
                None
            } else {
                Some(self.query.trim().to_string())
            },
            category: TYPE_CYCLE[self.type_idx].map(ToString::to_string),
            sort: self.sort,
            ..Default::default()
        };
        let mut hits = search_entries(&self.index, &filter);
        if self.only_compatible {
            hits.retain(|e| evaluate_index_entry(&self.host, e).level.is_usable());
        }
        hits
    }

    pub fn selected_entry(&self) -> Option<&ApiV1IndexEntry> {
        self.filtered_entries().get(self.selected).copied()
    }

    pub fn installed_ids(&self) -> Vec<String> {
        self.lock.entries.keys().cloned().collect()
    }

    fn clamp_selection(&mut self) {
        let len = self.filtered_entries().len();
        if len == 0 {
            self.selected = 0;
            self.list_state.select(None);
        } else {
            if self.selected >= len {
                self.selected = len - 1;
            }
            self.list_state.select(Some(self.selected));
        }
    }

    fn move_down(&mut self) {
        match self.page {
            TuiPage::Discover => {
                let len = self.filtered_entries().len();
                if len > 0 {
                    self.selected = (self.selected + 1) % len;
                    self.list_state.select(Some(self.selected));
                }
            }
            TuiPage::Installed => {
                let len = self.lock.entries.len();
                if len > 0 {
                    self.installed_selected = (self.installed_selected + 1) % len;
                    self.installed_state.select(Some(self.installed_selected));
                }
            }
            _ => {}
        }
    }

    fn move_up(&mut self) {
        match self.page {
            TuiPage::Discover => {
                let len = self.filtered_entries().len();
                if len > 0 {
                    self.selected = if self.selected == 0 {
                        len - 1
                    } else {
                        self.selected - 1
                    };
                    self.list_state.select(Some(self.selected));
                }
            }
            TuiPage::Installed => {
                let len = self.lock.entries.len();
                if len > 0 {
                    self.installed_selected = if self.installed_selected == 0 {
                        len - 1
                    } else {
                        self.installed_selected - 1
                    };
                    self.installed_state.select(Some(self.installed_selected));
                }
            }
            _ => {}
        }
    }

    fn cycle_filter(&mut self) {
        self.only_compatible = !self.only_compatible;
        self.clamp_selection();
    }

    fn cycle_type(&mut self) {
        self.type_idx = (self.type_idx + 1) % TYPE_CYCLE.len();
        self.clamp_selection();
    }

    fn cycle_sort(&mut self) {
        self.sort = match self.sort {
            SearchSort::Votes => SearchSort::Stars,
            SearchSort::Stars => SearchSort::Updated,
            SearchSort::Updated => SearchSort::Votes,
        };
        self.clamp_selection();
    }

    pub fn format_discover_row(entry: &ApiV1IndexEntry, is_selected: bool) -> String {
        let mark = if is_selected { '*' } else { ' ' };
        let name = truncate(&entry.name, 26);
        let cat = truncate(&entry.category, 12);
        let desc = truncate(&entry.summary, 48);
        format!("[{mark}] {name:<26} | {cat:<12} | {:<10} | {desc}", entry.updated_at)
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Option<TuiAction> {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Some(TuiAction::Quit);
        }

        // Global page switcher shortcuts
        match key.code {
            KeyCode::F(1) => {
                self.page = TuiPage::Discover;
                return None;
            }
            KeyCode::F(5) => {
                self.page = TuiPage::Installed;
                return None;
            }
            KeyCode::F(6) => {
                self.page = TuiPage::Compat;
                return None;
            }
            _ => {}
        }

        match self.page {
            TuiPage::Discover => match key.code {
                KeyCode::Esc => return Some(TuiAction::Quit),
                KeyCode::Down => self.move_down(),
                KeyCode::Up => self.move_up(),
                KeyCode::Tab | KeyCode::F(2) => self.cycle_filter(),
                KeyCode::F(3) => self.cycle_type(),
                KeyCode::F(4) => self.cycle_sort(),
                KeyCode::Enter => {
                    if self.selected_entry().is_some() {
                        self.page = TuiPage::Detail;
                    }
                }
                KeyCode::Backspace => {
                    self.query.pop();
                    self.clamp_selection();
                }
                KeyCode::Char(c) => {
                    self.query.push(c);
                    self.clamp_selection();
                }
                _ => {}
            },
            TuiPage::Detail => match key.code {
                KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('b') => {
                    self.page = TuiPage::Discover;
                }
                KeyCode::Char('q') => return Some(TuiAction::Quit),
                KeyCode::Enter | KeyCode::Char('i') if self.selected_entry().is_some() => {
                    self.page = TuiPage::InstallGuide;
                }
                _ => {}
            },
            TuiPage::InstallGuide => match key.code {
                KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('b') => {
                    self.page = TuiPage::Detail;
                }
                KeyCode::Char('q') => return Some(TuiAction::Quit),
                KeyCode::Char('m') | KeyCode::Tab => {
                    self.install_use_link = !self.install_use_link;
                }
                KeyCode::Char('d') => {
                    if let Some(entry) = self.selected_entry() {
                        return Some(TuiAction::Install {
                            id: entry.id.clone(),
                            dry_run: true,
                            link: self.install_use_link,
                        });
                    }
                }
                KeyCode::Enter | KeyCode::Char('i') => {
                    if let Some(entry) = self.selected_entry() {
                        return Some(TuiAction::Install {
                            id: entry.id.clone(),
                            dry_run: false,
                            link: self.install_use_link,
                        });
                    }
                }
                _ => {}
            },
            TuiPage::Installed => match key.code {
                KeyCode::Esc => {
                    self.page = TuiPage::Discover;
                }
                KeyCode::Char('q') => return Some(TuiAction::Quit),
                KeyCode::Down => self.move_down(),
                KeyCode::Up => self.move_up(),
                KeyCode::Char('u') | KeyCode::Enter => {
                    if let Some(id) = self.installed_ids().get(self.installed_selected).cloned() {
                        return Some(TuiAction::UninstallOne(id));
                    }
                }
                KeyCode::Char('a') if !self.lock.entries.is_empty() => {
                    return Some(TuiAction::UninstallAll);
                }
                _ => {}
            },
            TuiPage::Compat => match key.code {
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('b') => {
                    self.page = TuiPage::Discover;
                }
                KeyCode::Char('q') => return Some(TuiAction::Quit),
                _ => {}
            },
        }
        None
    }

    fn handle_mouse(&mut self, mouse: MouseEvent) -> Option<TuiAction> {
        let col = mouse.column;
        let row = mouse.row;
        let inside = |r: Rect| {
            r.width > 0
                && r.height > 0
                && col >= r.x
                && col < r.x.saturating_add(r.width)
                && row >= r.y
                && row < r.y.saturating_add(r.height)
        };

        match mouse.kind {
            MouseEventKind::ScrollDown => self.move_down(),
            MouseEventKind::ScrollUp => self.move_up(),
            MouseEventKind::Down(MouseButton::Left) => {
                // Global persistent footer buttons
                if inside(self.btn_quit) {
                    return Some(TuiAction::Quit);
                }
                if inside(self.btn_discover) {
                    self.page = TuiPage::Discover;
                    return None;
                }
                if inside(self.btn_installed) {
                    self.page = TuiPage::Installed;
                    return None;
                }
                if inside(self.btn_compat) {
                    self.page = TuiPage::Compat;
                    return None;
                }

                match self.page {
                    TuiPage::Discover => {
                        if inside(self.filter_rect) {
                            self.cycle_filter();
                        } else if inside(self.type_rect) {
                            self.cycle_type();
                        } else if inside(self.sort_rect) {
                            self.cycle_sort();
                        } else if inside(self.list_rect) {
                            // Account for 1-row border + 1-row header inside list box
                            let offset_y = row.saturating_sub(self.list_rect.y + 2) as usize;
                            let idx = self.list_state.offset() + offset_y;
                            if idx < self.filtered_entries().len() {
                                self.selected = idx;
                                self.list_state.select(Some(idx));
                                // First click opens detail page directly
                                self.page = TuiPage::Detail;
                            }
                        }
                    }
                    TuiPage::Detail => {
                        if inside(self.btn_primary) && self.selected_entry().is_some() {
                            self.page = TuiPage::InstallGuide;
                        } else if inside(self.btn_secondary) {
                            self.page = TuiPage::Discover;
                        }
                    }
                    TuiPage::InstallGuide => {
                        if inside(self.btn_primary) {
                            if let Some(entry) = self.selected_entry() {
                                return Some(TuiAction::Install {
                                    id: entry.id.clone(),
                                    dry_run: false,
                                    link: self.install_use_link,
                                });
                            }
                        } else if inside(self.btn_secondary) {
                            if let Some(entry) = self.selected_entry() {
                                return Some(TuiAction::Install {
                                    id: entry.id.clone(),
                                    dry_run: true,
                                    link: self.install_use_link,
                                });
                            }
                        }
                    }
                    TuiPage::Installed => {
                        if inside(self.list_rect) {
                            let offset_y = row.saturating_sub(self.list_rect.y + 2) as usize;
                            let idx = self.installed_state.offset() + offset_y;
                            if idx < self.lock.entries.len() {
                                self.installed_selected = idx;
                                self.installed_state.select(Some(idx));
                            }
                        } else if inside(self.btn_primary) {
                            if let Some(id) =
                                self.installed_ids().get(self.installed_selected).cloned()
                            {
                                return Some(TuiAction::UninstallOne(id));
                            }
                        } else if inside(self.btn_secondary) && !self.lock.entries.is_empty() {
                            return Some(TuiAction::UninstallAll);
                        }
                    }
                    TuiPage::Compat => {
                        if inside(self.btn_primary) {
                            self.only_compatible = true;
                            self.clamp_selection();
                            self.page = TuiPage::Discover;
                        }
                    }
                }
            }
            _ => {}
        }
        None
    }

    fn draw(&mut self, f: &mut Frame) {
        let area = f.area();
        // Reset contextual hitboxes each frame
        self.filter_rect = Rect::default();
        self.type_rect = Rect::default();
        self.sort_rect = Rect::default();
        self.list_rect = Rect::default();
        self.btn_primary = Rect::default();
        self.btn_secondary = Rect::default();

        // Compact header height: show full BD-Brick logo when terminal height >= 26
        let show_logo = area.height >= 26;
        let top_h = if show_logo { 8 } else { 3 };

        let root = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(top_h), // BD-Brick logo + 2-line OS header
                Constraint::Length(1),     // Beginner guided step bar
                Constraint::Min(8),        // Active page body
                Constraint::Length(1),     // Persistent footer: OS version + page buttons
            ])
            .split(area);

        self.draw_header(f, root[0], show_logo);
        self.draw_steps_bar(f, root[1]);

        match self.page {
            TuiPage::Discover => self.draw_discover(f, root[2]),
            TuiPage::Detail => self.draw_detail(f, root[2]),
            TuiPage::InstallGuide => self.draw_install_guide(f, root[2]),
            TuiPage::Installed => self.draw_installed(f, root[2]),
            TuiPage::Compat => self.draw_compat(f, root[2]),
        }

        self.draw_footer(f, root[3]);
    }

    fn draw_header(&self, f: &mut Frame, area: Rect, show_logo: bool) {
        // Keep OS name and OS description on separate lines (never crammed on one line)
        let os_lines = vec![
            Line::from(vec![
                Span::styled("OS: ", Style::default().fg(Color::DarkGray)),
                Span::styled(
                    self.host.os_version_label(),
                    Style::default().fg(ORANGE).add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::from(Span::styled(
                self.host.description_line(),
                Style::default().fg(Color::Gray),
            )),
        ];

        if show_logo {
            let cols = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Length(62), Constraint::Min(20)])
                .split(area);

            let logo_spans: Vec<Line> = self
                .logo_lines
                .iter()
                .map(|l| Line::from(Span::styled(l.clone(), Style::default().fg(Color::White))))
                .collect();
            f.render_widget(Paragraph::new(logo_spans), cols[0]);

            let info = Paragraph::new(os_lines)
                .wrap(Wrap { trim: true })
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::DarkGray))
                        .title(" Detected Laptop "),
                );
            f.render_widget(info, cols[1]);
        } else {
            let info = Paragraph::new(os_lines).block(
                Block::default()
                    .borders(Borders::BOTTOM)
                    .border_style(Style::default().fg(Color::DarkGray))
                    .title(" 0xTsoa "),
            );
            f.render_widget(info, area);
        }
    }

    fn draw_steps_bar(&self, f: &mut Frame, area: Rect) {
        let active = Style::default().fg(Color::Black).bg(ORANGE).add_modifier(Modifier::BOLD);
        let dim = Style::default().fg(Color::DarkGray);

        let step1 = if self.page == TuiPage::Discover { active } else { dim };
        let step2 = if self.page == TuiPage::Detail { active } else { dim };
        let step3 = if self.page == TuiPage::InstallGuide { active } else { dim };

        let line = Line::from(vec![
            Span::styled(" 1. Discover & Filter ", step1),
            Span::styled(" ──▶ ", dim),
            Span::styled(" 2. Inspect & Compatibility ", step2),
            Span::styled(" ──▶ ", dim),
            Span::styled(" 3. Safe Install ", step3),
        ]);
        f.render_widget(Paragraph::new(line), area);
    }

    fn draw_discover(&mut self, f: &mut Frame, area: Rect) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(3), Constraint::Min(5)])
            .split(area);

        // [search bar] | filter | type | sort |
        let bar = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Min(24),
                Constraint::Length(20),
                Constraint::Length(18),
                Constraint::Length(15),
            ])
            .split(chunks[0]);

        self.filter_rect = bar[1];
        self.type_rect = bar[2];
        self.sort_rect = bar[3];
        self.list_rect = chunks[1];

        let search_box = Paragraph::new(Line::from(vec![
            Span::styled(" > ", Style::default().fg(ORANGE).add_modifier(Modifier::BOLD)),
            Span::raw(&self.query),
            Span::styled("█", Style::default().fg(ORANGE)),
        ]))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(ORANGE))
                .title(" Search "),
        );
        f.render_widget(search_box, bar[0]);

        f.render_widget(
            Paragraph::new(format!(" {}", self.current_filter_label()))
                .block(Block::default().borders(Borders::ALL).title(" Filter (Tab) ")),
            bar[1],
        );
        f.render_widget(
            Paragraph::new(format!(" {}", self.current_type_label()))
                .block(Block::default().borders(Borders::ALL).title(" Type (F3) ")),
            bar[2],
        );
        f.render_widget(
            Paragraph::new(format!(" {}", self.current_sort_label()))
                .block(Block::default().borders(Borders::ALL).title(" Sort (F4) ")),
            bar[3],
        );

        let entries = self.filtered_entries();
        let list_block = Block::default().borders(Borders::ALL).title(format!(
            " Available Ricing ({}) — Click or Enter to inspect ",
            entries.len()
        ));
        let inner = list_block.inner(chunks[1]);
        f.render_widget(list_block, chunks[1]);

        let list_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(1), Constraint::Min(1)])
            .split(inner);

        f.render_widget(
            Paragraph::new(format!(
                "    {:<26} | {:<12} | {:<10} | DESCRIPTION",
                "NAME", "TYPE", "START DATE"
            ))
            .style(Style::default().fg(Color::DarkGray).add_modifier(Modifier::BOLD)),
            list_chunks[0],
        );

        let items: Vec<ListItem> = entries
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let is_sel = i == self.selected;
                let text = Self::format_discover_row(e, is_sel);
                if is_sel {
                    ListItem::new(text)
                        .style(Style::default().fg(ORANGE).add_modifier(Modifier::BOLD))
                } else {
                    ListItem::new(text).style(Style::default().fg(Color::White))
                }
            })
            .collect();

        f.render_stateful_widget(List::new(items), list_chunks[1], &mut self.list_state);
    }

    fn draw_detail(&mut self, f: &mut Frame, area: Rect) {
        let Some(entry) = self.selected_entry().cloned() else {
            self.page = TuiPage::Discover;
            return;
        };
        let compat = evaluate_index_entry(&self.host, &entry);
        let compat_color = match compat.level {
            CompatLevel::Compatible => Color::Green,
            CompatLevel::Partial => ORANGE,
            CompatLevel::Incompatible => Color::Red,
        };

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(6), Constraint::Length(3)])
            .split(area);

        let mut lines = vec![
            Line::from(vec![
                Span::styled(
                    entry.name.clone(),
                    Style::default().fg(ORANGE).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("  by @{}", entry.author.github),
                    Style::default().fg(Color::Gray),
                ),
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled("Desktop Part:  ", Style::default().fg(Color::DarkGray)),
                Span::raw(format!(
                    "{} · WM: {} · Display: {} · Style: {}",
                    entry.category, entry.wm, entry.display_server, entry.theme_style
                )),
            ]),
            Line::from(vec![
                Span::styled("GitHub Link:   ", Style::default().fg(Color::DarkGray)),
                Span::styled(
                    entry.source.repo.clone(),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::UNDERLINED),
                ),
            ]),
            Line::from(vec![
                Span::styled("Pinned Commit: ", Style::default().fg(Color::DarkGray)),
                Span::raw(entry.source.ref_short()),
            ]),
            Line::from(""),
            Line::from(Span::styled(
                "Description:",
                Style::default().fg(Color::DarkGray).add_modifier(Modifier::BOLD),
            )),
            Line::from(entry.summary.clone()),
            Line::from(""),
            Line::from(vec![
                Span::styled("OS Compatibility: ", Style::default().fg(Color::DarkGray)),
                Span::styled(
                    format!("{} ({})", compat.level.label(), self.host.os_version_label()),
                    Style::default().fg(compat_color).add_modifier(Modifier::BOLD),
                ),
            ]),
        ];
        for reason in &compat.reasons {
            lines.push(Line::from(vec![
                Span::styled("  • ", Style::default().fg(compat_color)),
                Span::raw(reason.clone()),
            ]));
        }

        f.render_widget(
            Paragraph::new(lines).wrap(Wrap { trim: true }).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(ORANGE))
                    .title(format!(" {} ", entry.id)),
            ),
            chunks[0],
        );

        // Action buttons row: [ Install ] [ Back (Esc) ]
        let btns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(20),
                Constraint::Length(2),
                Constraint::Length(18),
                Constraint::Min(0),
            ])
            .split(chunks[1]);
        self.btn_primary = btns[0];
        self.btn_secondary = btns[2];

        f.render_widget(
            Paragraph::new("  Install (Enter)  ")
                .style(Style::default().fg(Color::Black).bg(ORANGE).add_modifier(Modifier::BOLD))
                .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(ORANGE))),
            btns[0],
        );
        f.render_widget(
            Paragraph::new("   Back (Esc)   ")
                .style(Style::default().fg(Color::White))
                .block(Block::default().borders(Borders::ALL)),
            btns[2],
        );
    }

    fn draw_install_guide(&mut self, f: &mut Frame, area: Rect) {
        let Some(entry) = self.selected_entry().cloned() else {
            self.page = TuiPage::Discover;
            return;
        };
        let mode_label = if self.install_use_link {
            "Symlink (--link)"
        } else {
            "Copy (Recommended)"
        };

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(6), Constraint::Length(3)])
            .split(area);

        let lines = vec![
            Line::from(Span::styled(
                format!("Ready to install: {} ({})", entry.name, entry.id),
                Style::default().fg(ORANGE).add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from("Before anything changes, zerotsoa guarantees:"),
            Line::from("  1. Verifies pinned commit SHA & config SHA-256."),
            Line::from("  2. Backs up every existing dotfile into ~/.local/state/0xtsoa/store/ (BLAKE3 verified)."),
            Line::from("  3. Keeps conflicting files unless you approve replacing them."),
            Line::from("  4. One-command undo anytime with `zerotsoa rollback` or the Installed page."),
            Line::from(""),
            Line::from(vec![
                Span::styled("Deployment mode (press 'm' or Tab to toggle): ", Style::default().fg(Color::DarkGray)),
                Span::styled(mode_label, Style::default().fg(ORANGE).add_modifier(Modifier::BOLD)),
            ]),
        ];

        f.render_widget(
            Paragraph::new(lines).wrap(Wrap { trim: true }).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(ORANGE))
                    .title(" Guided Safe Install "),
            ),
            chunks[0],
        );

        let btns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(24),
                Constraint::Length(2),
                Constraint::Length(24),
                Constraint::Min(0),
            ])
            .split(chunks[1]);
        self.btn_primary = btns[0];
        self.btn_secondary = btns[2];

        f.render_widget(
            Paragraph::new(" Confirm Install (Enter)")
                .style(Style::default().fg(Color::Black).bg(ORANGE).add_modifier(Modifier::BOLD))
                .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(ORANGE))),
            btns[0],
        );
        f.render_widget(
            Paragraph::new("  Dry-Run Preview (d)  ")
                .style(Style::default().fg(Color::White))
                .block(Block::default().borders(Borders::ALL)),
            btns[2],
        );
    }

    fn draw_installed(&mut self, f: &mut Frame, area: Rect) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(5), Constraint::Length(3)])
            .split(area);
        self.list_rect = chunks[0];

        let block = Block::default().borders(Borders::ALL).title(format!(
            " Installed Ricing ({}) ",
            self.lock.entries.len()
        ));
        let inner = block.inner(chunks[0]);
        f.render_widget(block, chunks[0]);

        if self.lock.entries.is_empty() {
            f.render_widget(
                Paragraph::new("No setups installed via zerotsoa yet. Go to Discover (F1) to browse."),
                inner,
            );
        } else {
            let list_chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Length(1), Constraint::Min(1)])
                .split(inner);

            f.render_widget(
                Paragraph::new(format!(
                    "    {:<30} | {:<8} | {:<7} | DRIFT",
                    "ENTRY", "MODE", "FILES"
                ))
                .style(Style::default().fg(Color::DarkGray).add_modifier(Modifier::BOLD)),
                list_chunks[0],
            );

            let items: Vec<ListItem> = self
                .lock
                .entries
                .iter()
                .enumerate()
                .map(|(i, (id, entry))| {
                    let is_sel = i == self.installed_selected;
                    let mark = if is_sel { '*' } else { ' ' };
                    let drifts = check_entry_drift(&self.paths, entry);
                    let modified = drifts
                        .iter()
                        .filter(|d| d.state == DriftState::Modified)
                        .count();
                    let status = if modified == 0 {
                        "clean".to_string()
                    } else {
                        format!("{modified} modified")
                    };
                    let row = format!(
                        "[{mark}] {:<30} | {:<8} | {:<7} | {status}",
                        truncate(id, 30),
                        format!("{:?}", entry.strategy).to_lowercase(),
                        entry.files.len()
                    );
                    if is_sel {
                        ListItem::new(row)
                            .style(Style::default().fg(ORANGE).add_modifier(Modifier::BOLD))
                    } else {
                        ListItem::new(row)
                    }
                })
                .collect();

            f.render_stateful_widget(List::new(items), list_chunks[1], &mut self.installed_state);
        }

        let btns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(26),
                Constraint::Length(2),
                Constraint::Length(22),
                Constraint::Min(0),
            ])
            .split(chunks[1]);
        self.btn_primary = btns[0];
        self.btn_secondary = btns[2];

        f.render_widget(
            Paragraph::new(" Uninstall Selected (u) ")
                .style(Style::default().fg(Color::Black).bg(ORANGE).add_modifier(Modifier::BOLD))
                .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(ORANGE))),
            btns[0],
        );
        f.render_widget(
            Paragraph::new("  Uninstall All (a)  ")
                .style(Style::default().fg(Color::Red).add_modifier(Modifier::BOLD))
                .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Red))),
            btns[2],
        );
    }

    fn draw_compat(&mut self, f: &mut Frame, area: Rect) {
        let mut compat_n = 0usize;
        let mut partial_n = 0usize;
        let mut incompat_n = 0usize;
        for e in &self.index.entries {
            match evaluate_index_entry(&self.host, e).level {
                CompatLevel::Compatible => compat_n += 1,
                CompatLevel::Partial => partial_n += 1,
                CompatLevel::Incompatible => incompat_n += 1,
            }
        }

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(6), Constraint::Length(3)])
            .split(area);

        let lines = vec![
            Line::from(Span::styled(
                "Compatibility Detector Bot",
                Style::default().fg(ORANGE).add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(format!("OS Name & Version: {}", self.host.os_version_label())),
            Line::from(format!("System Summary:    {}", self.host.description_line())),
            Line::from(format!(
                "Package Managers:  {}",
                if self.host.package_managers.is_empty() {
                    "none".to_string()
                } else {
                    self.host.package_managers.join(", ")
                }
            )),
            Line::from(""),
            Line::from(vec![
                Span::styled(format!("  Compatible:   {compat_n}"), Style::default().fg(Color::Green)),
                Span::raw("   "),
                Span::styled(format!("Partial: {partial_n}"), Style::default().fg(ORANGE)),
                Span::raw("   "),
                Span::styled(format!("Incompatible: {incompat_n}"), Style::default().fg(Color::Red)),
            ]),
        ];

        f.render_widget(
            Paragraph::new(lines).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(ORANGE))
                    .title(" Laptop Compatibility Report "),
            ),
            chunks[0],
        );

        let btns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(32), Constraint::Min(0)])
            .split(chunks[1]);
        self.btn_primary = btns[0];

        f.render_widget(
            Paragraph::new(" Browse Compatible Ricing (Enter)")
                .style(Style::default().fg(Color::Black).bg(ORANGE).add_modifier(Modifier::BOLD))
                .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(ORANGE))),
            btns[0],
        );
    }

    fn draw_footer(&mut self, f: &mut Frame, area: Rect) {
        // Persistent footer on EVERY page: OS version + navigation & Quit buttons
        let os_lbl = format!(" OS: {} ", self.host.os_version_label());
        let disc_lbl = " [ Discover (F1) ] ";
        let inst_lbl = format!(" [ Installed: {} (F5) ] ", self.lock.entries.len());
        let comp_lbl = " [ Compat (F6) ] ";
        let quit_lbl = " [ Quit (Esc) ] ";

        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Min(os_lbl.len() as u16),
                Constraint::Length(disc_lbl.len() as u16),
                Constraint::Length(1),
                Constraint::Length(inst_lbl.len() as u16),
                Constraint::Length(1),
                Constraint::Length(comp_lbl.len() as u16),
                Constraint::Length(1),
                Constraint::Length(quit_lbl.len() as u16),
            ])
            .split(area);

        self.btn_discover = cols[1];
        self.btn_installed = cols[3];
        self.btn_compat = cols[5];
        self.btn_quit = cols[7];

        f.render_widget(
            Paragraph::new(Span::styled(
                os_lbl,
                Style::default().fg(Color::Black).bg(Color::Gray),
            )),
            cols[0],
        );

        let nav_style = |active: bool| {
            if active {
                Style::default().fg(Color::Black).bg(ORANGE).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White).bg(Color::DarkGray)
            }
        };

        f.render_widget(
            Paragraph::new(disc_lbl).style(nav_style(matches!(
                self.page,
                TuiPage::Discover | TuiPage::Detail | TuiPage::InstallGuide
            ))),
            cols[1],
        );
        f.render_widget(
            Paragraph::new(inst_lbl).style(nav_style(self.page == TuiPage::Installed)),
            cols[3],
        );
        f.render_widget(
            Paragraph::new(comp_lbl).style(nav_style(self.page == TuiPage::Compat)),
            cols[5],
        );
        f.render_widget(
            Paragraph::new(quit_lbl)
                .style(Style::default().fg(Color::Black).bg(ORANGE).add_modifier(Modifier::BOLD)),
            cols[7],
        );
    }
}

trait ShortRef {
    fn ref_short(&self) -> String;
}

impl ShortRef for zerotsoa_core::registry::ApiV1Source {
    fn ref_short(&self) -> String {
        self.git_ref.chars().take(12).collect()
    }
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else if max_chars > 3 {
        let head: String = s.chars().take(max_chars - 3).collect();
        format!("{head}...")
    } else {
        s.chars().take(max_chars).collect()
    }
}

/// Launch the full-screen beginner-friendly guided terminal interface.
pub fn run_guided_tui(
    index: ApiV1Index,
    host: HostProfile,
    paths: ZeroTsoaPaths,
    lock: Lockfile,
    only_compatible: bool,
) -> io::Result<TuiAction> {
    let mut app = GuidedTuiApp::new(index, host, paths, lock, only_compatible);

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let action = loop {
        terminal.draw(|f| app.draw(f))?;
        if event::poll(Duration::from_millis(100))? {
            match event::read()? {
                Event::Key(key) => {
                    if let Some(act) = app.handle_key(key) {
                        break act;
                    }
                }
                Event::Mouse(mouse) => {
                    if let Some(act) = app.handle_mouse(mouse) {
                        break act;
                    }
                }
                _ => {}
            }
        }
    };

    let _ = disable_raw_mode();
    let _ = execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    );
    let _ = terminal.show_cursor();
    Ok(action)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use zerotsoa_core::registry::{ApiV1Author, ApiV1Source};

    fn sample_index() -> ApiV1Index {
        ApiV1Index {
            api_version: 1,
            registry: "https://0xtsoa.dev".to_string(),
            count: 1,
            entries: vec![ApiV1IndexEntry {
                id: "alice/hypr".to_string(),
                name: "Alice Hypr".to_string(),
                author: ApiV1Author {
                    name: "alice".to_string(),
                    github: "alice".to_string(),
                    verified: true,
                },
                summary: "Clean beginner Hyprland setup".to_string(),
                license: "MIT".to_string(),
                category: "dotfiles".to_string(),
                wm: "hyprland".to_string(),
                distros: vec!["any".to_string()],
                theme_style: "nord".to_string(),
                display_server: "wayland".to_string(),
                tags: vec!["waybar".to_string()],
                source: ApiV1Source {
                    repo: "https://github.com/alice/hypr".to_string(),
                    git_ref: "a".repeat(40),
                },
                version: None,
                updated_at: "2026-10-19".to_string(),
                tier: Some(1),
                difficulty: Some("easy".to_string()),
                install_reviewed: true,
                votes: 42,
                stars: 120,
                config_path: "/configs/alice/hypr/config.json".to_string(),
                config_sha256: "0".repeat(64),
            }],
        }
    }

    #[test]
    fn guided_tui_navigates_discover_detail_install_and_esc() {
        let host = HostProfile::simulated("ubuntu", "wayland");
        let paths = ZeroTsoaPaths::for_testing(&PathBuf::from("/tmp/test-home"));
        let mut app = GuidedTuiApp::new(sample_index(), host, paths, Lockfile::default(), true);

        assert_eq!(app.page, TuiPage::Discover);
        // Enter -> Detail
        assert_eq!(app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)), None);
        assert_eq!(app.page, TuiPage::Detail);
        // Enter -> Guided Install
        assert_eq!(app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)), None);
        assert_eq!(app.page, TuiPage::InstallGuide);
        // Press 'd' -> Dry-run install action
        assert_eq!(
            app.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE)),
            Some(TuiAction::Install {
                id: "alice/hypr".to_string(),
                dry_run: true,
                link: false
            })
        );
        // Esc backs out step-by-step: InstallGuide -> Detail -> Discover -> Quit
        assert_eq!(app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)), None);
        assert_eq!(app.page, TuiPage::Detail);
        assert_eq!(app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)), None);
        assert_eq!(app.page, TuiPage::Discover);
        assert_eq!(
            app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            Some(TuiAction::Quit)
        );
    }
}
