//! The window's two fonts, the ones the web page used (both SIL OFL 1.1, the
//! licenses are beside the files): Hanken Grotesk for the interface and
//! Bricolage Grotesque for the display text (brand, big numbers, titles).
//! They are registered when the window starts; a terminal draws with its own
//! font and does not carry them.

/// The interface font.
pub const UI: &str = "Hanken Grotesk";
/// The display font, under the name the variable file registers itself with
/// (its default instance; the weight still follows the text's).
pub const DISPLAY: &str = "Bricolage Grotesque 96pt ExtraBold";

#[cfg(feature = "gui")]
const FILES: [&[u8]; 2] = [
    include_bytes!("../../assets/fonts/hanken-grotesk-latin-wght-normal.woff2"),
    include_bytes!("../../assets/fonts/bricolage-grotesque-latin-wght-normal.woff2"),
];

/// Hands both fonts to the window; text that names them uses them from then on.
#[cfg(feature = "gui")]
pub fn register() {
    for data in FILES {
        // the answer says why a file is no font; ours are checked by a test
        drop(nsh_core::prelude::register_font(data.to_vec()));
    }
}

#[cfg(not(feature = "gui"))]
pub fn register() {}

#[cfg(all(test, feature = "gui"))]
mod tests {
    use super::*;

    #[test]
    fn the_files_carry_the_names_the_text_uses() {
        let names: Vec<String> = FILES
            .iter()
            .map(|d| nsh_core::font_family(d).expect("a font"))
            .collect();
        assert_eq!(names, [UI, DISPLAY]);
    }
}
