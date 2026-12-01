// The GUI's build step. Without `--features gui` this does nothing, so a plain
// `cargo install maccleanup` compiles no Tauri crate and needs no Node.
fn main() {
    #[cfg(feature = "gui")]
    {
        // The web files are committed; only a deleted `dist/` gets here.
        if !std::path::Path::new("gui-web/dist/index.html").exists() {
            panic!("build gui-web first: pnpm -C gui-web install && pnpm -C gui-web build");
        }
        tauri_build::build();
    }
}
