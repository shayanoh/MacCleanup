//! THROWAWAY SPIKE: opens the session like `maccleanup-gui` does, then runs
//! the nsh app on the machine's native backend (AppKit on macOS).

use maccleanup::accounting::Accounting;
use maccleanup::bridge::{Bridge, Command, PageName};
use maccleanup::safety::Policy;
use maccleanup::scan::Scanner;
use maccleanup::session::Session;
use maccleanup::softdelete::Holding;
use maccleanup::{startup, volume};
use nsh_platform_macos as platform;

fn open_bridge() -> Result<Bridge, String> {
    // The first argument, if any, is the scan root (the spike's only option).
    let root_arg = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let paths = startup::resolve(root_arg.as_deref(), None).map_err(|e| format!("{e:#}"))?;
    let holding = Holding::open(paths.holding_dir.clone())
        .map_err(|e| format!("cannot create {}: {e}", paths.holding_dir.display()))?;
    let policy = Policy::new(&paths.home, &paths.holding_dir);
    let scanner = Scanner::new(Scanner::default_threads());
    let root = scanner.scan_root(&paths.root);
    let free =
        volume::free_space(&paths.root).map_err(|e| format!("cannot read free space: {e}"))?;
    let mut session = Session::new(scanner, root, policy, holding, Accounting::new(free));
    session.set_temp_roots(maccleanup::catalog::tempfiles::temp_roots(&paths.home));
    let mut bridge = Bridge::new(session);
    bridge
        .handle(Command::Show {
            page: PageName::Home,
        })
        .map_err(|e| format!("cannot show Home: {e:?}"))?;
    Ok(bridge)
}

fn main() -> std::process::ExitCode {
    env_logger::init();
    match open_bridge() {
        Ok(bridge) => nsh_app_maccleanup_nsh::install(bridge),
        Err(e) => {
            eprintln!("nsh-spike: {e}");
            return std::process::ExitCode::from(2);
        }
    }
    platform::run_app(
        platform::AppSource::Rust(platform::Root::of::<nsh_app_maccleanup_nsh::App>()),
        platform::AppOptions {
            title: "MacCleanup NSH".to_owned(),
            size: (900, 700),
            ..Default::default()
        },
    )
}
