//! Terminal events as nsh's surface wants them. Adapted from `nsh-tui-host`
//! 0.9.0, same in 0.10.1 (`src/terminal.rs`, Apache-2.0, https://github.com/longbridge/nsh):
//! its `convert` is public but the crate also pulls in QuickJS and the dev
//! server, which a small `cargo install` must not.

use nsh_platform_tui::{Input, Modifiers, MouseButton, MouseInput, MouseKind, RunEvent};
use ratatui_crossterm::crossterm::event;

fn modifiers(keys: event::KeyModifiers) -> Modifiers {
    Modifiers {
        ctrl: keys.contains(event::KeyModifiers::CONTROL),
        alt: keys.contains(event::KeyModifiers::ALT),
        shift: keys.contains(event::KeyModifiers::SHIFT),
        cmd: keys.contains(event::KeyModifiers::SUPER),
        alt_graph: false,
    }
}

fn button(button: event::MouseButton) -> MouseButton {
    match button {
        event::MouseButton::Left => MouseButton::Left,
        event::MouseButton::Right => MouseButton::Right,
        event::MouseButton::Middle => MouseButton::Middle,
    }
}

/// Converts host transport events; terminal resize is a redraw, never view input.
pub fn convert(event: event::Event) -> RunEvent {
    match event {
        event::Event::Resize(..) => RunEvent::Redraw,
        event::Event::FocusGained => RunEvent::Input(Input::Focus(true)),
        event::Event::FocusLost => RunEvent::Input(Input::Focus(false)),
        event::Event::Paste(text) => RunEvent::Input(Input::Paste(text)),
        event::Event::Mouse(mouse) => {
            let mut input = MouseInput::default();
            input.column = mouse.column;
            input.row = mouse.row;
            input.modifiers = modifiers(mouse.modifiers);
            input.kind = match mouse.kind {
                event::MouseEventKind::Down(b) => MouseKind::Down(button(b)),
                event::MouseEventKind::Up(b) => MouseKind::Up(button(b)),
                event::MouseEventKind::Moved | event::MouseEventKind::Drag(_) => MouseKind::Move,
                event::MouseEventKind::ScrollUp => MouseKind::Wheel { x: 0, y: -1 },
                event::MouseEventKind::ScrollDown => MouseKind::Wheel { x: 0, y: 1 },
                event::MouseEventKind::ScrollLeft => MouseKind::Wheel { x: -1, y: 0 },
                event::MouseEventKind::ScrollRight => MouseKind::Wheel { x: 1, y: 0 },
            };
            RunEvent::Input(Input::Mouse(input))
        }
        event::Event::Key(key) => {
            // Ctrl+C reaches the surface: it copies a selection there, else
            // the terminal Key scheme quits.
            let name = key_name(&key.code);
            let mut modifiers = modifiers(key.modifiers);
            if key.code == event::KeyCode::BackTab {
                modifiers.shift = true;
            }
            // The event kind is the terminal's: `Press` always, with
            // `Repeat` and `Release` only when it reports event types (the
            // kitty keyboard protocol, or crossterm's Windows input).
            if key.kind == event::KeyEventKind::Repeat {
                RunEvent::Input(Input::KeyRepeat {
                    key: name,
                    modifiers,
                })
            } else {
                RunEvent::Input(Input::Key {
                    key: name,
                    modifiers,
                    release: key.kind == event::KeyEventKind::Release,
                })
            }
        }
    }
}

/// A key's name as the surface and the app's raw key events name it: the
/// character it types, or the key's DOM spelling (`ArrowLeft`, `Enter`,
/// `CapsLock`, `Shift`). Keys without a name of their own stay
/// `Unidentified`.
fn key_name(code: &event::KeyCode) -> String {
    use event::{KeyCode as K, MediaKeyCode as M, ModifierKeyCode as Mod};
    match code {
        K::Char(c) => c.to_string(),
        K::Enter => "Enter".into(),
        K::Esc => "Escape".into(),
        // Tab is the app's own (menu or list), as it was in the old terminal app.
        // Under the name Tab nsh would also move its focus to the next control, and
        // the next Space would press that control instead of marking the row; so it
        // is sent as a key of its own, which `keys.rs` binds. (Shift+Tab, which the
        // terminal has a code of its own for, is the same.)
        K::Tab | K::BackTab => "F24".into(),
        K::Backspace => "Backspace".into(),
        K::Delete => "Delete".into(),
        K::Insert => "Insert".into(),
        K::Home => "Home".into(),
        K::End => "End".into(),
        K::PageUp => "PageUp".into(),
        K::PageDown => "PageDown".into(),
        K::Left => "ArrowLeft".into(),
        K::Right => "ArrowRight".into(),
        K::Up => "ArrowUp".into(),
        K::Down => "ArrowDown".into(),
        K::F(number) => format!("F{number}"),
        K::CapsLock => "CapsLock".into(),
        K::ScrollLock => "ScrollLock".into(),
        K::NumLock => "NumLock".into(),
        K::PrintScreen => "PrintScreen".into(),
        K::Pause => "Pause".into(),
        K::Menu => "ContextMenu".into(),
        K::Media(media) => match media {
            M::Play => "MediaPlay",
            M::Pause => "MediaPause",
            M::PlayPause => "MediaPlayPause",
            M::Reverse => "MediaReverse",
            M::Stop => "MediaStop",
            M::FastForward => "MediaFastForward",
            M::Rewind => "MediaRewind",
            M::TrackNext => "MediaTrackNext",
            M::TrackPrevious => "MediaTrackPrevious",
            M::Record => "MediaRecord",
            M::LowerVolume => "AudioVolumeDown",
            M::RaiseVolume => "AudioVolumeUp",
            M::MuteVolume => "AudioVolumeMute",
        }
        .into(),
        K::Modifier(modifier) => match modifier {
            Mod::LeftShift | Mod::RightShift => "Shift",
            Mod::LeftControl | Mod::RightControl => "Control",
            Mod::LeftAlt | Mod::RightAlt => "Alt",
            Mod::LeftSuper | Mod::RightSuper | Mod::LeftMeta | Mod::RightMeta => "Meta",
            Mod::LeftHyper | Mod::RightHyper => "Hyper",
            Mod::IsoLevel3Shift | Mod::IsoLevel5Shift => "AltGraph",
        }
        .into(),
        K::Null | K::KeypadBegin => "Unidentified".into(),
    }
}
