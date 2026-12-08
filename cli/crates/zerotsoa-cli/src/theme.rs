use ratatui::style::{Color, Modifier, Style};

/// High-contrast, theme-agnostic color palette readable across dark, slate/Nord/Catppuccin,
/// and light terminal themes.
///
/// Design rule:
/// - Body text uses `Color::Reset` (terminal's guaranteed high-contrast default foreground).
/// - All buttons, badges, and step pills use explicit paired RGB foreground + background colors.
/// - Labels/headers use vivid Sky (`#0ea5e9`) and borders use Slate-400 (`#94a3b8`) instead of
///   ANSI `DarkGray`, which disappears on dark-slate themes.
pub const ORANGE: Color = Color::Rgb(255, 140, 0);
pub const SKY: Color = Color::Rgb(14, 165, 233);
pub const BORDER_MUTED: Color = Color::Rgb(148, 163, 184);
pub const OK_GREEN: Color = Color::Rgb(22, 163, 74);
pub const ERR_RED: Color = Color::Rgb(239, 68, 68);

pub fn text() -> Style {
    Style::default().fg(Color::Reset)
}

pub fn selected_row() -> Style {
    Style::default().fg(ORANGE).add_modifier(Modifier::BOLD)
}

pub fn label() -> Style {
    Style::default().fg(SKY).add_modifier(Modifier::BOLD)
}

pub fn link() -> Style {
    Style::default()
        .fg(SKY)
        .add_modifier(Modifier::UNDERLINED | Modifier::BOLD)
}

pub fn border() -> Style {
    Style::default().fg(BORDER_MUTED)
}

pub fn border_active() -> Style {
    Style::default().fg(ORANGE)
}

pub fn btn_primary() -> Style {
    Style::default()
        .fg(Color::Rgb(15, 15, 15))
        .bg(ORANGE)
        .add_modifier(Modifier::BOLD)
}

pub fn btn_secondary() -> Style {
    Style::default()
        .fg(Color::Rgb(248, 250, 252))
        .bg(Color::Rgb(51, 65, 85))
        .add_modifier(Modifier::BOLD)
}

pub fn btn_danger() -> Style {
    Style::default()
        .fg(Color::Rgb(255, 255, 255))
        .bg(Color::Rgb(185, 28, 28))
        .add_modifier(Modifier::BOLD)
}

pub fn badge_os() -> Style {
    Style::default()
        .fg(Color::Rgb(15, 23, 42))
        .bg(Color::Rgb(226, 232, 240))
        .add_modifier(Modifier::BOLD)
}

pub fn badge_beta() -> Style {
    Style::default()
        .fg(Color::Rgb(15, 23, 42))
        .bg(Color::Rgb(245, 158, 11))
        .add_modifier(Modifier::BOLD)
}

pub fn offline_banner() -> Style {
    Style::default()
        .fg(Color::Rgb(15, 15, 15))
        .bg(Color::Rgb(250, 204, 21))
        .add_modifier(Modifier::BOLD)
}

pub fn step_active() -> Style {
    btn_primary()
}

pub fn step_inactive() -> Style {
    Style::default()
        .fg(Color::Rgb(226, 232, 240))
        .bg(Color::Rgb(51, 65, 85))
}

pub fn status_ok() -> Style {
    Style::default().fg(OK_GREEN).add_modifier(Modifier::BOLD)
}

pub fn status_warn() -> Style {
    Style::default().fg(ORANGE).add_modifier(Modifier::BOLD)
}

pub fn status_err() -> Style {
    Style::default().fg(ERR_RED).add_modifier(Modifier::BOLD)
}
