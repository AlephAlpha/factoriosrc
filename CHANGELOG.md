# Changelog

All notable changes to this project are documented here. The format is concise and grouped by release; versions follow [Semantic Versioning](https://semver.org/).

## 0.3.0 - 2026-12-31

### Added

- Independent brute-force completeness oracle in `lib/tests/completeness.rs`. It checks rule transitions, periodic boundary conditions, symmetries, transformations, known cells, diagonal width, population bounds, skip options, and experimental modes on small worlds, with curated and randomized configurations.
- `skip_subperiod` (default `true`) and `skip_subsymmetry` (default `false`) configuration fields, CLI flags (`--skip-subperiod <BOOL>`, `--skip-subsymmetry <BOOL>`), TUI fields, and GUI checkboxes. Old save files without these fields load with the documented defaults.
- `reverse_search_order` configuration field, `--reverse-search-order` CLI flag, TUI field, and GUI checkbox. It reverses the spatial traversal while keeping ascending generations within each cell; the front optimization is unchanged.
- `disable_front` configuration field (default `false`), `--disable-front <BOOL>` CLI option, TUI field, and GUI/web checkbox. It disables non-empty front pruning so all-background patterns and all translations can be found.
- RLE import for known cells via `--known-cells-rle` and `--known-cells-rle-file`, and in the TUI and GUI known-cells editors (`?` leaves a cell unknown and `!` separates generations).
- `random_probability` configuration field (optional percentage `0` to `100`), `--random-probability <PERCENT>` CLI option, TUI field, and GUI/web control. Biases `random` new-state guesses on two-state rules.
- apgcode output for two-state rules: `--format apgcode` and an `apgcode` field in non-TUI JSON, `.apgcode` templates for result file export, and Copy apgcode controls in the TUI (`a`) and GUI/web.
- `Reset` controls in the TUI configuration form and GUI/web configuration sidebar. After confirmation they restore the editable search settings and known cells to defaults without changing the current search or its results.
- Cell-grid result viewer in the GUI and web workspace, with Grid/RLE switching, zoom controls, and Fit. Results are cached by source and generation; live grids refresh at most ten times per second and never add rendering work to the search thread or WebWorker.
- Tap-accessible help in the GUI and web UI: each configuration field label has a `?` button that opens its help in a popup, and the Help window now also lists status metrics, Reset, and the known-cells grid and RLE actions so no tooltip text is hover-only. Its Option reference explains every Symmetry, Transformation, Search order, and New state value, including compatibility requirements.
- Responsive single-pane layout for narrow GUI and web windows: the command bar hides branding and unavailable actions, Config and Details replace the result workspace while open, the history list stacks above the result, and the status bar shows only the primary status.

### Changed

- `World::increase_world_size` now returns `Result<(), ConfigError>` and leaves the world unchanged on error; the TUI status bar and GUI status panel display growth errors and stop increasing the world size.
- Updated the result-grid palette with a neutral dead-cell background, a clearer green for live cells, and a distinct warm sequence for successive dying states in multi-state rules.
- For rules with `B0`, `NewState::Dead` now guesses the background state of the cell's generation and `NewState::Alive` guesses its opposite, matching rlifesrc's background-relative semantics. For rules without `B0`, the guesses remain literal dead and alive.
- Reduced the Miri test workloads: small worlds, bounded or trimmed searches, and von Neumann MAP rules for the non-totalistic table paths. The Miri suite keeps unsafe-path coverage while cutting wall time substantially (about 72 s versus 873 s locally with all features).
- Corrected the `Config::transformation` documentation (and the reference page) to match the coordinate wrap used by the engine and rlifesrc, especially for quarter-turn rotations.
- Bumped all workspace crates to 0.3.0.

### Fixed

- Fixed GUI Known Cells editor window height growth after resizing and missing scrollbars on the grid and summary lists; fixed text overflow in the Help and Details views on narrow windows.
- Kept the cursor and input tail visible inside the TUI configuration form when editing long values on narrow terminals.

## 0.2.0 - 2026-12-17

### Added

- Experimental SAT-inspired search options, all disabled by default:
  - `--phase-saving`: remember each cell's last assigned state and try it before `new_state`.
  - `--lookahead`: probe both states with bounded propagation before guessing (two-state rules only; does not change the branching cell).
  - `--activity`: choose the most conflict-active cell within a small window of the search chain.
  - `--backjump`: 1-UIP-style conflict analysis with non-chronological backtracking (two-state rules only).
  - `--nogood` and `--nogood-capacity`: exact-position nogood learning and propagation, with a configurable or world-scaled database (two-state rules only; nogoods are valid only in the current world).
  - None of these is a general speedup over the plain search; results are workload-dependent. Mechanisms, limits, and benchmarks are documented in [`docs/dev/sat-ideas.md`](docs/dev/sat-ideas.md).
- Search support for `B0` rules using a uniform periodic background (including the permanently alive background for `B0` with `S-max`), period validation against the background period, and updated front optimization. The app also accepts MAP rule strings.
- Result export: `--export-results <TEMPLATE>` in the TUI and the equivalent GUI setting write each found solution as compact RLE files, with per-generation output, placeholders, zero-padding, filename sanitization, automatic directories/extension, and `_g<generation>` suffixes when needed.
- Non-TUI CLI improvements: `--no-stop` now continues enumeration after a solution; JSON output includes `min_population`, `max_population`, `steps`, `world_size`, `search_stats`, `nogood_capacity`, `nogood_entries`, and nogood statistics; human output includes the step count.
- Canonical benchmark harness (`scripts/bench.py`, `scripts/bench_cases.json`, `just bench-canonical`) and internal notes for the SAT exploration and capacity study.
- User documentation (`docs/reference.md`, `docs/cli.md`, `docs/save-format.md`), a documentation index in `README.md`, `ROADMAP.md`, and `CHANGELOG.md`.
- Explicit save format version (`format_version = 1`) in TUI, GUI, and web save files. Unversioned pre-release saves are loaded as version 1; unknown versions are rejected.
- Web UI version label and GitHub link.

### Changed

- Experimental search options are grouped under Experimental in the CLI/TUI/GUI and remain opt-in. The default plain search keeps a separate const-generic hot path without heuristic bookkeeping.
- Internal developer/agent notes moved to `docs/dev/`; README trimmed and the TODO list moved to `ROADMAP.md`.
- CLI help grouped into Search control, Output, and Experimental sections, and `--save` is documented as TUI-only.
- Translation validation now covers both symmetry and transformation: rotations require zero translation, reflections allow glide translation along the mirror axis, and perpendicular translation is rejected. The GUI updates translation fields to match the active condition.
- Trimmed redundant UI hints and help-window text, and removed meta-help about reading tooltips and the field reference. Short help for experimental options now consistently states that they are not a general speedup over plain search.
- Shortened the export-result tooltip; full template placeholders are documented in `docs/cli.md`.
- Updated workspace dependencies and build configuration (including egui/eframe, clap, and wasm tooling).
- Bumped all workspace crates to 0.2.0.

### Removed

- Removed pre-release experimental prototypes that were not retained: the cost guard (`--nogood-guard`), pair consistency (`--pair-consistency`), and restarts (`--restart`, `--restart-interval`).
- Rejected internal prototypes (two-watched-literal nogoods, recursive clause minimization, LBD-aware eviction, translation-relative and cross-world nogoods, and Luby restarts) are retained only as notes in [`docs/dev/sat-ideas.md`](docs/dev/sat-ideas.md). The SAT exploration is closed; the retained mechanisms stay opt-in.

### Fixed

- Added the missing `--version` flag to `factoriosrc-tui`.
- Fixed the `"Motion && Symmetry"` configuration heading displaying a doubled ampersand.
- Hid the non-functional `export results` control in the web UI.

## 0.1.0

- Initial git tag. No release artifacts were published.
