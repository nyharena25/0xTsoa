use std::io;
use std::time::Duration;

use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use crossterm::execute;
use crossterm::terminal::{disable_raw_mode, enable_raw_mode};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::{Frame, Terminal, TerminalOptions, Viewport};
use zerotsoa_core::compat::{CompatLevel, HostProfile, evaluate_index_entry};
use zerotsoa_core::registry::{ApiV1Index, ApiV1IndexEntry, SearchFilter, SearchSort, search_entries};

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
pub enum SearchView {
    List,
    Detail,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchOutcome {
    Quit,
    Install(String),
}

/// Interactive state for the compact `zerotsoa search` interface:
/// shows only `[search bar] | filter | type | sort |`, live results, and OS footer.
pub struct CompactSearchApp {
    pub index: ApiV1Index,
    pub host: HostProfile,
    pub offline_notice: Option<String>,
    pub query: String,
    pub only_compatible: bool,
    pub type_idx: usize,
    pub sort: SearchSort,
    pub selected: usize,
    pub view: SearchView,
    pub list_state: ListState,
    // Hitbox rectangles for mouse clicks
    filter_rect: Rect,
    type_rect: Rect,
    sort_rect: Rect,
    list_rect: Rect,
    install_btn_rect: Rect,
    back_btn_rect: Rect,
    quit_action_rect: Rect,
    quit_footer_rect: Rect,
}

impl CompactSearchApp {
    pub fn new(
        index: ApiV1Index,
        host: HostProfile,
        offline_notice: Option<String>,
        initial_query: Option<String>,
        initial_type: Option<String>,
        initial_sort: SearchSort,
        only_compatible: bool,
    ) -> Self {
        let type_idx = initial_type
            .as_deref()
            .and_then(|t| {
                TYPE_CYCLE
                    .iter()
                    .position(|c| c.is_some_and(|v| v.eq_ignore_ascii_case(t)))
            })
            .unwrap_or(0);
        let mut list_state = ListState::default();
        list_state.select(Some(0));
        Self {
            index,
            host,
            offline_notice,
            query: initial_query.unwrap_or_default(),
            only_compatible,
            type_idx,
            sort: initial_sort,
            selected: 0,
            view: SearchView::List,
            list_state,
            filter_rect: Rect::default(),
            type_rect: Rect::default(),
            sort_rect: Rect::default(),
            list_rect: Rect::default(),
            install_btn_rect: Rect::default(),
            back_btn_rect: Rect::default(),
            quit_action_rect: Rect::default(),
            quit_footer_rect: Rect::default(),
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

    fn reset_selection(&mut self) {
        let len = self.filtered_entries().len();
        self.selected = 0;
        *self.list_state.offset_mut() = 0;
        self.list_state.select(if len == 0 { None } else { Some(0) });
    }

    pub fn cycle_filter(&mut self) {
        self.only_compatible = !self.only_compatible;
        self.reset_selection();
    }

    pub fn cycle_type(&mut self) {
        self.type_idx = (self.type_idx + 1) % TYPE_CYCLE.len();
        self.reset_selection();
    }

    pub fn cycle_sort(&mut self) {
        self.sort = match self.sort {
            SearchSort::Votes => SearchSort::Stars,
            SearchSort::Stars => SearchSort::Updated,
            SearchSort::Updated => SearchSort::Votes,
        };
        self.reset_selection();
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

    pub fn move_down(&mut self) {
        let len = self.filtered_entries().len();
        if len > 0 {
            self.selected = (self.selected + 1) % len;
            self.list_state.select(Some(self.selected));
        }
    }

    pub fn move_up(&mut self) {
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

    pub fn selected_entry(&self) -> Option<&ApiV1IndexEntry> {
        self.filtered_entries().get(self.selected).copied()
    }

    /// Format a single list line: `[ ] Name | Type | Start Date | Description`
    /// with `*` inside `[ ]` when focused.
    pub fn format_row(entry: &ApiV1IndexEntry, is_selected: bool) -> String {
        let mark = if is_selected { '*' } else { ' ' };
        let name = truncate_str(&entry.name, 26);
        let cat = truncate_str(&entry.category, 12);
        let desc = truncate_str(&entry.summary, 48);
        format!("[{mark}] {name:<26} | {cat:<12} | {:<10} | {desc}", entry.updated_at)
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Option<SearchOutcome> {
        if key.kind != KeyEventKind::Press {
            return None;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Some(SearchOutcome::Quit);
        }
        // Esc quits immediately from any page (matches `[ Quit (Esc) ]`)
        if key.code == KeyCode::Esc {
            return Some(SearchOutcome::Quit);
        }

        match self.view {
            SearchView::List => match key.code {
                KeyCode::Down => self.move_down(),
                KeyCode::Up => self.move_up(),
                KeyCode::Tab | KeyCode::F(2) => self.cycle_filter(),
                KeyCode::F(3) => self.cycle_type(),
                KeyCode::F(4) => self.cycle_sort(),
                KeyCode::Enter => {
                    if self.selected_entry().is_some() {
                        self.view = SearchView::Detail;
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
            SearchView::Detail => match key.code {
                KeyCode::Backspace | KeyCode::Left | KeyCode::Char('b') | KeyCode::Char('/') => {
                    self.view = SearchView::List;
                }
                KeyCode::Char('q') => return Some(SearchOutcome::Quit),
                KeyCode::Char('o') => {
                    if let Some(entry) = self.selected_entry() {
                        let _ = std::process::Command::new("xdg-open")
                            .arg(&entry.source.repo)
                            .stdin(std::process::Stdio::null())
                            .stdout(std::process::Stdio::null())
                            .stderr(std::process::Stdio::null())
                            .spawn();
                    }
                }
                KeyCode::Enter | KeyCode::Char('i') => {
                    if let Some(entry) = self.selected_entry() {
                        return Some(SearchOutcome::Install(entry.id.clone()));
                    }
                }
                _ => {}
            },
        }
        None
    }

    fn handle_mouse(&mut self, mouse: MouseEvent) -> Option<SearchOutcome> {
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
            MouseEventKind::ScrollDown if self.view == SearchView::List => self.move_down(),
            MouseEventKind::ScrollUp if self.view == SearchView::List => self.move_up(),
            MouseEventKind::Down(MouseButton::Left) => {
                if inside(self.quit_footer_rect) || inside(self.quit_action_rect) {
                    return Some(SearchOutcome::Quit);
                }
                match self.view {
                    SearchView::List => {
                        if inside(self.filter_rect) {
                            self.cycle_filter();
                        } else if inside(self.type_rect) {
                            self.cycle_type();
                        } else if inside(self.sort_rect) {
                            self.cycle_sort();
                        } else if inside(self.list_rect) {
                            let offset_y = row.saturating_sub(self.list_rect.y + 2) as usize;
                            let idx = self.list_state.offset() + offset_y;
                            let len = self.filtered_entries().len();
                            if idx < len {
                                self.selected = idx;
                                self.list_state.select(Some(idx));
                                self.view = SearchView::Detail;
                            }
                        }
                    }
                    SearchView::Detail => {
                        if inside(self.install_btn_rect) {
                            if let Some(entry) = self.selected_entry() {
                                return Some(SearchOutcome::Install(entry.id.clone()));
                            }
                        } else if inside(self.back_btn_rect) {
                            self.view = SearchView::List;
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
        self.install_btn_rect = Rect::default();
        self.back_btn_rect = Rect::default();
        self.quit_action_rect = Rect::default();
        self.quit_footer_rect = Rect::default();

        let warn_h = if self.offline_notice.is_some() { 1 } else { 0 };
        let outer = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(warn_h), Constraint::Min(8)])
            .split(area);

        if let Some(msg) = &self.offline_notice {
            f.render_widget(
                Paragraph::new(format!(" ! {msg} ")).style(theme::offline_banner()),
                outer[0],
            );
        }

        match self.view {
            SearchView::List => self.draw_list(f, outer[1]),
            SearchView::Detail => self.draw_detail(f, outer[1]),
        }
    }

    fn draw_list(&mut self, f: &mut Frame, area: Rect) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3), // [search bar] | filter | type | sort |
                Constraint::Min(6),    // [ ] Name | Type | Start Date | Description
                Constraint::Length(1), // Footer: OS version + Quit button
            ])
            .split(area);

        let bar_cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Min(24),
                Constraint::Length(20),
                Constraint::Length(18),
                Constraint::Length(15),
            ])
            .split(chunks[0]);

        self.filter_rect = bar_cols[1];
        self.type_rect = bar_cols[2];
        self.sort_rect = bar_cols[3];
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
        f.render_widget(search_box, bar_cols[0]);

        f.render_widget(
            Paragraph::new(format!(" {}", self.current_filter_label()))
                .style(theme::text())
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(theme::border())
                        .title(Span::styled(" Filter (Tab) ", theme::label())),
                ),
            bar_cols[1],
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
            bar_cols[2],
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
            bar_cols[3],
        );

        let entries = self.filtered_entries();
        let count = entries.len();
        let list_block = Block::default()
            .borders(Borders::ALL)
            .border_style(theme::border())
            .title(Span::styled(format!(" Results ({count}) "), theme::label()));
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
                Paragraph::new("  No matching setups. Try clearing the search (Ctrl+U) or switching Filter (Tab).")
                    .style(theme::text()),
                list_chunks[1],
            );
        } else {
            let items: Vec<ListItem> = entries
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    let is_sel = i == self.selected;
                    let line = Self::format_row(e, is_sel);
                    if is_sel {
                        ListItem::new(line).style(theme::selected_row())
                    } else {
                        ListItem::new(line).style(theme::text())
                    }
                })
                .collect();
            f.render_stateful_widget(List::new(items), list_chunks[1], &mut self.list_state);
        }

