use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Borders, Clear, List, ListItem, Paragraph, Widget, Wrap,
};
use ratatui_image::{Resize, StatefulImage};

use crate::app::{App, InputMode, SettingsField};
use crate::models::{
    Axis3D, LayoutMode, MainTab, MiniCover, QualityMode, RepeatMode, SubView, VizStyle,
    format_time,
};
use crate::render3d::render_3d_cover;

// Warm golden-orange / peach palette over transparent (Color::Reset) Alacritty background
pub const ACCENT: Color = Color::Rgb(230, 145, 56);
pub const ACCENT_SOFT: Color = Color::Rgb(244, 186, 122);
pub const ACCENT_DEEP: Color = Color::Rgb(126, 78, 66);
pub const TEXT_BRIGHT: Color = Color::Rgb(236, 238, 236);
pub const TEXT_MAIN: Color = Color::Rgb(208, 212, 210);
pub const TEXT_DIM: Color = Color::Rgb(126, 130, 132);
pub const DIVIDER: Color = Color::Rgb(62, 65, 68);
pub const CACHED_COLOR: Color = Color::Rgb(152, 184, 158);
pub const ERR_COLOR: Color = Color::Rgb(224, 108, 100);

pub fn render(f: &mut Frame<'_>, app: &mut App) {
    let area = f.area();
    if area.width < 20 || area.height < 10 {
        return;
    }

    // Reset hitboxes every frame
    app.hitboxes = Default::default();

    // Vertical frame: Main workspace + 1px hairline + 1px keybinding footer
    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(8),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(area);

    match app.layout_mode {
        LayoutMode::DeckLeft => render_deck_left_layout(f, app, outer[0]),
        LayoutMode::BottomBar => render_bottom_bar_layout(f, app, outer[0]),
    }

    render_horizontal_divider(f, outer[1]);
    render_footer(f, app, outer[2]);

    // Modals (transparent background via Clear + golden-orange borders)
    match app.input_mode {
        InputMode::Settings => render_settings_modal(f, app, area),
        InputMode::Help => render_help_modal(f, area),
        _ => {}
    }
}

/// Deck-left layout (default):
/// Left (~40%): tabs + visual mode hints + 3D rotating HD cover + live visualizer + track info + transport + progress bar
/// Right (~60%): search/filter bar + F1/F2/F3 sub-tabs + scrollable list with mini-icons
fn render_deck_left_layout(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    let left_pct = if area.width >= 115 { 40 } else { 44 };
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(left_pct),
            Constraint::Length(1),
            Constraint::Min(28),
        ])
        .split(area);

    render_left_player_deck(f, app, cols[0], true);
    render_vertical_divider(f, cols[1]);
    render_library_pane(f, app, cols[2]);
}

/// Bottom-bar layout (toggle with `w`):
/// Top tabs | Split 65% left track list / 35% right 3D cover & info | Bottom full-width player bar
fn render_bottom_bar_layout(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(8),
            Constraint::Length(1),
            Constraint::Length(3),
        ])
        .split(area);

    // Top tab header + thin separator
    render_top_tabs_row(f, app, Rect::new(rows[0].x, rows[0].y, rows[0].width, 1));
    if rows[0].height >= 2 {
        render_horizontal_divider(f, Rect::new(rows[0].x, rows[0].y + 1, rows[0].width, 1));
    }

    // 65% list left | 1 divider | 35% cover & info right
    let split = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(65),
            Constraint::Length(1),
            Constraint::Percentage(35),
        ])
        .split(rows[1]);

    render_library_pane(f, app, split[0]);
    render_vertical_divider(f, split[1]);
    render_right_cover_info(f, app, split[2]);

    render_horizontal_divider(f, rows[2]);
    render_bottom_player_bar(f, app, rows[3]);
}

/// Left deck in Reference Mode (exact visual flow of the reference screenshot).
fn render_left_player_deck(f: &mut Frame<'_>, app: &mut App, area: Rect, show_tabs: bool) {
    let viz_height = if app.viz_style == VizStyle::Off || area.height < 22 {
        0
    } else if area.height >= 30 {
        5
    } else {
        4
    };

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(if show_tabs { 1 } else { 0 }), // 0: main tabs 1 2 3
            Constraint::Length(1),                             // 1: art hints (w:вид v:3d ось g:hd e:Столбики)
            Constraint::Min(7),                                // 2: 3D rotating cover
            Constraint::Length(viz_height),                    // 3: live audio visualizer
            Constraint::Length(1),                             // 4: spacer
            Constraint::Length(2),                             // 5: Artist + Title / Codec
            Constraint::Length(2),                             // 6: Transport buttons
            Constraint::Length(1),                             // 7: Shuffle / Repeat / Volume
            Constraint::Length(2),                             // 8: Progress bar
        ])
        .split(area);

    if show_tabs {
        render_top_tabs_row(f, app, rows[0]);
    }
    render_art_controls_hint(f, app, rows[1]);
    render_cover_widget(f, app, rows[2]);

    if viz_height > 0 {
        render_visualizer(f, app, rows[3]);
    }

    if let Some(prev) = app.previewing_track() {
        let max_c = rows[4].width.saturating_sub(12) as usize;
        let line = Line::from(vec![
            Span::styled("превью: ", Style::default().fg(TEXT_DIM)),
            Span::styled(truncate_str(&prev.title, max_c), Style::default().fg(ACCENT_SOFT)),
        ]);
        f.render_widget(
            Paragraph::new(line)
                .alignment(Alignment::Center)
                .style(Style::default().bg(Color::Reset)),
            rows[4],
        );
    }

    render_track_meta(f, app, rows[5]);
    render_transport_controls(f, app, rows[6]);
    render_modes_and_volume(f, app, rows[7]);
    render_progress_bar(f, app, rows[8]);
}

/// Right cover & details panel for Classic 65/35 layout mode.
fn render_right_cover_info(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    let viz_height = if app.viz_style == VizStyle::Off || area.height < 18 {
        0
    } else {
        4
    };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),          // art mode hints
            Constraint::Min(7),             // 3D cover
            Constraint::Length(viz_height), // visualizer
            Constraint::Length(1),          // spacer
            Constraint::Length(4),          // full track info & status
        ])
        .split(area);

    render_art_controls_hint(f, app, rows[0]);
    render_cover_widget(f, app, rows[1]);
    if viz_height > 0 {
        render_visualizer(f, app, rows[2]);
    }
    render_track_meta_extended(f, app, rows[4]);
}

/// Bottom full-width player bar for Classic 65/35 layout mode.
fn render_bottom_player_bar(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(2)])
        .split(area);

    // Top row: transport left/center + shuffle/repeat/volume right
    let top_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
        .split(rows[0]);

    render_transport_controls(f, app, top_cols[0]);
    render_modes_and_volume(f, app, top_cols[1]);
    render_progress_bar(f, app, rows[1]);
}

