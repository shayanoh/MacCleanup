//! `maccleanup-gui`, kept so that `cargo install maccleanup --features gui`
//! still installs the name it installed before the two programs became one.
//! It runs the `maccleanup` beside it (or on `PATH`) with `--gui` and
//! whatever it was given, and becomes that program: same pid, same exit code.

use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, exit};

fn main() {
    let beside: Option<PathBuf> = std::env::current_exe()
        .ok()
        // through a symlink to the folder that holds both programs
        .and_then(|exe| exe.canonicalize().ok())
        .and_then(|exe| exe.parent().map(|dir| dir.join("maccleanup")))
        .filter(|path| path.is_file());
    let program = beside.unwrap_or_else(|| PathBuf::from("maccleanup"));
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut command = Command::new(&program);
    if !args.iter().any(|a| a == "--gui") {
        command.arg("--gui");
    }
    let error = command.args(&args).exec();
    eprintln!(
        "maccleanup-gui: cannot start {}: {error}",
        program.display()
    );
    exit(127);
}