        let os_label = self.host.os_version_label();
        let quit_label = " [ Quit (Esc) ] ";
        let quit_w = quit_label.len() as u16;
        let footer_cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(10), Constraint::Length(quit_w)])
            .split(chunks[2]);
        self.quit_footer_rect = footer_cols[1];

        let footer_left = Paragraph::new(Line::from(vec![
            Span::styled(" BETA ", theme::badge_beta()),
            Span::raw(" "),
            Span::styled(format!(" OS: {os_label} "), theme::badge_os()),
            Span::styled(
                "  Enter/Click: details · Tab: filter · F3: type · F4: sort",
                theme::text(),
            ),
        ]));
        f.render_widget(footer_left, footer_cols[0]);
        f.render_widget(
            Paragraph::new(quit_label).style(theme::btn_danger()),
            footer_cols[1],
        );
    }

    fn draw_detail(&mut self, f: &mut Frame, area: Rect) {
        let Some(entry) = self.selected_entry().cloned() else {
            self.view = SearchView::List;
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
            .constraints([
                Constraint::Min(7),
                Constraint::Length(3),
                Constraint::Length(1),
            ])
            .split(area);

        let mut lines = vec![
            Line::from(vec![
                Span::styled(format!("{} ", entry.name), theme::selected_row()),
                Span::styled(format!("({})", entry.id), theme::label()),
            ]),
            Line::from(vec![
                Span::styled("Part:          ", theme::label()),
                Span::styled(
                    format!("{} · {} · {}", entry.category, entry.wm, entry.display_server),
                    theme::text(),
                ),
            ]),
            Line::from(vec![
                Span::styled("GitHub / Repo: ", theme::label()),
                Span::styled(entry.source.repo.clone(), theme::link()),
                Span::styled("  ('o' open)", theme::label()),
            ]),
            Line::from(vec![
                Span::styled("Compatibility: ", theme::label()),
                Span::styled(
                    format!("{} ({})", compat.level.label(), self.host.os_version_label()),
                    compat_style,
                ),
            ]),
            Line::from(vec![
                Span::styled("Description:   ", theme::label()),
                Span::styled(entry.summary.clone(), theme::text()),
            ]),
        ];
        if let Some(first_reason) = compat.reasons.first() {
            lines.push(Line::from(vec![
                Span::styled("  • ", compat_style),
                Span::styled(first_reason.clone(), theme::text()),
            ]));
        }

        let detail = Paragraph::new(lines).wrap(Wrap { trim: true }).block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(theme::border_active())
                .title(Span::styled(" Setup Details ", theme::label())),
        );
        f.render_widget(detail, chunks[0]);

        // Clear clickable action buttons: [ Install (Enter) ] [ Back (Bksp) ] [ Quit (Esc) ]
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
        self.install_btn_rect = btns[0];
        self.back_btn_rect = btns[2];
        self.quit_action_rect = btns[4];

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

        let quit_lbl = " [ Quit (Esc) ] ";
        let footer = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(10), Constraint::Length(quit_lbl.len() as u16)])
            .split(chunks[2]);
        self.quit_footer_rect = footer[1];

        f.render_widget(
            Paragraph::new(Span::styled(
                format!(" OS: {} ", self.host.os_version_label()),
                theme::badge_os(),
            )),
            footer[0],
        );
        f.render_widget(
            Paragraph::new(quit_lbl).style(theme::btn_danger()),
            footer[1],
        );
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else if max_chars > 3 {
        let head: String = s.chars().take(max_chars - 3).collect();
        format!("{head}...")
    } else {
        s.chars().take(max_chars).collect()
    }
}