fn render_top_tabs_row(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    if area.height == 0 {
        return;
    }
    let tabs = [
        (MainTab::Likes, "1 ", "Мои лайки"),
        (MainTab::Playlists, "2 ", "Плейлисты"),
        (MainTab::Search, "3 ", "Поиск"),
    ];

    let mut spans = vec![Span::raw(" ")];
    let mut cursor_x = area.x + 1;

    for (tab, num, label) in tabs {
        let active = app.active_tab == tab;
        let width = (num.chars().count() + label.chars().count()) as u16;
        let rect = Rect::new(cursor_x, area.y, width, 1);
        match tab {
            MainTab::Likes => app.hitboxes.tab_likes = rect,
            MainTab::Playlists => app.hitboxes.tab_playlists = rect,
            MainTab::Search => app.hitboxes.tab_search = rect,
        }

        if active {
            spans.push(Span::styled(
                num,
                Style::default()
                    .fg(ACCENT)
                    .bg(Color::Reset)
                    .add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::styled(
                label,
                Style::default()
                    .fg(TEXT_BRIGHT)
                    .bg(Color::Reset)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            ));
        } else {
            spans.push(Span::styled(
                num,
                Style::default().fg(TEXT_DIM).bg(Color::Reset),
            ));
            spans.push(Span::styled(
                label,
                Style::default().fg(TEXT_DIM).bg(Color::Reset),
            ));
        }
        spans.push(Span::raw("  "));
        cursor_x = cursor_x.saturating_add(width + 2);
    }

    let para = Paragraph::new(Line::from(spans)).style(Style::default().bg(Color::Reset));
    f.render_widget(para, area);
}

fn render_art_controls_hint(f: &mut Frame<'_>, app: &App, area: Rect) {
    let line = Line::from(vec![
        Span::styled("w:", Style::default().fg(TEXT_DIM)),
        Span::styled(app.layout_mode.label(), Style::default().fg(TEXT_DIM)),
        Span::raw("  "),
        Span::styled("v:", Style::default().fg(TEXT_DIM)),
        Span::styled(app.axis_3d.label(), Style::default().fg(ACCENT_SOFT)),
        Span::raw("  "),
        Span::styled("g:", Style::default().fg(TEXT_DIM)),
        Span::styled(app.quality_mode.label(), Style::default().fg(ACCENT_SOFT)),
        Span::raw("  "),
        Span::styled("e:", Style::default().fg(TEXT_DIM)),
        Span::styled(app.viz_style.label(), Style::default().fg(ACCENT_SOFT)),
    ]);

    let p = Paragraph::new(line)
        .alignment(Alignment::Center)
        .style(Style::default().bg(Color::Reset));
    f.render_widget(p, area);
}

/// Renders either the 3D spinning HD halfblocks album sleeve OR flat `ratatui-image` Halfblocks.
fn render_cover_widget(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    if area.width < 6 || area.height < 4 {
        return;
    }

    // Minimal breathing room so the 3D Sextant Ultra-HD cover gets maximum subpixel resolution
    let pad_x = if area.width > 14 { 1 } else { 0 };
    let pad_y = 0u16;
    let inner = Rect::new(
        area.x + pad_x,
        area.y + pad_y,
        area.width.saturating_sub(pad_x * 2),
        area.height.saturating_sub(pad_y * 2),
    );

    let use_ratatui_flat = matches!(app.quality_mode, QualityMode::RatatuiImage)
        && app.active_ratatui_cover.is_some();

    if use_ratatui_flat {
        // Compute a centered square rect for ratatui-image Halfblocks mode
        let side_h = inner.height;
        let side_w = (side_h * 2).min(inner.width);
        let final_h = (side_w / 2).max(1).min(inner.height);
        let final_w = (final_h * 2).min(inner.width);
        let sq = Rect::new(
            inner.x + (inner.width.saturating_sub(final_w)) / 2,
            inner.y + (inner.height.saturating_sub(final_h)) / 2,
            final_w,
            final_h,
        );
        if let Some(proto) = &mut app.active_ratatui_cover {
            let widget = StatefulImage::new().resize(Resize::Fit(None));
            f.render_stateful_widget(widget, sq, proto);
        }
        return;
    }

    let angles = app.cover_anim.angles(app.axis_3d);
    let fs = app.picker.font_size();
    let font_size = (fs.width, fs.height);
    let quality = if app.axis_3d == Axis3D::Static && app.quality_mode == QualityMode::RatatuiImage
    {
        QualityMode::UltraSextant3D
    } else {
        app.quality_mode
    };
    let tex = app.displayed_cover_texture().clone();

    struct Cover3DWidget {
        tex: crate::render3d::CoverTexture,
        angles: (f32, f32, f32),
        quality: QualityMode,
        font_size: (u16, u16),
    }

    impl Widget for Cover3DWidget {
        fn render(self, area: Rect, buf: &mut Buffer) {
            render_3d_cover(
                &self.tex,
                area,
                buf,
                self.angles,
                self.quality,
                self.font_size,
            );
        }
    }

    f.render_widget(
        Cover3DWidget {
            tex,
            angles,
            quality,
            font_size,
        },
        inner,
    );
}

/// Renders the warm gradient audio visualizer right below the 3D cover (matches reference!).
fn render_visualizer(f: &mut Frame<'_>, app: &App, area: Rect) {
    if area.width < 10 || area.height < 2 || app.viz_style == VizStyle::Off {
        return;
    }

    // Center the visualizer nicely underneath the album cover (~78% of left column width)
    let viz_w = ((area.width as f32 * 0.78) as u16).clamp(12, area.width.saturating_sub(4));
    let start_x = area.x + (area.width.saturating_sub(viz_w)) / 2;
    let viz_area = Rect::new(start_x, area.y, viz_w, area.height);

    struct VizWidget {
        bars: [f32; crate::audio_viz::NUM_BARS],
        style: VizStyle,
    }

    impl Widget for VizWidget {
        fn render(self, area: Rect, buf: &mut Buffer) {
            const BLOCKS: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
            let w = area.width as usize;
            let h = area.height as usize;
            let n = self.bars.len();

            for col in 0..w {
                // Smoothly interpolate spectrum array across terminal columns
                let pos = (col as f32 / (w.max(1) as f32)) * ((n - 1) as f32);
                let i0 = pos.floor() as usize;
                let i1 = (i0 + 1).min(n - 1);
                let frac = pos - i0 as f32;
                let val = (self.bars[i0] * (1.0 - frac) + self.bars[i1] * frac).clamp(0.0, 1.0);
                let x = area.x + col as u16;

                match self.style {
                    VizStyle::Bars => {
                        let total_eights = (val * (h as f32 * 8.0)).round() as usize;
                        for row_from_bottom in 0..h {
                            let y = area.y + (h - 1 - row_from_bottom) as u16;
                            let cell_fill = total_eights
                                .saturating_sub(row_from_bottom * 8)
                                .min(8);
                            let sym = BLOCKS[cell_fill];
                            let grad_t = (row_from_bottom as f32 + 0.5) / h.max(1) as f32;
                            let color = lerp_viz_color(grad_t, col as f32 / w.max(1) as f32);
                            buf[(x, y)]
                                .set_symbol(sym)
                                .set_fg(color)
                                .set_bg(Color::Reset);
                        }
                    }
                    VizStyle::Mirror => {
                        let mid = h as f32 * 0.5;
                        let half_len = val * mid;
                        for r in 0..h {
                            let y = area.y + r as u16;
                            let dist = ((r as f32 + 0.5) - mid).abs();
                            let color = lerp_viz_color(
                                1.0 - (dist / mid.max(0.5)).clamp(0.0, 1.0),
                                col as f32 / w.max(1) as f32,
                            );
                            if dist <= half_len {
                                let sym = if (half_len - dist) < 0.45 { "▄" } else { "█" };
                                buf[(x, y)]
                                    .set_symbol(sym)
                                    .set_fg(color)
                                    .set_bg(Color::Reset);
                            } else {
                                buf[(x, y)]
                                    .set_symbol(" ")
                                    .set_fg(Color::Reset)
                                    .set_bg(Color::Reset);
                            }
                        }
                    }
                    VizStyle::Wave => {
                        let target_sub = ((1.0 - val) * ((h * 2).saturating_sub(1)) as f32)
                            .round() as usize;
                        let target_row = (target_sub / 2).min(h - 1);
                        let is_upper = target_sub % 2 == 0;
                        let color = lerp_viz_color(val, col as f32 / w.max(1) as f32);
                        for r in 0..h {
                            let y = area.y + r as u16;
                            if r == target_row {
                                buf[(x, y)]
                                    .set_symbol(if is_upper { "▀" } else { "▄" })
                                    .set_fg(color)
                                    .set_bg(Color::Reset);
                            } else if r > target_row {
                                let fade_t = (h - r) as f32 / h.max(1) as f32;
                                buf[(x, y)]
                                    .set_symbol("░")
                                    .set_fg(lerp_viz_color(fade_t * 0.45, 0.2))
                                    .set_bg(Color::Reset);
                            } else {
                                buf[(x, y)]
                                    .set_symbol(" ")
                                    .set_fg(Color::Reset)
                                    .set_bg(Color::Reset);
                            }
                        }
                    }
                    VizStyle::Off => {}
                }
            }
        }
    }

    f.render_widget(
        VizWidget {
            bars: app.viz_bars,
            style: app.viz_style,
        },
        viz_area,
    );
}

/// Warm gradient matching both the reference's soft rose-peach silhouette and our golden-orange accent.
fn lerp_viz_color(height_t: f32, horiz_t: f32) -> Color {
    let t = (height_t * 0.85 + (1.0 - horiz_t) * 0.15).clamp(0.0, 1.0);
    // Low: warm muted plum-brown (110, 74, 72) -> Mid: warm rose-amber (202, 126, 84) -> Top: bright peach-gold (242, 178, 108)
    let (r, g, b) = if t < 0.5 {
        let k = t * 2.0;
        (
            110.0 + (202.0 - 110.0) * k,
            74.0 + (126.0 - 74.0) * k,
            72.0 + (84.0 - 72.0) * k,
        )
    } else {
        let k = (t - 0.5) * 2.0;
        (
            202.0 + (242.0 - 202.0) * k,
            126.0 + (178.0 - 126.0) * k,
            84.0 + (108.0 - 84.0) * k,
        )
    };
    Color::Rgb(r as u8, g as u8, b as u8)
}

fn render_track_meta(f: &mut Frame<'_>, app: &App, area: Rect) {
    let max_chars = area.width.saturating_sub(4) as usize;
    let (artist, title, badge) = if let Some(t) = app.displayed_track() {
        let badge = if app.current_track.as_ref().is_some_and(|c| c.id == t.id) {
            let base = app.player.format_badge();
            if app.playing_from_cache {
                format!("{base} · кеш")
            } else if app.playing_from_yt_fallback {
                if app.is_track_audio_caching(&t.id) {
                    format!("{base} · YT ↓")
                } else {
                    format!("{base} · YT")
                }
            } else if app.is_track_audio_caching(&t.id) {
                format!("{base} · ↓")
            } else {
                base
            }
        } else if app.is_track_audio_cached(&t.id) {
            "кеш".to_string()
        } else {
            "SoundCloud".to_string()
        };
        (
            truncate_str(&t.artist, max_chars),
            truncate_str(&t.title, max_chars.saturating_sub(badge.len() + 2).max(10)),
            badge,
        )
    } else {
        (
            "SoundCloud TUI".to_string(),
            "Выберите трек".to_string(),
            "sc-tui".to_string(),
        )
    };

    let lines = vec![
        Line::from(Span::styled(artist, Style::default().fg(TEXT_DIM))),
        Line::from(vec![
            Span::styled(
                title,
                Style::default()
                    .fg(TEXT_BRIGHT)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::styled(badge, Style::default().fg(TEXT_DIM)),
        ]),
    ];

    let para = Paragraph::new(lines)
        .alignment(Alignment::Center)
        .style(Style::default().bg(Color::Reset));
    f.render_widget(para, area);
}

fn render_track_meta_extended(f: &mut Frame<'_>, app: &App, area: Rect) {
    let max_chars = area.width.saturating_sub(4) as usize;
    let status_str = if app.player.is_buffering {
        "⏳ Буферизация..."
    } else if app.player.is_playing && !app.player.is_paused {
        "▶ Воспроизведение"
    } else if app.player.is_paused {
        "⏸ На паузе"
    } else {
        "⏹ Остановлено"
    };

    let (artist, title) = if let Some(t) = app.displayed_track() {
        (
            truncate_str(&t.artist, max_chars),
            truncate_str(&t.title, max_chars),
        )
    } else {
        ("SoundCloud".to_string(), "Нет активного трека".to_string())
    };

    let lines = vec![
        Line::from(Span::styled(
            title,
            Style::default()
                .fg(TEXT_BRIGHT)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(artist, Style::default().fg(ACCENT_SOFT))),
        Line::from(vec![
            Span::styled(status_str, Style::default().fg(ACCENT)),
            Span::raw("  ·  "),
            Span::styled(app.player.format_badge(), Style::default().fg(TEXT_DIM)),
        ]),
    ];

    let p = Paragraph::new(lines)
        .alignment(Alignment::Center)
        .style(Style::default().bg(Color::Reset));
    f.render_widget(p, area);
}

fn render_transport_controls(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    if area.height == 0 || area.width < 18 {
        return;
    }

    let play_glyph = if app.player.is_buffering {
        "◌"
    } else if app.player.is_playing && !app.player.is_paused {
        "⏸"
    } else {
        "▶"
    };

    let y = area.y + area.height.saturating_sub(1);
    let total_w: u16 = 25; // "-5   ⏮   ⏸   ⏭   +5"
    let start_x = area.x + area.width.saturating_sub(total_w) / 2;

    app.hitboxes.btn_seek_back = Rect::new(start_x, y, 4, 1);
    app.hitboxes.btn_prev = Rect::new(start_x + 5, y, 4, 1);
    app.hitboxes.btn_play = Rect::new(start_x + 10, y, 5, 1);
    app.hitboxes.btn_next = Rect::new(start_x + 16, y, 4, 1);
    app.hitboxes.btn_seek_fwd = Rect::new(start_x + 21, y, 4, 1);

    let line = Line::from(vec![
        Span::styled("-5", Style::default().fg(TEXT_DIM)),
        Span::raw("    "),
        Span::styled("⏮", Style::default().fg(TEXT_MAIN)),
        Span::raw("    "),
        Span::styled(
            play_glyph,
            Style::default()
                .fg(ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("    "),
        Span::styled("⏭", Style::default().fg(TEXT_MAIN)),
        Span::raw("    "),
        Span::styled("+5", Style::default().fg(TEXT_DIM)),
    ]);

    let p = Paragraph::new(line)
        .alignment(Alignment::Center)
        .style(Style::default().bg(Color::Reset));
    f.render_widget(p, Rect::new(area.x, y, area.width, 1));
}

fn render_modes_and_volume(f: &mut Frame<'_>, app: &App, area: Rect) {
    if area.height == 0 {
        return;
    }
    let shuffle_style = if app.shuffle {
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(TEXT_DIM)
    };
    let (repeat_sym, repeat_style) = match app.repeat {
        RepeatMode::Off => ("↻", Style::default().fg(TEXT_DIM)),
        RepeatMode::All => (
            "↻",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
        RepeatMode::One => (
            "↻1",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
    };
    let vol = app.player.volume.round() as u32;
    let vol_icon = if vol == 0 {
        "🔇"
    } else if vol < 40 {
        "🔉"
    } else {
        "🔊"
    };

    let line = Line::from(vec![
        Span::styled("⇄", shuffle_style),
        Span::raw("   "),
        Span::styled(repeat_sym, repeat_style),
        Span::raw("    "),
        Span::styled(format!("{vol_icon} {vol}%"), Style::default().fg(TEXT_MAIN)),
    ]);

    let p = Paragraph::new(line)
        .alignment(Alignment::Center)
        .style(Style::default().bg(Color::Reset));
    f.render_widget(p, area);
}

fn render_progress_bar(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    if area.height == 0 || area.width < 16 {
        return;
    }

    let y = area.y + area.height.saturating_sub(1);
    let dur = if app.player.duration > 0.0 {
        app.player.duration
    } else {
        app.displayed_track()
            .and_then(|t| t.duration)
            .unwrap_or(0.0)
    };
    let pos = app.player.time_pos.clamp(0.0, dur.max(0.0));
    let ratio = if dur > 0.0 {
        (pos / dur).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let left_txt = format_time(pos);
    let right_txt = format_time(dur);
    let side_pad = 1usize;
    let bar_w = (area.width as usize)
        .saturating_sub(left_txt.len() + right_txt.len() + side_pad * 2 + 4)
        .max(6);

    let bar_x = area.x + (side_pad + left_txt.len() + 2) as u16;
    app.hitboxes.progress_bar = Rect::new(bar_x, y, bar_w as u16, 1);

    let filled = ((ratio * (bar_w.saturating_sub(1)) as f64).round() as usize).min(bar_w - 1);
    let remain = bar_w.saturating_sub(filled + 1);

    let line = Line::from(vec![
        Span::raw(" "),
        Span::styled(left_txt, Style::default().fg(TEXT_DIM)),
        Span::raw("  "),
        Span::styled("━".repeat(filled), Style::default().fg(ACCENT)),
        Span::styled("●", Style::default().fg(ACCENT_SOFT).add_modifier(Modifier::BOLD)),
        Span::styled("─".repeat(remain), Style::default().fg(DIVIDER)),
        Span::raw("  "),
        Span::styled(right_txt, Style::default().fg(TEXT_DIM)),
    ]);

    let p = Paragraph::new(line).style(Style::default().bg(Color::Reset));
    f.render_widget(p, Rect::new(area.x, y, area.width, 1));
}

/// Right library column (filter bar, F1/F2/F3 sub-tabs, and scrollable track list with mini-icons).
fn render_library_pane(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    let show_err_banner = app.last_error.is_some() && app.current_list_len() > 0;
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),                                // search/filter + sort
            Constraint::Length(1),                                // thin hairline divider
            Constraint::Length(1),                                // sub-tabs F1/F2/F3 + breadcrumb
            Constraint::Length(if show_err_banner { 1 } else { 0 }), // inline yt-dlp error banner
            Constraint::Min(4),                                   // scrollable list
        ])
        .split(area);

    render_search_and_sort_bar(f, app, rows[0]);
    render_horizontal_divider(f, rows[1]);
    render_subtabs_row(f, app, rows[2]);
    if show_err_banner {
        if let Some(err) = &app.last_error {
            let summary = first_error_line(err);
            let banner = Line::from(vec![
                Span::styled(" ✖ ", Style::default().fg(ERR_COLOR).add_modifier(Modifier::BOLD)),
                Span::styled(
                    truncate_str(summary, rows[3].width.saturating_sub(4) as usize),
                    Style::default().fg(ERR_COLOR),
                ),
            ]);
            f.render_widget(
                Paragraph::new(banner).style(Style::default().bg(Color::Reset)),
                rows[3],
            );
        }
    }
    render_main_list(f, app, rows[4]);
}

fn render_search_and_sort_bar(f: &mut Frame<'_>, app: &App, area: Rect) {
    let sort_text = format!("сорт: {} ", app.sort_order.label());
    let count_text = format!("{} ", app.current_list_len());

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Min(12),
            Constraint::Length((sort_text.chars().count() + count_text.chars().count() + 3) as u16),
        ])
        .split(area);

    let left_line = match app.input_mode {
        InputMode::Filter => Line::from(vec![
            Span::styled(" / ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            Span::styled(&app.filter_query, Style::default().fg(TEXT_BRIGHT)),
            Span::styled("▌", Style::default().fg(ACCENT)),
        ]),
        InputMode::SearchQuery => Line::from(vec![
            Span::styled(" ⌕ ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            Span::styled(&app.search_query, Style::default().fg(TEXT_BRIGHT)),
            Span::styled("▌", Style::default().fg(ACCENT)),
            Span::styled("  (Enter)", Style::default().fg(TEXT_DIM)),
        ]),
        _ => {
            if app.active_tab == MainTab::Search {
                if app.search_query.is_empty() {
                    Line::from(Span::styled(
                        " / поиск в SoundCloud...",
                        Style::default().fg(TEXT_DIM),
                    ))
                } else {
                    Line::from(vec![
                        Span::styled(" ⌕ ", Style::default().fg(ACCENT)),
                        Span::styled(&app.search_query, Style::default().fg(TEXT_MAIN)),
                    ])
                }
            } else if !app.filter_query.is_empty() {
                Line::from(vec![
                    Span::styled(" / ", Style::default().fg(ACCENT)),
                    Span::styled(&app.filter_query, Style::default().fg(TEXT_BRIGHT)),
                    Span::styled("  (Esc сброс)", Style::default().fg(TEXT_DIM)),
                ])
            } else {
                Line::from(Span::styled(
                    " / поиск в списке...",
                    Style::default().fg(TEXT_DIM),
                ))
            }
        }
    };

    let right_line = Line::from(vec![
        Span::styled(sort_text, Style::default().fg(TEXT_DIM)),
        Span::styled("· ", Style::default().fg(DIVIDER)),
        Span::styled(count_text, Style::default().fg(ACCENT_SOFT)),
    ]);

    f.render_widget(
        Paragraph::new(left_line).style(Style::default().bg(Color::Reset)),
        cols[0],
    );
    f.render_widget(
        Paragraph::new(right_line)
            .alignment(Alignment::Right)
            .style(Style::default().bg(Color::Reset)),
        cols[1],
    );
}

fn render_subtabs_row(f: &mut Frame<'_>, app: &App, area: Rect) {
    let mut spans = vec![Span::raw(" ")];
    let compact = area.width < 58 && (app.active_playlist.is_some() || app.active_artist_filter.is_some());

    let items = [
        (
            "F1",
            if compact { "треки" } else { SubView::AllTracks.label() },
            app.sub_view == SubView::AllTracks && !app.is_showing_playlist_list(),
        ),
        (
            "F2",
            if compact { "артисты" } else { SubView::Artists.label() },
            app.sub_view == SubView::Artists && !app.is_showing_playlist_list(),
        ),
        (
            "F3",
            if compact { "сеты" } else { SubView::PlaylistsQuick.label() },
            app.is_showing_playlist_list(),
        ),
    ];

    for (fkey, label, active) in items {
        let style = if active {
            Style::default()
                .fg(ACCENT)
                .bg(Color::Reset)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::default().fg(TEXT_DIM).bg(Color::Reset)
        };
        spans.push(Span::styled(format!("{fkey} {label}"), style));
        spans.push(Span::raw(if compact { "  " } else { "   " }));
    }

    if let Some((_, pl_title)) = &app.active_playlist {
        spans.push(Span::styled(
            format!("← {} (Esc)", truncate_str(pl_title, 18)),
            Style::default().fg(ACCENT_SOFT),
        ));
    } else if let Some(artist) = &app.active_artist_filter {
        spans.push(Span::styled(
            format!("← {} (Esc)", truncate_str(artist, 18)),
            Style::default().fg(ACCENT_SOFT),
        ));
    } else if app.loading_tracks {
        spans.push(Span::styled(
            format!("◌ {}", app.loading_label),
            Style::default().fg(ACCENT),
        ));
    }

    f.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(Color::Reset)),
        area,
    );
}

fn render_main_list(f: &mut Frame<'_>, app: &mut App, area: Rect) {
    app.hitboxes.list_area = area;

    // Empty / error / first-run onboarding message
    if app.current_list_len() == 0 {
        if let Some(err) = &app.last_error {
            let cookies_info = app
                .config
                .cookies_arg()
                .map(|b| format!("--cookies-from-browser {b}"))
                .unwrap_or_else(|| "не заданы".to_string());
            let mut lines = vec![
                Line::raw(""),
                Line::from(Span::styled(
                    "  ✖ Не удалось загрузить треки из SoundCloud",
                    Style::default().fg(ERR_COLOR).add_modifier(Modifier::BOLD),
                )),
                Line::raw(""),
            ];
            for raw_line in err.lines() {
                let style = if raw_line.starts_with("ERROR:") {
                    Style::default().fg(ERR_COLOR)
                } else if raw_line.starts_with("yt-dlp ") || raw_line.starts_with("Команда:") {
                    Style::default().fg(ACCENT_SOFT)
                } else {
                    Style::default().fg(TEXT_MAIN)
                };
                lines.push(Line::from(Span::styled(format!("  {raw_line}"), style)));
            }
            lines.push(Line::raw(""));
            lines.push(Line::from(Span::styled(
                format!(
                    "  Профиль: @{}  |  Cookies: {}",
                    app.config.clean_username(),
                    cookies_info
                ),
                Style::default().fg(TEXT_DIM),
            )));
            lines.push(Line::from(Span::styled(
                "  Проверьте точный URL профиля (https://soundcloud.com/<slug>/likes).",
                Style::default().fg(TEXT_DIM),
            )));
            lines.push(Line::from(Span::styled(
                "  Нажмите `c` для изменения ника/браузера или `r` для повтора.",
                Style::default().fg(ACCENT),
            )));

            let p = Paragraph::new(lines)
                .style(Style::default().bg(Color::Reset))
                .wrap(Wrap { trim: false });
            f.render_widget(p, area);
            return;
        }

        let msg = if app.loading_tracks {
            format!("\n  ◌ {}\n\n  Пожалуйста, подождите...", app.loading_label)
        } else if app.active_tab == MainTab::Search {
            "\n  Нажмите / чтобы ввести запрос для поиска в SoundCloud.\n\n  Например: synthwave, lofi, pharaoh, mitski...".to_string()
        } else if !app.config.has_username() {
            "\n  Добро пожаловать в sc-tui!\n\n  • Нажмите `c`, чтобы указать свой ник SoundCloud (и браузер для cookies)\n  • Или нажмите `3`, чтобы искать и слушать треки прямо сейчас\n  • Конфиг: ~/.config/sc-tui/config.toml".to_string()
        } else if !app.filter_query.is_empty() {
            format!("\n  По фильтру «{}» ничего не найдено.\n  Нажмите Esc для сброса.", app.filter_query)
        } else {
            "\n  Список пуст.\n  Нажмите `r`, чтобы загрузить треки из SoundCloud, или `c` для проверки ника.".to_string()
        };

        let p = Paragraph::new(msg)
            .style(Style::default().fg(TEXT_DIM).bg(Color::Reset))
            .wrap(Wrap { trim: false });
        f.render_widget(p, area);
        return;
    }

    let selected = app.list_state.selected();
    let max_w = area.width.saturating_sub(2) as usize;

    // 1) Playlists view
    if app.is_showing_playlist_list() {
        let playlists = app.visible_playlists();
        let items: Vec<ListItem<'_>> = playlists
            .iter()
            .enumerate()
            .map(|(i, pl)| {
                let is_sel = selected == Some(i);
                let ptr = if is_sel { "▸ " } else { "› " };
                let count_tag = pl
                    .track_count
                    .map(|c| format!(" · {c} тр."))
                    .unwrap_or_default();
                let title_style = if is_sel {
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(TEXT_MAIN)
                };
                let line = Line::from(vec![
                    Span::styled(ptr, if is_sel { Style::default().fg(ACCENT) } else { Style::default().fg(TEXT_DIM) }),
                    Span::styled("▤ ", Style::default().fg(ACCENT_SOFT)),
                    Span::styled(truncate_str(&pl.title, max_w.saturating_sub(22)), title_style),
                    Span::styled(format!(" — {}", pl.artist), Style::default().fg(TEXT_DIM)),
                    Span::styled(count_tag, Style::default().fg(TEXT_DIM)),
                ]);
                ListItem::new(line)
            })
            .collect();

        let list = List::new(items).style(Style::default().bg(Color::Reset));
        f.render_stateful_widget(list, area, &mut app.list_state);
        return;
    }

    // 2) Artists grouped view (`F2 Исполнители`)
    if app.is_showing_artist_list() {
        let artists = app.visible_artists();
        let items: Vec<ListItem<'_>> = artists
            .iter()
            .enumerate()
            .map(|(i, (name, count))| {
                let is_sel = selected == Some(i);
                let ptr = if is_sel { "▸ " } else { "› " };
                let style = if is_sel {
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(TEXT_MAIN)
                };
                let line = Line::from(vec![
                    Span::styled(ptr, if is_sel { Style::default().fg(ACCENT) } else { Style::default().fg(TEXT_DIM) }),
                    Span::styled(truncate_str(name, max_w.saturating_sub(14)), style),
                    Span::styled(format!(" · {count} тр."), Style::default().fg(TEXT_DIM)),
                ]);
                ListItem::new(line)
            })
            .collect();

        let list = List::new(items).style(Style::default().bg(Color::Reset));
        f.render_stateful_widget(list, area, &mut app.list_state);
        return;
    }

    // 3) Track list view (with 2x2 TrueColor Halfblocks mini album icons!)
    let tracks = app.visible_tracks();
    let playing_id = app.current_track.as_ref().map(|t| t.id.as_str());

    let items: Vec<ListItem<'_>> = tracks
        .iter()
        .enumerate()
        .map(|(i, track)| {
            let is_sel = selected == Some(i);
            let is_playing = playing_id == Some(track.id.as_str());

            let (ptr_sym, ptr_style) = if is_playing {
                ("♪ ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
            } else if is_sel {
                ("▸ ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
            } else {
                ("› ", Style::default().fg(TEXT_DIM))
            };

            let mut spans = vec![Span::raw(" "), Span::styled(ptr_sym, ptr_style)];

            // 2-cell crisp TrueColor Halfblock mini album cover icon
            if let Some(mini) = app.mini_covers.get(&track.id) {
                push_mini_cover_spans(&mut spans, *mini);
            } else {
                spans.push(Span::styled(
                    "▪▪",
                    Style::default().fg(if is_playing || is_sel { ACCENT_DEEP } else { DIVIDER }),
                ));
            }
            spans.push(Span::raw(" "));

            let dur_str = track.duration_str();
            let is_cached = app.is_track_audio_cached(&track.id);
            let is_caching = app.is_track_audio_caching(&track.id);
            let cache_badge_w = if is_cached || is_caching { 2 } else { 0 };
            let text_budget = max_w
                .saturating_sub(dur_str.len() + 9 + cache_badge_w)
                .max(12);
            let combined = format!("{} — {}", track.title, track.artist);
            let title_budget = (text_budget * 3 / 5).max(8);

            if combined.chars().count() <= text_budget {
                let title_style = if is_playing {
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
                } else if is_sel {
                    Style::default().fg(ACCENT_SOFT).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(TEXT_MAIN)
                };
                let artist_style = if is_sel || is_playing {
                    Style::default().fg(TEXT_MAIN)
                } else {
                    Style::default().fg(TEXT_DIM)
                };
                let pad = text_budget.saturating_sub(combined.chars().count());
                spans.push(Span::styled(track.title.clone(), title_style));
                spans.push(Span::styled(" — ", Style::default().fg(DIVIDER)));
                spans.push(Span::styled(track.artist.clone(), artist_style));
                spans.push(Span::raw(" ".repeat(pad + 1)));
            } else {
                let t_trunc = truncate_str(&track.title, title_budget);
                let rem = text_budget.saturating_sub(t_trunc.chars().count() + 3);
                let a_trunc = truncate_str(&track.artist, rem);
                let used = t_trunc.chars().count() + 3 + a_trunc.chars().count();
                let pad = text_budget.saturating_sub(used);

                let title_style = if is_playing {
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
                } else if is_sel {
                    Style::default().fg(ACCENT_SOFT).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(TEXT_MAIN)
                };
                let artist_style = if is_sel || is_playing {
                    Style::default().fg(TEXT_MAIN)
                } else {
                    Style::default().fg(TEXT_DIM)
                };
                spans.push(Span::styled(t_trunc, title_style));
                spans.push(Span::styled(" — ", Style::default().fg(DIVIDER)));
                spans.push(Span::styled(a_trunc, artist_style));
                spans.push(Span::raw(" ".repeat(pad + 1)));
            }

            if is_cached {
                spans.push(Span::styled("● ", Style::default().fg(CACHED_COLOR)));
            } else if is_caching {
                spans.push(Span::styled("↓ ", Style::default().fg(ACCENT)));
            }

            spans.push(Span::styled(
                dur_str,
                Style::default().fg(if is_playing { ACCENT } else { TEXT_DIM }),
            ));

            ListItem::new(Line::from(spans))
        })
        .collect();

    let list = List::new(items).style(Style::default().bg(Color::Reset));
    f.render_stateful_widget(list, area, &mut app.list_state);
}

/// Renders a compact 2x2 halfblock truecolor album swatch (2 terminal columns, 1 row).
fn push_mini_cover_spans(spans: &mut Vec<Span<'_>>, mini: MiniCover) {
    let [tl, tr, bl, br] = mini.quadrants;
    spans.push(Span::styled(
        "▀",
        Style::default()
            .fg(Color::Rgb(tl.0, tl.1, tl.2))
            .bg(Color::Rgb(bl.0, bl.1, bl.2)),
    ));
    spans.push(Span::styled(
        "▀",
        Style::default()
            .fg(Color::Rgb(tr.0, tr.1, tr.2))
            .bg(Color::Rgb(br.0, br.1, br.2)),
    ));
}

fn render_footer(f: &mut Frame<'_>, app: &App, area: Rect) {
    let show_fallback_status =
        !app.is_error_status && app.status_message.starts_with("↻");
    let right_text = if app.is_error_status {
        let line = first_error_line(&app.status_message);
        let max_err = ((area.width as usize) * 3 / 5).max(36);
        format!("✖ {} ", truncate_str(line, max_err))
    } else if app.loading_tracks || show_fallback_status {
        format!("{} ", truncate_str(&app.status_message, 48))
    } else {
        format!("{} ", truncate_str(&app.audio_device, 36))
    };
    let max_right = if app.is_error_status {
        (area.width * 3 / 5).max(20)
    } else {
        area.width / 2
    };
    let right_w = (right_text.chars().count() as u16 + 1).min(max_right);

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(10), Constraint::Length(right_w)])
        .split(area);

    let keys = Line::from(vec![
        Span::raw(" "),
        Span::styled("space", Style::default().fg(TEXT_MAIN)),
        Span::styled(" пауза  ", Style::default().fg(TEXT_DIM)),
        Span::styled("←/→", Style::default().fg(TEXT_MAIN)),
        Span::styled(" ±5с  ", Style::default().fg(TEXT_DIM)),
        Span::styled("n/p", Style::default().fg(TEXT_MAIN)),
        Span::styled(" трек  ", Style::default().fg(TEXT_DIM)),
        Span::styled("tab", Style::default().fg(TEXT_MAIN)),
        Span::styled(" вкладки  ", Style::default().fg(TEXT_DIM)),
        Span::styled("v/g/e", Style::default().fg(TEXT_MAIN)),
        Span::styled(" арт  ", Style::default().fg(TEXT_DIM)),
        Span::styled("/", Style::default().fg(TEXT_MAIN)),
        Span::styled(" поиск  ", Style::default().fg(TEXT_DIM)),
        Span::styled("c", Style::default().fg(TEXT_MAIN)),
        Span::styled(" настр  ", Style::default().fg(TEXT_DIM)),
        Span::styled("r", Style::default().fg(TEXT_MAIN)),
        Span::styled(" обн  ", Style::default().fg(TEXT_DIM)),
        Span::styled("?", Style::default().fg(TEXT_MAIN)),
        Span::styled(" справка  ", Style::default().fg(TEXT_DIM)),
        Span::styled("q", Style::default().fg(TEXT_MAIN)),
        Span::styled(" выход", Style::default().fg(TEXT_DIM)),
    ]);

    let right_color = if app.is_error_status {
        ERR_COLOR
    } else if app.loading_tracks {
        ACCENT
    } else {
        TEXT_DIM
    };

    f.render_widget(
        Paragraph::new(keys).style(Style::default().bg(Color::Reset)),
        cols[0],
    );
    f.render_widget(
        Paragraph::new(Span::styled(right_text, Style::default().fg(right_color)))
            .alignment(Alignment::Right)
            .style(Style::default().bg(Color::Reset)),
        cols[1],
    );
}

fn settings_text_line<'a>(label: &'a str, val: &'a str, active: bool) -> Line<'a> {
    Line::from(vec![
        Span::styled(
            format!(" {} {:<21}", if active { "▸" } else { " " }, label),
            Style::default().fg(if active { ACCENT } else { TEXT_DIM }),
        ),
        Span::styled(val, Style::default().fg(TEXT_BRIGHT)),
        Span::styled(if active { "▌" } else { "" }, Style::default().fg(ACCENT)),
    ])
}

fn settings_toggle_line<'a>(label: &'a str, val: &'a str, active: bool) -> Line<'a> {
    Line::from(vec![
        Span::styled(
            format!(" {} {:<21}", if active { "▸" } else { " " }, label),
            Style::default().fg(if active { ACCENT } else { TEXT_DIM }),
        ),
        Span::styled(
            val,
            Style::default()
                .fg(if active { ACCENT_SOFT } else { TEXT_BRIGHT })
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  (←/→ переключить)", Style::default().fg(TEXT_DIM)),
    ])
}

fn render_settings_modal(f: &mut Frame<'_>, app: &App, area: Rect) {
    let modal = centered_rect(68, 22, area);
    f.render_widget(Clear, modal);

    let block = Block::default()
        .title(" Настройки sc-tui (SoundCloud · Niri · Noctalia) ")
        .title_style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(ACCENT))
        .style(Style::default().bg(Color::Reset));

    let inner = block.inner(modal);
    f.render_widget(block, modal);

    let osd_label = if app.settings_noctalia_osd {
        "Включен (Noctalia)"
    } else {
        "Выключен"
    };

    let mut lines = vec![
        Line::raw(""),
        settings_text_line(
            "Ник SoundCloud:",
            &app.settings_username,
            app.settings_field == SettingsField::Username,
        ),
        Line::from(Span::styled(
            "   (slug из https://soundcloud.com/<username>/likes)",
            Style::default().fg(TEXT_DIM),
        )),
        settings_text_line(
            "Браузер cookies:",
            &app.settings_browser,
            app.settings_field == SettingsField::Browser,
        ),
        Line::from(Span::styled(
            "   (firefox / chromium / brave — пусто для публичного профиля)",
            Style::default().fg(TEXT_DIM),
        )),
        Line::raw(""),
        Line::from(Span::styled(
            " ── Глобальный звук (работает в любом окне Niri) ──────────",
            Style::default().fg(ACCENT_SOFT),
        )),
        settings_text_line(
            "Громкость +:",
            &app.settings_vol_up,
            app.settings_field == SettingsField::GlobalVolUp,
        ),
        settings_text_line(
            "Громкость -:",
            &app.settings_vol_down,
            app.settings_field == SettingsField::GlobalVolDown,
        ),
        settings_text_line(
            "Mute / Пауза:",
            &app.settings_vol_mute,
            app.settings_field == SettingsField::GlobalVolMute,
        ),
        Line::from(Span::styled(
            "   (формат Niri: Alt+Shift+Equal, Alt+Shift+Minus, Mod+Shift+M)",
            Style::default().fg(TEXT_DIM),
        )),
        settings_toggle_line(
            "Цель хоткеев:",
            app.settings_vol_target.label(),
            app.settings_field == SettingsField::GlobalVolTarget,
        ),
        settings_toggle_line(
            "Noctalia OSD:",
            osd_label,
            app.settings_field == SettingsField::NoctaliaOsd,
        ),
        Line::raw(""),
    ];

    if app.is_error_status {
        lines.push(Line::from(Span::styled(
            format!(" ✖ {}", truncate_str(&app.status_message, inner.width.saturating_sub(4) as usize)),
            Style::default().fg(ERR_COLOR),
        )));
    } else {
        lines.push(Line::from(vec![
            Span::styled("   Tab/↑↓", Style::default().fg(ACCENT_SOFT)),
            Span::styled(" поле   ", Style::default().fg(TEXT_DIM)),
            Span::styled("←/→", Style::default().fg(ACCENT_SOFT)),
            Span::styled(" выбор   ", Style::default().fg(TEXT_DIM)),
            Span::styled("Enter", Style::default().fg(ACCENT_SOFT)),
            Span::styled(" применить (Niri + конфиг)   ", Style::default().fg(TEXT_DIM)),
            Span::styled("Esc", Style::default().fg(ACCENT_SOFT)),
            Span::styled(" отмена", Style::default().fg(TEXT_DIM)),
        ]));
    }

    f.render_widget(
        Paragraph::new(lines).style(Style::default().bg(Color::Reset)),
        inner,
    );
}

fn render_help_modal(f: &mut Frame<'_>, area: Rect) {
    let modal = centered_rect(76, 24, area);
    f.render_widget(Clear, modal);

    let block = Block::default()
        .title(" Горячие клавиши sc-tui ")
        .title_style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(ACCENT))
        .style(Style::default().bg(Color::Reset));

    let inner = block.inner(modal);
    f.render_widget(block, modal);

    let help_rows = [
        ("↑/↓  или  j/k", "Навигация по списку треков"),
        ("Enter / Двойной клик", "Запустить трек / открыть плейлист или артиста"),
        ("Esc / Backspace", "Назад из плейлиста / сбросить фильтр"),
        ("Tab  или  1 / 2 / 3", "Переключить вкладку (Лайки / Плейлисты / Поиск)"),
        ("F1 / F2 / F3", "Подвкладки: Все треки / Исполнители / Плейлисты"),
        ("Space", "Пауза / Воспроизведение"),
        ("n / p", "Следующий / Предыдущий трек"),
        ("← / →", "Перемотка на ±5 секунд (также клик по шкале)"),
        ("+ / -", "Громкость плеера ±5% (+ OSD Noctalia)"),
        ("s / l", "Переключить Shuffle / Repeat (выкл → все → один)"),
        ("v", "Режим 3D-вращения обложки (3d ось / Y-круг / наклон / статика)"),
        ("g", "Качество обложки (uhd 2×3 секстанты / hd 2×2 / std / 2D)"),
        ("e", "Стиль аудиовизуализатора (Столбики / Зеркало / Волна / Выкл)"),
        ("w  или  Shift+Tab", "Переключить вид (Плеер слева / Плеер снизу)"),
        ("o", "Сортировка списка (порядок / артист / название / длительность)"),
        ("/", "Быстрый фильтр по списку (в Поиске — поиск в SoundCloud)"),
        ("r", "Принудительно обновить список треков из SoundCloud"),
        ("d", "Скачать выбранный трек в локальный аудио-кеш (~/.cache/sc-tui/audio)"),
        ("c", "Настройки: профиль, глобальные хоткеи звука Niri, Noctalia OSD"),
        ("MPRIS2 / Noctalia", "Виджет плеера с обложкой, медиаклавиши и клик-фокус окна"),
        ("? / q", "Справка / Выход (+ завершить фоновый mpv)"),
    ];

    let lines: Vec<Line<'_>> = help_rows
        .iter()
        .map(|(k, desc)| {
            Line::from(vec![
                Span::styled(format!(" {:<21}", k), Style::default().fg(ACCENT_SOFT)),
                Span::styled(*desc, Style::default().fg(TEXT_MAIN)),
            ])
        })
        .collect();

    f.render_widget(
        Paragraph::new(lines).style(Style::default().bg(Color::Reset)),
        inner,
    );
}

fn render_vertical_divider(f: &mut Frame<'_>, area: Rect) {
    struct VLine;
    impl Widget for VLine {
        fn render(self, area: Rect, buf: &mut Buffer) {
            for y in area.y..area.y + area.height {
                buf[(area.x, y)]
                    .set_symbol("│")
                    .set_fg(DIVIDER)
                    .set_bg(Color::Reset);
            }
        }
    }
    f.render_widget(VLine, area);
}

fn render_horizontal_divider(f: &mut Frame<'_>, area: Rect) {
    struct HLine;
    impl Widget for HLine {
        fn render(self, area: Rect, buf: &mut Buffer) {
            for x in area.x..area.x + area.width {
                buf[(x, area.y)]
                    .set_symbol("─")
                    .set_fg(DIVIDER)
                    .set_bg(Color::Reset);
            }
        }
    }
    f.render_widget(HLine, area);
}

fn centered_rect(width: u16, height: u16, area: Rect) -> Rect {
    let w = width.min(area.width.saturating_sub(2));
    let h = height.min(area.height.saturating_sub(2));
    Rect::new(
        area.x + (area.width.saturating_sub(w)) / 2,
        area.y + (area.height.saturating_sub(h)) / 2,
        w,
        h,
    )
}

fn first_error_line(err: &str) -> &str {
    err.lines()
        .map(str::trim)
        .find(|l| l.starts_with("ERROR:"))
        .or_else(|| err.lines().map(str::trim).find(|l| !l.is_empty()))
        .unwrap_or(err)
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else if max_chars <= 1 {
        "…".to_string()
    } else {
        let mut out: String = s.chars().take(max_chars - 1).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::models::Track;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui_image::picker::{Picker, ProtocolType};

    #[tokio::test]
    async fn renders_reference_classic_and_modals_with_transparent_bg() {
        let mut cfg = Config::default();
        cfg.mpv_socket = "/tmp/sc-tui-ui-test.sock".to_string();

        let mut picker = Picker::halfblocks();
        picker.set_protocol_type(ProtocolType::Halfblocks);

        let mut app = App::new(cfg, picker, false).await.unwrap();
        app.likes = vec![
            Track {
                id: "t1".into(),
                title: "Сайт (Sped Up)".into(),
                artist: "Раковая Выхухоль".into(),
                url: "https://soundcloud.com/example/track1".into(),
                duration: Some(137.0),
                thumbnail_url: None,
                album: None,
            },
            Track {
                id: "t2".into(),
                title: "Night Drive".into(),
                artist: "Synth Wave".into(),
                url: "https://soundcloud.com/example/track2".into(),
                duration: Some(212.0),
                thumbnail_url: None,
                album: None,
            },
        ];
        app.list_state.select(Some(0));
        app.current_track = Some(app.likes[0].clone());
        app.player.is_playing = true;
        app.player.time_pos = 28.0;
        app.player.duration = 137.0;
        app.player.audio_codec = Some("opus".into());
        app.player.sample_rate = Some(48000);
        app.on_tick();

        let backend = TestBackend::new(120, 34);
        let mut terminal = Terminal::new(backend).unwrap();

        // 1) Reference layout with 3D HD cover
        terminal.draw(|f| render(f, &mut app)).unwrap();
        let buf = terminal.backend().buffer();
        // Top-right corner & bottom footer background must stay transparent (Color::Reset)
        assert_eq!(buf[(119, 0)].bg, Color::Reset);
        assert_eq!(buf[(0, 33)].bg, Color::Reset);
        // Verify 3D cover painted high-res sextant/block cells in left deck
        let block_count = (1..46)
            .flat_map(|x| (2..20).map(move |y| (x, y)))
            .filter(|&(x, y)| buf[(x, y)].symbol() != " ")
            .count();
        assert!(block_count > 100, "expected large 3D cover cells, got {block_count}");

        // 2) Switch to ratatui-image 2D Halfblocks mode
        app.quality_mode = QualityMode::RatatuiImage;
        terminal.draw(|f| render(f, &mut app)).unwrap();

        // 3) Bottom-bar 65/35 layout
        app.quality_mode = QualityMode::UltraSextant3D;
        app.layout_mode = LayoutMode::BottomBar;
        terminal.draw(|f| render(f, &mut app)).unwrap();

        // 4) Settings & Help modals
        app.input_mode = InputMode::Settings;
        terminal.draw(|f| render(f, &mut app)).unwrap();
        let settings_text: String = (0..34)
            .map(|y| {
                (0..120)
                    .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            settings_text.contains("Alt+Shift+Equal"),
            "expected global volume hotkey in settings modal"
        );
        app.input_mode = InputMode::Help;
        terminal.draw(|f| render(f, &mut app)).unwrap();

        // 5) Empty list with yt-dlp stderr error renders the error instead of "Список пуст"
        app.input_mode = InputMode::Normal;
        app.layout_mode = LayoutMode::DeckLeft;
        app.likes.clear();
        app.last_error = Some(
            "Ошибка yt-dlp (код 1):\nERROR: [soundcloud:user] demo-user: HTTP Error 404: Not Found"
                .to_string(),
        );
        app.is_error_status = true;
        app.status_message = app.last_error.clone().unwrap();
        terminal.draw(|f| render(f, &mut app)).unwrap();
        let rendered_text: String = (0..34)
            .map(|y| {
                (0..120)
                    .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            rendered_text.contains("HTTP Error 404"),
            "expected yt-dlp stderr error to appear in UI"
        );

        app.shutdown().await;
    }
}
