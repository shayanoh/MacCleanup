//! The native question for steps that cannot be undone. It is shown from Rust,
//! so a page cannot answer it: the page never gets a dialog permission.

use maccleanup::bridge::NativePrompt;
use tauri_plugin_dialog::{
    DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
};

use crate::glue::{Asker, NativeAsker};

const YES: &str = "Yes, do it";
const NO: &str = "Cancel";

impl Asker for NativeAsker {
    /// Blocks until answered, so it must run off the main thread: Tauri runs
    /// command handlers on a worker thread. Only the yes button means yes;
    /// closing the dialog or Esc means no.
    // shortcut: the yes button is the system's first (default) button, the
    // dialog crate cannot make Cancel the default; one stray Return confirms.
    fn ask(&self, p: &NativePrompt) -> bool {
        let answer = self
            .0
            .dialog()
            .message(&p.body)
            .title(&p.title)
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                YES.to_string(),
                NO.to_string(),
            ))
            .blocking_show_with_result();
        matches!(answer, MessageDialogResult::Custom(s) if s == YES)
    }
}
