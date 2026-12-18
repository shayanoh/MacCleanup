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
    /// Blocks until answered, so it must run off the main thread (the
    /// `command` handler is `async` for that). Only the yes button means yes;
    /// closing the dialog or Esc means no.
    fn ask(&self, p: &NativePrompt) -> bool {
        let answer = self
            .0
            .dialog()
            .message(&p.body)
            .title(&p.title)
            .kind(MessageDialogKind::Warning)
            .buttons(buttons())
            .blocking_show_with_result();
        matches!(answer, MessageDialogResult::Custom(s) if s == YES)
    }
}

/// The first button is the one `Return` presses, so it is Cancel.
fn buttons() -> MessageDialogButtons {
    MessageDialogButtons::OkCancelCustom(NO.to_string(), YES.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn return_means_cancel() {
        assert!(matches!(
            buttons(),
            MessageDialogButtons::OkCancelCustom(first, _) if first == NO
        ));
    }
}