/// Launch the compact interactive search interface without opening the full guided TUI.
pub fn run_compact_search(
    index: ApiV1Index,
    host: HostProfile,
    offline_notice: Option<String>,
    initial_query: Option<String>,
    initial_type: Option<String>,
    initial_sort: SearchSort,
    only_compatible: bool,
) -> io::Result<SearchOutcome> {
    let mut app = CompactSearchApp::new(
        index,
        host,
        offline_notice,
        initial_query,
        initial_type,
        initial_sort,
        only_compatible,
    );

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let inline_height = if app.offline_notice.is_some() { 14 } else { 13 };
    let mut terminal = Terminal::with_options(
        backend,
        TerminalOptions {
            viewport: Viewport::Inline(inline_height),
        },
    )?;

    let outcome = loop {
        terminal.draw(|f| app.draw(f))?;
        if event::poll(Duration::from_millis(100))? {
            match event::read()? {
                Event::Key(key) => {
                    if let Some(res) = app.handle_key(key) {
                        break res;
                    }
                }
                Event::Mouse(mouse) => {
                    if let Some(res) = app.handle_mouse(mouse) {
                        break res;
                    }
                }
                _ => {}
            }
        }
    };

    let _ = terminal.clear();
    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), DisableMouseCapture);
    let _ = terminal.show_cursor();
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zerotsoa_core::registry::{ApiV1Author, ApiV1Source};

    fn test_index() -> ApiV1Index {
        ApiV1Index {
            api_version: 1,
            registry: "https://0xtsoa.dev".to_string(),
            count: 2,
            entries: vec![
                ApiV1IndexEntry {
                    id: "alice/hypr".to_string(),
                    name: "Alice Hypr".to_string(),
                    author: ApiV1Author {
                        name: "alice".to_string(),
                        github: "alice".to_string(),
                        verified: true,
                    },
                    summary: "Minimal Wayland rice".to_string(),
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
                    votes: 50,
                    stars: 200,
                    config_path: "/configs/alice/hypr/config.json".to_string(),
                    config_sha256: "0".repeat(64),
                },
                ApiV1IndexEntry {
                    id: "bob/nix".to_string(),
                    name: "Bob NixOS".to_string(),
                    author: ApiV1Author {
                        name: "bob".to_string(),
                        github: "bob".to_string(),
                        verified: false,
                    },
                    summary: "NixOS flake".to_string(),
                    license: "MIT".to_string(),
                    category: "dotfiles".to_string(),
                    wm: "hyprland".to_string(),
                    distros: vec!["nixos".to_string()],
                    theme_style: "minimalist".to_string(),
                    display_server: "wayland".to_string(),
                    tags: vec![],
                    source: ApiV1Source {
                        repo: "https://github.com/bob/nix".to_string(),
                        git_ref: "b".repeat(40),
                    },
                    version: None,
                    updated_at: "2026-10-10".to_string(),
                    tier: Some(2),
                    difficulty: Some("moderate".to_string()),
                    install_reviewed: false,
                    votes: 10,
                    stars: 100,
                    config_path: "/configs/bob/nix/config.json".to_string(),
                    config_sha256: "1".repeat(64),
                },
            ],
        }
    }

    #[test]
    fn compact_search_filters_multi_token_and_esc_quits() {
        let host = HostProfile::simulated("ubuntu", "wayland");
        let mut app = CompactSearchApp::new(
            test_index(),
            host,
            None,
            None,
            None,
            SearchSort::Votes,
            true,
        );

        let visible = app.filtered_entries();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].id, "alice/hypr");

        // Multi-token typing works and resets selection to 0
        for ch in "hypr waybar".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        assert_eq!(app.filtered_entries().len(), 1);
        assert_eq!(app.selected, 0);

        // Enter opens detail, Backspace returns to list, Esc quits from any page
        assert_eq!(
            app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            None
        );
        assert_eq!(app.view, SearchView::Detail);
        assert_eq!(
            app.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE)),
            None
        );
        assert_eq!(app.view, SearchView::List);
        assert_eq!(
            app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            None
        );
        assert_eq!(
            app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            Some(SearchOutcome::Quit)
        );
    }
}
