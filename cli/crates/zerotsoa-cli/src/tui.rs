use std::io;
use std::time::Duration;

use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Frame;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use zerotsoa_core::compat::{CompatLevel, HostProfile, evaluate_index_entry};
use zerotsoa_core::lockfile::{DriftState, Lockfile, check_entry_drift};
use zerotsoa_core::paths::ZeroTsoaPaths;
use zerotsoa_core::registry::{ApiV1Index, ApiV1IndexEntry, SearchFilter, SearchSort, search_entries};

use crate::banner;
use crate::theme;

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
    pub offline_notice: Option<String>,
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
    btn_quit_action: Rect,
    btn_quit_footer: Rect,
}

impl GuidedTuiApp {
    pub fn new(
        index: ApiV1Index,
        host: HostProfile,
        paths: ZeroTsoaPaths,
        lock: Lockfile,
        offline_notice: Option<String>,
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
            offline_notice,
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
            btn_quit_action: Rect::default(),
            btn_quit_footer: Rect::default(),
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

    fn reset_selection(&mut self) {
        let len = self.filtered_entries().len();
        self.selected = 0;
        *self.list_state.offset_mut() = 0;
        self.list_state.select(if len == 0 { None } else { Some(0) });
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
        self.reset_selection();
    }

    fn cycle_type(&mut self) {
        self.type_idx = (self.type_idx + 1) % TYPE_CYCLE.len();
        self.reset_selection();
    }

    fn cycle_sort(&mut self) {
        self.sort = match self.sort {
            SearchSort::Votes => SearchSort::Stars,
            SearchSort::Stars => SearchSort::Updated,
            SearchSort::Updated => SearchSort::Votes,
        };
        self.reset_selection();
    }

    pub fn format_discover_row(entry: &ApiV1IndexEntry, is_selected: bool) -> String {
        let mark = if is_selected { '*' } else { ' ' };
        let name = truncate(&entry.name, 26);
        let cat = truncate(&entry.category, 12);
        let desc = truncate(&entry.summary, 48);
        format!("[{mark}] {name:<26} | {cat:<12} | {:<10} | {desc}", entry.updated_at)
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Option<TuiAction> {
        if key.kind != KeyEventKind::Press {
            return None;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Some(TuiAction::Quit);
        }
        // Esc quits immediately from EVERY page (consistent with `[ Quit (Esc) ]`)
        if key.code == KeyCode::Esc {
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
                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.query.clear();
                    self.reset_selection();
                }
                KeyCode::Backspace => {
                    self.query.pop();
                    self.reset_selection();
                }
                KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.query.push(c);
                    self.reset_selection();
                }
                _ => {}
            },
            TuiPage::Detail => match key.code {
                KeyCode::Backspace | KeyCode::Left | KeyCode::Char('b') | KeyCode::Char('/') => {
                    self.page = TuiPage::Discover;
                }
                KeyCode::Char('q') => return Some(TuiAction::Quit),
                KeyCode::Char('o') => {
                    if let Some(entry) = self.selected_entry() {
                        open_url_detached(&entry.source.repo);
                    }
                }
                KeyCode::Enter | KeyCode::Char('i') if self.selected_entry().is_some() => {
                    self.page = TuiPage::InstallGuide;
                }
                _ => {}
            },
            TuiPage::InstallGuide => match key.code {
                KeyCode::Backspace | KeyCode::Left | KeyCode::Char('b') => {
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
                KeyCode::Backspace | KeyCode::Left | KeyCode::Char('b') => {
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
                KeyCode::Backspace | KeyCode::Left | KeyCode::Enter | KeyCode::Char('b') => {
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
                // Quit buttons (footer or action bar) always quit immediately
                if inside(self.btn_quit_footer) || inside(self.btn_quit_action) {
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
                            let offset_y = row.saturating_sub(self.list_rect.y + 2) as usize;
                            let idx = self.list_state.offset() + offset_y;
                            if idx < self.filtered_entries().len() {
                                self.selected = idx;
                                self.list_state.select(Some(idx));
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
                            self.reset_selection();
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
        self.filter_rect = Rect::default();
        self.type_rect = Rect::default();
        self.sort_rect = Rect::default();
        self.list_rect = Rect::default();
        self.btn_primary = Rect::default();
        self.btn_secondary = Rect::default();
        self.btn_quit_action = Rect::default();
        self.btn_quit_footer = Rect::default();

        let show_logo = area.height >= 26;
        let top_h = if show_logo { 8 } else { 3 };
        let warn_h = if self.offline_notice.is_some() { 1 } else { 0 };

        let root = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(top_h),  // BD-Brick logo + 2-line OS header
                Constraint::Length(warn_h), // Optional offline / connection-lost banner
                Constraint::Length(1),      // Beginner guided step bar
                Constraint::Min(8),         // Active page body
                Constraint::Length(1),      // Persistent footer: OS version + page buttons
            ])
            .split(area);

        self.draw_header(f, root[0], show_logo);
        if let Some(msg) = &self.offline_notice {
            f.render_widget(
                Paragraph::new(format!(" ! {msg} ")).style(theme::offline_banner()),
                root[1],
            );
        }
        self.draw_steps_bar(f, root[2]);

        match self.page {
            TuiPage::Discover => self.draw_discover(f, root[3]),
            TuiPage::Detail => self.draw_detail(f, root[3]),
            TuiPage::InstallGuide => self.draw_install_guide(f, root[3]),
            TuiPage::Installed => self.draw_installed(f, root[3]),
            TuiPage::Compat => self.draw_compat(f, root[3]),
        }

        self.draw_footer(f, root[4]);
    }

    fn draw_header(&self, f: &mut Frame, area: Rect, show_logo: bool) {
        let os_lines = vec![
            Line::from(vec![
                Span::styled("OS: ", theme::label()),
                Span::styled(self.host.os_version_label(), theme::selected_row()),
            ]),
            Line::from(Span::styled(self.host.description_line(), theme::text())),
        ];

        if show_logo {
            let cols = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Length(62), Constraint::Min(20)])
                .split(area);

            let logo_spans: Vec<Line> = self
                .logo_lines
                .iter()
                .map(|l| Line::from(Span::styled(l.clone(), theme::text())))
                .collect();
            f.render_widget(Paragraph::new(logo_spans), cols[0]);

            let info = Paragraph::new(os_lines).wrap(Wrap { trim: true }).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(theme::border())
                    .title(Line::from(vec![
                        Span::styled(" Detected Laptop ", theme::label()),
                        Span::styled(
                            format!(" BETA v{} ", env!("CARGO_PKG_VERSION")),
                            theme::badge_beta(),
                        ),
                        Span::raw(" "),
                    ])),
            );
            f.render_widget(info, cols[1]);
        } else {
            let info = Paragraph::new(os_lines).block(
                Block::default()
                    .borders(Borders::BOTTOM)
                    .border_style(theme::border())
                    .title(Line::from(vec![
                        Span::styled(" 0xTsoa ", theme::selected_row()),
                        Span::styled(
                            format!(" BETA v{} ", env!("CARGO_PKG_VERSION")),
                            theme::badge_beta(),
                        ),
                        Span::raw(" "),
                    ])),
            );
            f.render_widget(info, area);
        }
    }

    fn draw_steps_bar(&self, f: &mut Frame, area: Rect) {
        let step1 = if self.page == TuiPage::Discover {
            theme::step_active()
        } else {
            theme::step_inactive()
        };
        let step2 = if self.page == TuiPage::Detail {
            theme::step_active()
        } else {
            theme::step_inactive()
        };
        let step3 = if self.page == TuiPage::InstallGuide {
            theme::step_active()
        } else {
            theme::step_inactive()
        };

        let line = Line::from(vec![
            Span::styled(" 1. Discover & Filter ", step1),
            Span::styled(" ──▶ ", theme::label()),
            Span::styled(" 2. Inspect & Compatibility ", step2),
            Span::styled(" ──▶ ", theme::label()),
            Span::styled(" 3. Safe Install ", step3),
        ]);
        f.render_widget(Paragraph::new(line), area);
    }

    fn draw_discover(&mut self, f: &mut Frame, area: Rect) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(3), Constraint::Min(5)])
            .split(area);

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
            Span::styled(" > ", theme::selected_row()),
            Span::styled(&self.query, theme::text()),
            Span::styled("█", theme::selected_row()),
        ]))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(theme::border_active())
                .title(Span::styled(" Search (type to filter, Ctrl+U clear) ", theme::label())),
        );
        f.render_widget(search_box, bar[0]);

        f.render_widget(
            Paragraph::new(format!(" {}", self.current_filter_label()))
                .style(theme::text())
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(theme::border())
                        .title(Span::styled(" Filter (Tab) ", theme::label())),
                ),
            bar[1],
        );
        f.render_widget(
            Paragraph::new(format!(" {}", self.current_type_label()))
                .style(theme::text())
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(theme::border())
                        .title(Span::styled(" Type (F3) ", theme::label())),
                ),
            bar[2],
        );
        f.render_widget(
            Paragraph::new(format!(" {}", self.current_sort_label()))
                .style(theme::text())
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(theme::border())
                        .title(Span::styled(" Sort (F4) ", theme::label())),
                ),
            bar[3],
        );

        let entries = self.filtered_entries();
        let list_block = Block::default()
            .borders(Borders::ALL)
            .border_style(theme::border())
            .title(Span::styled(
                format!(" Available Ricing ({}) — Click or Enter to inspect ", entries.len()),
                theme::label(),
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
            .style(theme::label()),
            list_chunks[0],
        );

        if entries.is_empty() {
            f.render_widget(
                Paragraph::new(
                    "  No matching setups. Press Ctrl+U to clear search or Tab to toggle Filter.",
                )
                .style(theme::text()),
                list_chunks[1],
            );
        } else {
            let items: Vec<ListItem> = entries
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    let is_sel = i == self.selected;
                    let text = Self::format_discover_row(e, is_sel);
                    if is_sel {
                        ListItem::new(text).style(theme::selected_row())
                    } else {
                        ListItem::new(text).style(theme::text())
                    }
                })
                .collect();

            f.render_stateful_widget(List::new(items), list_chunks[1], &mut self.list_state);
        }
    }

    fn draw_detail(&mut self, f: &mut Frame, area: Rect) {
        let Some(entry) = self.selected_entry().cloned() else {
            self.page = TuiPage::Discover;
            return;
        };
        let compat = evaluate_index_entry(&self.host, &entry);
        let compat_style = match compat.level {
            CompatLevel::Compatible => theme::status_ok(),
            CompatLevel::Partial => theme::status_warn(),
            CompatLevel::Incompatible => theme::status_err(),
        };

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(6), Constraint::Length(3)])
            .split(area);

        let mut lines = vec![
            Line::from(vec![
                Span::styled(entry.name.clone(), theme::selected_row()),
                Span::styled(format!("  by @{}", entry.author.github), theme::text()),
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled("Desktop Part:  ", theme::label()),
                Span::styled(
                    format!(
                        "{} · WM: {} · Display: {} · Style: {}",
                        entry.category, entry.wm, entry.display_server, entry.theme_style
                    ),
                    theme::text(),
                ),
            ]),
            Line::from(vec![
                Span::styled("GitHub Link:   ", theme::label()),
                Span::styled(entry.source.repo.clone(), theme::link()),
                Span::styled("  (press 'o' to open)", theme::label()),
            ]),
            Line::from(vec![
                Span::styled("Pinned Commit: ", theme::label()),
                Span::styled(entry.source.ref_short(), theme::text()),
            ]),
            Line::from(""),
            Line::from(Span::styled("Description:", theme::label())),
            Line::from(Span::styled(entry.summary.clone(), theme::text())),
            Line::from(""),
            Line::from(vec![
                Span::styled("OS Compatibility: ", theme::label()),
                Span::styled(
                    format!("{} ({})", compat.level.label(), self.host.os_version_label()),
                    compat_style,
                ),
            ]),
        ];
        for reason in &compat.reasons {
            lines.push(Line::from(vec![
                Span::styled("  • ", compat_style),
                Span::styled(reason.clone(), theme::text()),
            ]));
        }

        f.render_widget(
            Paragraph::new(lines).wrap(Wrap { trim: true }).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(theme::border_active())
                    .title(Span::styled(format!(" {} ", entry.id), theme::label())),
            ),
            chunks[0],
        );

        let btns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(21),
                Constraint::Length(2),
                Constraint::Length(17),
                Constraint::Length(2),
                Constraint::Length(17),
                Constraint::Min(0),
            ])
            .split(chunks[1]);
        self.btn_primary = btns[0];
        self.btn_secondary = btns[2];
        self.btn_quit_action = btns[4];

        f.render_widget(
            Paragraph::new("  Install (Enter)  ")
                .style(theme::btn_primary())
                .block(Block::default().borders(Borders::ALL).border_style(theme::border_active())),
            btns[0],
        );
        f.render_widget(
            Paragraph::new("  Back (Bksp)  ")
                .style(theme::btn_secondary())
                .block(Block::default().borders(Borders::ALL).border_style(theme::border())),
            btns[2],
        );
        f.render_widget(
            Paragraph::new("  Quit (Esc)   ")
                .style(theme::btn_danger())
                .block(Block::default().borders(Borders::ALL).border_style(theme::border())),
            btns[4],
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
                theme::selected_row(),
            )),
            Line::from(""),
            Line::from(Span::styled("Before anything changes, zerotsoa guarantees:", theme::label())),
            Line::from(Span::styled("  1. Verifies pinned commit SHA & config SHA-256.", theme::text())),
            Line::from(Span::styled(
                "  2. Backs up every existing dotfile into ~/.local/state/0xtsoa/store/ (BLAKE3 verified).",
                theme::text(),
            )),
            Line::from(Span::styled(
                "  3. Keeps conflicting files unless you approve replacing them.",
                theme::text(),
            )),
            Line::from(Span::styled(
                "  4. One-command undo anytime with `zerotsoa rollback` or the Installed page.",
                theme::text(),
            )),
            Line::from(""),
            Line::from(vec![
                Span::styled("Deployment mode (press 'm' or Tab to toggle): ", theme::label()),
                Span::styled(mode_label, theme::selected_row()),
            ]),
        ];

        f.render_widget(
            Paragraph::new(lines).wrap(Wrap { trim: true }).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(theme::border_active())
                    .title(Span::styled(" Guided Safe Install ", theme::label())),
            ),
            chunks[0],
        );

        let btns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(25),
                Constraint::Length(2),
                Constraint::Length(24),
                Constraint::Length(2),
                Constraint::Length(17),
                Constraint::Min(0),
            ])
            .split(chunks[1]);
        self.btn_primary = btns[0];
        self.btn_secondary = btns[2];
        self.btn_quit_action = btns[4];

        f.render_widget(
            Paragraph::new(" Confirm Install (Enter)")
                .style(theme::btn_primary())
                .block(Block::default().borders(Borders::ALL).border_style(theme::border_active())),
            btns[0],
        );
        f.render_widget(
            Paragraph::new("  Dry-Run Preview (d)  ")
                .style(theme::btn_secondary())
                .block(Block::default().borders(Borders::ALL).border_style(theme::border())),
            btns[2],
        );
        f.render_widget(
            Paragraph::new("  Quit (Esc)   ")
                .style(theme::btn_danger())
                .block(Block::default().borders(Borders::ALL).border_style(theme::border())),
            btns[4],
        );
    }

    fn draw_installed(&mut self, f: &mut Frame, area: Rect) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(5), Constraint::Length(3)])
            .split(area);
        self.list_rect = chunks[0];

        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(theme::border())
            .title(Span::styled(
                format!(" Installed Ricing ({}) — Local & Available Offline ", self.lock.entries.len()),
                theme::label(),
            ));
        let inner = block.inner(chunks[0]);
        f.render_widget(block, chunks[0]);

        if self.lock.entries.is_empty() {
            f.render_widget(
                Paragraph::new(
                    "  No setups installed via zerotsoa yet. Go to Discover (F1) to browse.",
                )
                .style(theme::text()),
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
                .style(theme::label()),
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
                        ListItem::new(row).style(theme::selected_row())
                    } else {
                        ListItem::new(row).style(theme::text())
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
                .style(theme::btn_primary())
                .block(Block::default().borders(Borders::ALL).border_style(theme::border_active())),
            btns[0],
        );
        f.render_widget(
            Paragraph::new("  Uninstall All (a)  ")
                .style(theme::btn_danger())
                .block(Block::default().borders(Borders::ALL).border_style(theme::border())),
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
            Line::from(Span::styled("Compatibility Detector Bot", theme::selected_row())),
            Line::from(""),
            Line::from(vec![
                Span::styled("OS Name & Version: ", theme::label()),
                Span::styled(self.host.os_version_label(), theme::text()),
            ]),
            Line::from(vec![
                Span::styled("System Summary:    ", theme::label()),
                Span::styled(self.host.description_line(), theme::text()),
            ]),
            Line::from(vec![
                Span::styled("Package Managers:  ", theme::label()),
                Span::styled(
                    if self.host.package_managers.is_empty() {
                        "none".to_string()
                    } else {
                        self.host.package_managers.join(", ")
                    },
                    theme::text(),
                ),
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled(format!("  Compatible: {compat_n}"), theme::status_ok()),
                Span::raw("   "),
                Span::styled(format!("Partial: {partial_n}"), theme::status_warn()),
                Span::raw("   "),
                Span::styled(format!("Incompatible: {incompat_n}"), theme::status_err()),
            ]),
        ];

        f.render_widget(
            Paragraph::new(lines).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(theme::border_active())
                    .title(Span::styled(" Laptop Compatibility Report ", theme::label())),
            ),
            chunks[0],
        );

        let btns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(34), Constraint::Min(0)])
            .split(chunks[1]);
        self.btn_primary = btns[0];

        f.render_widget(
            Paragraph::new(" Browse Compatible Ricing (Enter)")
                .style(theme::btn_primary())
                .block(Block::default().borders(Borders::ALL).border_style(theme::border_active())),
            btns[0],
        );
    }

    fn draw_footer(&mut self, f: &mut Frame, area: Rect) {
        let os_lbl = format!(" OS: {} ", self.host.os_version_label());
        let disc_lbl = "[ Discover (F1) ]";
        let inst_lbl = format!("[ Installed: {} (F5) ]", self.lock.entries.len());
        let comp_lbl = "[ Compat (F6) ]";
        let quit_lbl = "[ Quit (Esc) ]";

        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Min(10),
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
        self.btn_quit_footer = cols[7];

        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(" BETA ", theme::badge_beta()),
                Span::raw(" "),
                Span::styled(os_lbl, theme::badge_os()),
            ])),
            cols[0],
        );

        let nav_style = |active: bool| {
            if active {
                theme::btn_primary()
            } else {
                theme::btn_secondary()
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
            Paragraph::new(quit_lbl).style(theme::btn_danger()),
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

fn open_url_detached(url: &str) {
    let _ = std::process::Command::new("xdg-open")
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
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
    offline_notice: Option<String>,
    only_compatible: bool,
) -> io::Result<TuiAction> {
    let mut app = GuidedTuiApp::new(index, host, paths, lock, offline_notice, only_compatible);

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
    fn guided_tui_search_back_and_esc_quit_from_every_page() {
        let host = HostProfile::simulated("ubuntu", "wayland");
        let paths = ZeroTsoaPaths::for_testing(&PathBuf::from("/tmp/test-home"));
        let mut app = GuidedTuiApp::new(
            sample_index(),
            host,
            paths,
            Lockfile::default(),
            None,
            true,
        );

        // Typing filters immediately and resets selection
        for ch in "hypr".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        assert_eq!(app.filtered_entries().len(), 1);

        // Enter -> Detail -> Enter -> InstallGuide -> Backspace -> Detail -> Esc quits!
        assert_eq!(app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)), None);
        assert_eq!(app.page, TuiPage::Detail);
        assert_eq!(app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)), None);
        assert_eq!(app.page, TuiPage::InstallGuide);
        assert_eq!(app.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE)), None);
        assert_eq!(app.page, TuiPage::Detail);
        assert_eq!(
            app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            Some(TuiAction::Quit)
        );

        // Simulated mouse click on Quit footer button quits immediately
        app.btn_quit_footer = Rect::new(66, 23, 14, 1);
        let click_quit = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 70,
            row: 23,
            modifiers: KeyModifiers::NONE,
        };
        assert_eq!(app.handle_mouse(click_quit), Some(TuiAction::Quit));
    }
}
