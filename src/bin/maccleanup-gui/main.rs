//! The desktop front end (built with `--features gui`).

fn main() {
    if let Err(e) = tauri::Builder::default().run(tauri::generate_context!()) {
        eprintln!("maccleanup-gui: {e}");
        std::process::exit(1);
    }
}
