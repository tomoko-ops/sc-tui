mod app;
mod audio_viz;
mod cache;
mod config;
mod models;
mod mpris;
mod mpv;
mod niri_noctalia;
mod render3d;
mod soundcloud;
mod ui;

use std::io::{self, IsTerminal};
use std::time::Duration;

use anyhow::Result;
use crossterm::event::{
    DisableMouseCapture, EnableMouseCapture, Event, EventStream, KeyEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use futures::StreamExt;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui_image::picker::{Picker, ProtocolType};

use crate::app::App;
use crate::config::Config;

#[tokio::main]
async fn main() -> Result<()> {
    let mut force_refresh = false;
    let mut cli_user: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_help();
                return Ok(());
            }
            "-v" | "--version" => {
                println!("sc-tui {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "-r" | "--refresh" => {
                force_refresh = true;
            }
            "-u" | "--user" => {
                cli_user = args.next();
            }
            _ => {}
        }
    }

    let mut cfg = Config::load_or_create()?;
    if let Some(user) = cli_user {
        cfg.username = user;
    }

    // Initialize ratatui-image Picker BEFORE entering raw mode so font cell dimensions
    // can be detected accurately, then force ProtocolType::Halfblocks for Alacritty
    // (24-bit TrueColor without Kitty/Sixel artifacts).
    let mut picker = if io::stdout().is_terminal() {
        Picker::from_query_stdio().unwrap_or_else(|_| Picker::halfblocks())
    } else {
        Picker::halfblocks()
    };
    picker.set_protocol_type(ProtocolType::Halfblocks);

    // Ensure clean terminal restore even on unexpected panic
    let orig_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), DisableMouseCapture, LeaveAlternateScreen);
        orig_hook(info);
    }));

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let mut app = App::new(cfg, picker, force_refresh).await?;
    let run_res = run_event_loop(&mut terminal, &mut app).await;

    // Graceful shutdown of mpv + restore terminal
    app.shutdown().await;
    let _ = disable_raw_mode();
    let _ = execute!(
        terminal.backend_mut(),
        DisableMouseCapture,
        LeaveAlternateScreen
    );
    let _ = terminal.show_cursor();

    run_res
}

async fn run_event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> Result<()> {
    let mut events = EventStream::new();
    // ~30 FPS tick for silky-smooth 3D album cover rotation & live PipeWire spectrum visualizer
    let mut tick_interval = tokio::time::interval(Duration::from_millis(33));
    tick_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    while !app.should_quit {
        app.drain_events();
        terminal.draw(|frame| ui::render(frame, app))?;

        tokio::select! {
            _ = tick_interval.tick() => {
                app.on_tick();
            }
            maybe_ev = events.next() => {
                if let Some(Ok(ev)) = maybe_ev {
                    match ev {
                        Event::Key(key) if key.kind == KeyEventKind::Press => {
                            app.handle_key(key);
                        }
                        Event::Mouse(mouse) => {
                            app.handle_mouse(mouse);
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    Ok(())
}

fn print_help() {
    println!(
        "sc-tui {} — лёгкий терминальный TUI-клиент SoundCloud с 3D-обложками\n\
         \n\
         Использование:\n\
         \tsc-tui [ОПЦИИ]\n\
         \n\
         Опции:\n\
         \t-u, --user <NICK>   Временно указать ник SoundCloud\n\
         \t-r, --refresh       Принудительно обновить лайки и плейлисты из SoundCloud\n\
         \t-v, --version       Показать версию\n\
         \t-h, --help          Показать эту справку\n\
         \n\
         Конфиг:  ~/.config/sc-tui/config.toml\n\
         Кеш:     ~/.cache/sc-tui/",
        env!("CARGO_PKG_VERSION")
    );
}
