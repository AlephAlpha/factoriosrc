# factoriosrc

Search for patterns in [Factorio (R3,C2,S2,B3,N+)](https://conwaylife.com/forums/viewtopic.php?f=11&t=6166) and other cellular automata, using an algorithm similar to [rlifesrc](https://github.com/AlephAlpha/rlifesrc).

The project includes a text UI (TUI), an egui desktop GUI, and an egui web UI. It is still work in progress: most development has been done by AI agents, so there may be bugs. Please report any issues you find.

Try it in your browser: <https://alephalpha.github.io/factoriosrc/>.

## Build

Install [Rust](https://rustup.rs/), then:

```bash
cargo build --release
```

## Quick start

### TUI and CLI

Search for a c/2 spaceship with [D2-](https://conwaylife.com/wiki/Static_symmetry#D2) symmetry in a 30x10 bounding box:

```bash
cargo run --bin factoriosrc-tui --release -- new 30 10 2 -x 1 -s D2-
```

Search for a c/3 spaceship in [Hash (R2,C0,S4-6,B5-6,N#)](https://conwaylife.com/forums/viewtopic.php?t=6202), and save the search state on exit:

```bash
cargo run --bin factoriosrc-tui --release -- new 30 8 3 -x 1 -r R2,C0,S4-6,B5-6,N# --save save.json
```

Save every found solution as compact RLE files:

```bash
cargo run --bin factoriosrc-tui --release -- new 30 10 2 -x 1 -s D2- --no-stop \
  --export-results "results/{rule}_{width}x{height}_{dx},{dy}_{symmetry}_{index:04}.rle"
```

Resume a saved search:

```bash
cargo run --bin factoriosrc-tui --release -- load save.json
```

In an interactive terminal the TUI starts; otherwise the program falls back to non-TUI output. Add `--no-tui` to force non-TUI output (with `--format rle`, `json`, `human`, or `apgcode`).

TUI controls:

- `o`: open the configuration form.
- Arrow keys / `PgUp` / `PgDn`: pan or scroll.
- `c` / `a`: copy the current RLE text / generation apgcode.
- `h`: open the help window.

See [docs/cli.md](docs/cli.md) for the command-line reference and non-TUI JSON output, and [docs/reference.md](docs/reference.md) for rules, symmetries, settings, and controls.

### Desktop GUI

```bash
cargo run --bin factoriosrc-egui --release
```

Each setting has a `?` help button, and the Help window provides the full reference. The configuration sidebar contains the search settings and known-cells editor; use the Config, Details, and History buttons to show or hide panels while viewing results. The workspace switches between Grid and RLE views with zoom controls and Fit, and uses a single-pane layout on narrow windows. On X11 HiDPI displays, you may need `WINIT_X11_SCALE_FACTOR=2`.

The desktop GUI uses native file dialogs for save/load and writes exported results to files.

### Web UI

Build and serve locally:

```bash
rustup target add wasm32-unknown-unknown
cargo install --locked trunk
cd egui
trunk serve
```

Build the static site into `egui/dist/`:

```bash
trunk build --release
```

The web UI runs the search in a WebWorker, so it continues while the tab is in the background. Save/load uses browser file downloads and file picking (or drag & drop). It shares the Grid/RLE viewer, tap-accessible help, and narrow-screen layout with the desktop GUI. The same search runs in the browser, but result export to local files is not supported there.

## Documentation

- [docs/reference.md](docs/reference.md): supported rules, symmetries, transformations, settings, known cells, and UI controls.
- [docs/cli.md](docs/cli.md): TUI/CLI options, examples, and non-TUI JSON output.
- [docs/save-format.md](docs/save-format.md): save file format version and compatibility.
- [CHANGELOG.md](CHANGELOG.md)
- [ROADMAP.md](ROADMAP.md)

## License

This project is licensed under the MIT License; see [LICENSE](LICENSE).
