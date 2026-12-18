# Reference only (not compiled)

The previous front ends, kept while the nsh front end is built, so layout,
colors and animations can be compared with the originals.

- `ratatui/` the terminal app (`src/ui`, `src/app*`, `input.rs`, `anim.rs`,
  `glyphs.rs`, `treemap.rs`, the old `main.rs`, `tests/render.rs`).
- `tauri/` the Tauri shell (`maccleanup-gui/`, `build.rs`, `tauri.conf.json`,
  `capabilities/`, `gen/`). Its web page is still in `../gui-web/`.

Delete this folder (and `gui-web/`) when the switch is final; `main` has the
same code.
