//! The terminal: nsh's `AppView` drawn through ratatui's backend. A small
//! host of our own, so the build links no QuickJS and no dev server (see
//! `tui_input`). Every way out asks the session, as the old terminal app did.

use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result};
use nsh_core::platform::ColorScheme;
use nsh_platform_tui::{AppOptions, AppView, ColorDepth, Root, RunEvent, run_app};
use ratatui_core::terminal::Terminal;
use ratatui_crossterm::CrosstermBackend;
use ratatui_crossterm::crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, KeyCode, KeyEventKind, KeyModifiers,
};
use ratatui_crossterm::crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui_crossterm::crossterm::{cursor, execute};

use super::session;
use super::tui_input::convert;

/// Puts the terminal into app mode and always puts it back: on drop, and from
/// the panic hook, which runs before the message is printed.
struct Screen;

/// Set while the terminal is in app mode, so `restore` leaves a window's
/// output alone (and can be called from any thread, nsh's state is not read).
static TAKEN: AtomicBool = AtomicBool::new(false);

impl Screen {
    fn enter() -> io::Result<Screen> {
        enable_raw_mode()?;
        if let Err(e) = execute!(
            io::stdout(),
            EnterAlternateScreen,
            EnableMouseCapture,
            cursor::Hide
        ) {
            let _ = disable_raw_mode();
            return Err(e);
        }
        TAKEN.store(true, Ordering::SeqCst);
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore();
            previous(info);
        }));
        Ok(Screen)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        restore();
    }
}

/// Best effort and safe to call twice.
pub(super) fn restore() {
    if !TAKEN.swap(false, Ordering::SeqCst) {
        return;
    }
    let _ = execute!(
        io::stdout(),
        cursor::Show,
        DisableMouseCapture,
        LeaveAlternateScreen
    );
    let _ = disable_raw_mode();
    let _ = io::stdout().flush();
}

/// The colors the terminal says it can show; unknown means the common case.
fn colors() -> ColorDepth {
    if std::env::var_os("NO_COLOR").is_some() {
        return ColorDepth::Monochrome;
    }
    let term = std::env::var("TERM").unwrap_or_default();
    let colorterm = std::env::var("COLORTERM").unwrap_or_default();
    if colorterm.contains("truecolor") || colorterm.contains("24bit") {
        ColorDepth::TrueColor
    } else if term.contains("256color") {
        ColorDepth::Ansi256
    } else if term.is_empty() || term == "dumb" {
        ColorDepth::Ansi16
    } else {
        ColorDepth::TrueColor
    }
}

/// Ctrl+C is a key in raw mode; it asks the session like the signals do.
fn is_ctrl_c(event: &event::Event) -> bool {
    matches!(event, event::Event::Key(k)
        if k.kind != KeyEventKind::Release
            && k.code == KeyCode::Char('c')
            && k.modifiers.contains(KeyModifiers::CONTROL))
}

fn poll(timeout: Duration) -> io::Result<RunEvent> {
    if session::should_quit() {
        return Ok(RunEvent::Exit);
    }
    if !event::poll(timeout)? {
        return Ok(RunEvent::Idle);
    }
    let event = event::read()?;
    if is_ctrl_c(&event) {
        session::request_quit();
        return Ok(RunEvent::Idle);
    }
    Ok(convert(event))
}

pub fn run() -> Result<()> {
    let _screen = Screen::enter().context("cannot take over the terminal")?;
    let mut options = AppOptions::default();
    options.capabilities.colors = colors();
    // Without the terminal's own colors nsh draws "bandless": no fills at all.
    // The app paints its whole surface from its palette, so that is what to say.
    let theme = super::theme::load();
    let palette = theme.palette();
    let bytes = |c: u32| [(c >> 16) as u8, (c >> 8) as u8, c as u8];
    options.capabilities.background_color = Some(bytes(palette.bg));
    options.capabilities.foreground_color = Some(bytes(palette.text));
    options.capabilities.background = match theme {
        super::theme::Theme::Night => ColorScheme::Dark,
        super::theme::Theme::Day => ColorScheme::Light,
    };
    let mut view = AppView::new(options);
    let mut terminal = Terminal::new(CrosstermBackend::new(io::BufWriter::new(io::stdout())))
        .context("cannot start the terminal")?;
    // The first layout needs the terminal's size, so draw before loading.
    terminal
        .draw(|frame| view.render(frame, frame.area()))
        .context("cannot draw")?;
    view.load(Root::of::<super::app::App>())
        .context("cannot start the app")?;
    run_app(&mut terminal, &mut view, poll).context("the terminal failed")
}
