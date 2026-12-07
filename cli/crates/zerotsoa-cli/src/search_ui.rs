use std::io;
use std::time::Duration;

use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyModifiers,
    MouseButton, MouseEvent, MouseEventKind,
};
use crossterm::execute;
use crossterm::terminal::{disable_raw_mode, enable_raw_mode};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::{Frame, Terminal, TerminalOptions, Viewport};
use zerotsoa_core::compat::{CompatLevel, HostProfile, evaluate_index_entry};
use zerotsoa_core::registry::{ApiV1Index, ApiV1IndexEntry, SearchFilter, SearchSort, search_entries};

pub const ORANGE: Color = Color::Rgb(255, 140, 0);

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

/// Interactive state for the compact `zerotsoa search` inline interface:
/// `[search bar] | filter | type | sort |`
pub struct CompactSearchApp {
    pub index: ApiV1Index,
    pub host: HostProfile,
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
    quit_btn_rect: Rect,
}

impl CompactSearchApp {
    pub fn new(
        index: ApiV1Index,
        host: HostProfile,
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
            quit_btn_rect: Rect::default(),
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

    pub fn cycle_filter(&mut self) {
        self.only_compatible = !self.only_compatible;
        self.clamp_selection();
    }

    pub fn cycle_type(&mut self) {
        self.type_idx = (self.type_idx + 1) % TYPE_CYCLE.len();
        self.clamp_selection();
    }

    pub fn cycle_sort(&mut self) {
        self.sort = match self.sort {
            SearchSort::Votes => SearchSort::Stars,
            SearchSort::Stars => SearchSort::Updated,
            SearchSort::Updated => SearchSort::Votes,
        };
        self.clamp_selection();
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

    pub fn clamp_selection(&mut self) {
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
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Some(SearchOutcome::Quit);
        }

        match self.view {
            SearchView::List => match key.code {
                KeyCode::Esc => return Some(SearchOutcome::Quit),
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
            SearchView::Detail => match key.code {
                KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('b') => {
                    self.view = SearchView::List;
                }
                KeyCode::Char('q') => return Some(SearchOutcome::Quit),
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
            col >= r.x && col < r.x.saturating_add(r.width) && row >= r.y && row < r.y.saturating_add(r.height)
        };

        match mouse.kind {
            MouseEventKind::ScrollDown if self.view == SearchView::List => self.move_down(),
            MouseEventKind::ScrollUp if self.view == SearchView::List => self.move_up(),
            MouseEventKind::Down(MouseButton::Left) => {
                if inside(self.quit_btn_rect) {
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
                            // Account for 1-row top border + 1-row column header inside list box
                            let offset_y = row.saturating_sub(self.list_rect.y + 2) as usize;
                            let idx = self.list_state.offset() + offset_y;
                            let len = self.filtered_entries().len();
                            if idx < len {
                                self.selected = idx;
                                self.list_state.select(Some(idx));
                                // First click opens detail view directly as requested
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
        match self.view {
            SearchView::List => self.draw_list(f, area),
            SearchView::Detail => self.draw_detail(f, area),
        }
    }

    fn draw_list(&mut self, f: &mut Frame, area: Rect) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3), // [search bar] | filter | type | sort |
                Constraint::Min(6),    // [ ] Name | Type | Start Date | Description
                Constraint::Length(1), // Footer: OS version + buttons
            ])
            .split(area);

        // Top compact bar: [search bar] | filter | type | sort |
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
        f.render_widget(search_box, bar_cols[0]);

        let filter_box = Paragraph::new(format!(" {}", self.current_filter_label()))
            .style(Style::default().fg(Color::White))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Filter (Tab) "),
            );
        f.render_widget(filter_box, bar_cols[1]);

        let type_box = Paragraph::new(format!(" {}", self.current_type_label()))
            .style(Style::default().fg(Color::White))
            .block(Block::default().borders(Borders::ALL).title(" Type (F3) "));
        f.render_widget(type_box, bar_cols[2]);

        let sort_box = Paragraph::new(format!(" {}", self.current_sort_label()))
            .style(Style::default().fg(Color::White))
            .block(Block::default().borders(Borders::ALL).title(" Sort (F4) "));
        f.render_widget(sort_box, bar_cols[3]);

        // List area with header + rows
        let entries = self.filtered_entries();
        let count = entries.len();
        let list_block = Block::default()
            .borders(Borders::ALL)
            .title(format!(" Results ({count}) "));
        let inner = list_block.inner(chunks[1]);
        f.render_widget(list_block, chunks[1]);

        let list_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(1), Constraint::Min(1)])
            .split(inner);

        let header = Paragraph::new(format!(
            "    {:<26} | {:<12} | {:<10} | DESCRIPTION",
            "NAME", "TYPE", "START DATE"
        ))
        .style(Style::default().fg(Color::DarkGray).add_modifier(Modifier::BOLD));
        f.render_widget(header, list_chunks[0]);

        let items: Vec<ListItem> = entries
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let is_sel = i == self.selected;
                let line = Self::format_row(e, is_sel);
                if is_sel {
                    ListItem::new(line).style(Style::default().fg(ORANGE).add_modifier(Modifier::BOLD))
                } else {
                    ListItem::new(line).style(Style::default().fg(Color::White))
                }
            })
            .collect();

        let list = List::new(items);
        f.render_stateful_widget(list, list_chunks[1], &mut self.list_state);

        // Footer bar: OS version + Quit button
        let os_label = self.host.os_version_label();
        let quit_label = " [ Quit (Esc) ] ";
        let quit_w = quit_label.len() as u16;
        let footer_cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(10), Constraint::Length(quit_w)])
            .split(chunks[2]);
        self.quit_btn_rect = footer_cols[1];
        self.install_btn_rect = Rect::default();
        self.back_btn_rect = Rect::default();

        let footer_left = Paragraph::new(Line::from(vec![
            Span::styled(
                format!(" OS: {os_label} "),
                Style::default().fg(Color::Black).bg(Color::Gray),
            ),
            Span::raw("  Enter/Click: details · Tab: filter · F3: type · F4: sort"),
        ]));
        f.render_widget(footer_left, footer_cols[0]);

        let quit_btn = Paragraph::new(quit_label)
            .style(Style::default().fg(Color::Black).bg(ORANGE).add_modifier(Modifier::BOLD));
        f.render_widget(quit_btn, footer_cols[1]);
    }

    fn draw_detail(&mut self, f: &mut Frame, area: Rect) {
        let Some(entry) = self.selected_entry().cloned() else {
            self.view = SearchView::List;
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
            .constraints([Constraint::Min(8), Constraint::Length(1)])
            .split(area);

        let mut lines = vec![
            Line::from(vec![
                Span::styled(
                    format!("{} ", entry.name),
                    Style::default().fg(ORANGE).add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!("({})", entry.id), Style::default().fg(Color::DarkGray)),
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled("Part:          ", Style::default().fg(Color::DarkGray)),
                Span::raw(format!(
                    "{} · {} · {}",
                    entry.category, entry.wm, entry.display_server
                )),
            ]),
            Line::from(vec![
                Span::styled("GitHub / Repo: ", Style::default().fg(Color::DarkGray)),
                Span::styled(
                    entry.source.repo.clone(),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::UNDERLINED),
                ),
            ]),
            Line::from(vec![
                Span::styled("Compatibility: ", Style::default().fg(Color::DarkGray)),
                Span::styled(
                    format!("{} ({})", compat.level.label(), self.host.os_version_label()),
                    Style::default().fg(compat_color).add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::from(""),
            Line::from(entry.summary.clone()),
            Line::from(""),
        ];
        for r in &compat.reasons {
            lines.push(Line::from(vec![
                Span::styled("  • ", Style::default().fg(compat_color)),
                Span::raw(r.clone()),
            ]));
        }

        let detail = Paragraph::new(lines)
            .wrap(Wrap { trim: true })
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(ORANGE))
                    .title(" Setup Details "),
            );
        f.render_widget(detail, chunks[0]);

        // Footer with OS version + Install + Back + Quit buttons
        let install_lbl = " [ Install (i) ] ";
        let back_lbl = " [ Back (Esc) ] ";
        let quit_lbl = " [ Quit (q) ] ";
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Min(10),
                Constraint::Length(install_lbl.len() as u16),
                Constraint::Length(1),
                Constraint::Length(back_lbl.len() as u16),
                Constraint::Length(1),
                Constraint::Length(quit_lbl.len() as u16),
            ])
            .split(chunks[1]);

        self.install_btn_rect = cols[1];
        self.back_btn_rect = cols[3];
        self.quit_btn_rect = cols[5];

        let os_badge = Paragraph::new(Span::styled(
            format!(" OS: {} ", self.host.os_version_label()),
            Style::default().fg(Color::Black).bg(Color::Gray),
        ));
        f.render_widget(os_badge, cols[0]);

        f.render_widget(
            Paragraph::new(install_lbl)
                .style(Style::default().fg(Color::Black).bg(ORANGE).add_modifier(Modifier::BOLD)),
            cols[1],
        );
        f.render_widget(
            Paragraph::new(back_lbl).style(Style::default().fg(Color::White).bg(Color::DarkGray)),
            cols[3],
        );
        f.render_widget(
            Paragraph::new(quit_lbl).style(Style::default().fg(Color::White).bg(Color::DarkGray)),
            cols[5],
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

/// Launch the compact inline search interface without opening the full TUI.
pub fn run_compact_search(
    index: ApiV1Index,
    host: HostProfile,
    initial_query: Option<String>,
    initial_type: Option<String>,
    initial_sort: SearchSort,
    only_compatible: bool,
) -> io::Result<SearchOutcome> {
    let mut app = CompactSearchApp::new(
        index,
        host,
        initial_query,
        initial_type,
        initial_sort,
        only_compatible,
    );

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::with_options(
        backend,
        TerminalOptions {
            viewport: Viewport::Inline(18),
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

    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), DisableMouseCapture);
    let _ = terminal.show_cursor();
    println!();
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
    fn compact_search_filters_formats_and_navigates() {
        let host = HostProfile::simulated("ubuntu", "wayland");
        let mut app = CompactSearchApp::new(test_index(), host, None, None, SearchSort::Votes, true);

        // Compatible filter hides NixOS-only entry on Ubuntu
        let visible = app.filtered_entries();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].id, "alice/hypr");

        let selected_row = CompactSearchApp::format_row(visible[0], true);
        assert!(selected_row.starts_with("[*] Alice Hypr"));
        assert!(selected_row.contains("| dotfiles"));
        assert!(selected_row.contains("| 2026-10-19 |"));

        // Enter opens detail view, Esc returns to list, Esc again quits
        assert_eq!(
            app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            None
        );
        assert_eq!(app.view, SearchView::Detail);
        assert_eq!(
            app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            None
        );
        assert_eq!(app.view, SearchView::List);
        assert_eq!(
            app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            Some(SearchOutcome::Quit)
        );
    }
}
