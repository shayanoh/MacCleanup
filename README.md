# MacCleanup

[![CI](https://github.com/shayanoh/MacCleanup/actions/workflows/ci.yml/badge.svg)](https://github.com/shayanoh/MacCleanup/actions/workflows/ci.yml)
[![Crates.io](https://img.shields.io/crates/v/maccleanup.svg)](https://crates.io/crates/maccleanup)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A colorful, animated app for macOS, in your terminal or in a native window, that shows where your disk space went and helps you free it **safely**. Open it, see your free space, clean up, and finish with a summary of exactly how much you got back.

Disk numbers on a Mac are misleading: APFS clones (what pnpm uses for `node_modules`) look full-size but cost nothing, and Time Machine snapshots keep deleted files alive. MacCleanup works out what deleting something will *really* free, and shows it before you commit.

## What it does

- **Explore your disk.** A fast multithreaded scan of your home folder (or any folder) with live sizes, share bars, a treemap and bar graph, fzf-style filtering, and sorting by size, real on-disk size, what a delete would free, or last modified. Keyboard (vim-style) and mouse.
- **Clean caches and old project output.** One list of things that come back by themselves: `node_modules`, Rust `target`, Xcode DerivedData, Flutter builds, and the caches of pnpm, npm, Yarn, Go, uv, pip, Homebrew, Cargo and more. Built programs and bundles are kept unless you pick them yourself. Tool caches are cleaned with the tool's own command. Temporary files, per-user caches, logs and crash reports are listed too, and one a program has open is locked and names the program.
- **Find duplicate files.** Press `u` on a folder (or search everything from the Duplicates page): equal files are grouped, one copy of each always stays, and clones that already share disk space are called out.
- **Clean up Docker.** Images, containers, volumes and build cache with exact shared/unique sizes, a look inside images and volumes, and a trim that gives the space back to your Mac.
- **Delete Time Machine local snapshots** and see about how much each one holds.
- **Remove old runtimes.** Node versions (fnm, nvm), global npm/pnpm packages, Corepack, uv Pythons and tools, Rust toolchains, cargo binaries, Android SDK parts and iOS simulators, flagged when they are the default or a project asks for them.
- **Uninstall apps completely**, with the caches, preferences and support folders they leave behind, and find **leftovers** of apps that are already gone.
- **Honest results.** When you quit, it prints how much space you truly freed: the volume's free space now against when you started.

## Safe by design

- Nothing is deleted without a review screen listing every item and its size.
- Deleting *moves* items to `~/ToBeDeleted` first. You can restore them, or empty the folder when you are sure. Moved data counts as "pending", never "freed".
- Irreversible actions (permanent delete, Docker removals, tool commands) need an explicit `y`; `Enter` never confirms them.
- System paths, keychains, mail, `.ssh`, Photos libraries and more are protected and cannot be marked.
- The network is used only when you press `u` on the Uninstall page's Updates tab, after it says what it sends (`--offline` turns update checks off; `brew` and Docker commands you run can still download).
- Your password is never asked for, read or stored. The only admin step, removing root-owned app files, uses macOS's own prompt.

Details: [docs/safety.md](docs/safety.md).

## Install

MacCleanup is macOS only. One program, `maccleanup`, drawn by [Native Shell](https://nsh.dev): in the terminal by default, and in a window with `maccleanup --gui` when it was built with the `gui` feature. Both show the same pages from the same code.

`--gui` works only with the `gui` feature. `maccleanup-gui` is installed with that feature too, for backwards compatibility: it was the window program's name before the two became one, and now just runs the `maccleanup` beside it with `--gui` and any other arguments you give it.

Docker, Time Machine and the other tools are only needed for their own pages.

### From a GitHub release

Each [release](https://github.com/shayanoh/MacCleanup/releases) has these files for Apple Silicon (`aarch64-apple-darwin`) and for Intel (`x86_64-apple-darwin`), each with a `.sha256` file (releases up to 0.10.0 have only the `tar.gz`):

| File | Holds |
|---|---|
| `maccleanup-vX.Y.Z-<target>.tar.gz` | the terminal app, `maccleanup` |
| `maccleanup-gui-vX.Y.Z-<target>.zip` | the same program built with the window: `maccleanup` (run it with `--gui`) and `maccleanup-gui`, a tiny launcher kept for backwards compatibility |

Check a download against its `.sha256` file, unpack it, and remove the quarantine flag (the programs are not signed or notarized, so macOS blocks one downloaded in a browser). If your browser already unpacked the download (Safari does), skip to the `xattr` line. With Apple Silicon and version `X.Y.Z`:

```bash
# the terminal app
shasum -a 256 -c maccleanup-vX.Y.Z-aarch64-apple-darwin.tar.gz.sha256
tar -xzf maccleanup-vX.Y.Z-aarch64-apple-darwin.tar.gz
xattr -dr com.apple.quarantine maccleanup-vX.Y.Z-aarch64-apple-darwin
./maccleanup-vX.Y.Z-aarch64-apple-darwin/maccleanup

# with the window: start it from a terminal too (it is a program, not a .app)
shasum -a 256 -c maccleanup-gui-vX.Y.Z-aarch64-apple-darwin.zip.sha256
unzip maccleanup-gui-vX.Y.Z-aarch64-apple-darwin.zip
xattr -dr com.apple.quarantine maccleanup-gui-vX.Y.Z-aarch64-apple-darwin
./maccleanup-gui-vX.Y.Z-aarch64-apple-darwin/maccleanup --gui   # or ./maccleanup-gui-vX.Y.Z-aarch64-apple-darwin/maccleanup-gui
```

### With cargo

Needs a [Rust toolchain](https://rustup.rs), 1.100 or newer.

```bash
cargo install maccleanup                  # the terminal app only
cargo install maccleanup --features gui   # the terminal app and the window (maccleanup --gui), plus maccleanup-gui
```

The program lands in `~/.cargo/bin`, which `rustup` normally puts on your `PATH`.

### From source

```bash
git clone https://github.com/shayanoh/MacCleanup.git
cd MacCleanup
cargo run --release                         # run the terminal app
cargo run --release --features gui -- --gui # run the window
cargo install --path . --features gui       # install it with the window
```

No Node, no `nsh` command and no other tool is needed: it is plain `cargo`.

## Use it

```bash
maccleanup                  # scan your home folder
maccleanup ~/Developer      # explore another folder
maccleanup --help           # all options
```

| Option | What it does |
|---|---|
| `[PATH]` | Folder to explore (default: your home folder) |
| `--holding-dir <DIR>` | Where soft-deleted items go (default: `~/ToBeDeleted`) |
| `--gui` | Open the window instead of the terminal app (only when built with the `gui` feature) |
| `--ascii` | ASCII-only characters, for terminals without Nerd Font / Unicode support |
| `--no-animation` | Turn off animations |
| `--offline` | Turn off update checks |

Move with `j`/`k` and `h`/`l`, mark with `space`, review and delete with `d`, filter with `/`, switch pages with `1` to `9` and `0`, quit with `q`. All keys: [docs/keys.md](docs/keys.md).

**Tips**

- The look assumes a [Nerd Font](https://www.nerdfonts.com/) in your terminal; use `--ascii` if you have none.
- Scanning some folders needs **Full Disk Access** for your terminal app (System Settings > Privacy & Security > Full Disk Access). The app tells you when it is missing and keeps working with what it can read.
- Deleting works inside your home folder, plus the app files the Uninstall and Leftovers pages find and the temporary, cache and log entries Caches & Projects lists (never one a program has open). Everything else is protected.

## Documentation

- [Features in detail](docs/features.md): every page, column and rule
- [Keys and mouse](docs/keys.md)
- [Safety](docs/safety.md)
- [Known limits and roadmap](docs/known-limits.md)
- [Development](docs/development.md): build, test, design documents

## License

[MIT](LICENSE)
