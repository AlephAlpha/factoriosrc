# AGENTS.md

## Workspace
- This is a Rust workspace with 4 crates: `factoriosrc-lib` in `lib/` (core search engine), `ca-rules2/` (rule parsing), `factoriosrc-tui` in `tui/` (CLI/TUI), and `factoriosrc-egui` in `egui/` (desktop GUI + web UI).
- `factoriosrc-egui` also compiles to `wasm32-unknown-unknown` with Trunk (`trunk build` inside `egui/`, entry `egui/index.html`). The same binary serves two entry points: the eframe UI on the main thread and the search loop in a WebWorker (`egui/src/web.rs`, wired up by `egui/assets/worker.js`). WebWorker protocol changes must keep the `READY` handshake in `spawn_worker` and the pump loop in `worker_start`/`pump_once` in sync.
- Most behavior changes belong in `factoriosrc-lib`. `World` in `lib/src/world.rs` owns the search state and unsafe cell graph; both frontends wrap it.
- Plain and experimental searches share the const-generic `step_impl`, assignment, propagation, and backtracking paths in `lib/src/search.rs` and `lib/src/world.rs`. Keep experimental hooks behind `!PLAIN` (or `Config::is_plain()` at the outer loop) so the default path pays no runtime heuristic bookkeeping, and compare plain performance after touching these paths.
- The non-empty front optimization in `lib/src/world.rs` depends on translation/reflection invariants and on the current rule subset (including `B0` rules, where "empty" means "equal to the background state" and the front covers the first `background_period` generations). Read `docs/dev/front.md` before changing `init_front()`, `front_count`, supported rule families, known-cell constraints, symmetry, transformations, or search-order logic.
- `Config::check()` and `Config::parse_rule()` in `lib/src/config.rs` are the source of truth for validation, supported rules, and automatic search-order selection. Update UI/docs after changing them, not the other way around.
- `docs/dev/` holds internal notes for developers and AI agents. `docs/` holds user-facing documentation; keep user and internal docs separate.
- App-level rule support is narrower than `ca-rules2`: the search app currently accepts rules with neighborhood size `<= 24`, with either 2 states or up to 255 states (Generations rules). Isotropic non-totalistic rules must have a range-1 Moore or hexagonal neighborhood (size `<= 8`), and non-isotropic (MAP) rules must have a range-1 Moore, von Neumann, or hexagonal neighborhood.
- `B0` rules are supported: the cells outside the search range follow a uniform periodic background (`RuleTable::background`), and `Config::check()` requires the period to be a multiple of the background period. For a rule with both `B0` and the maximum survival condition (`S-max`, e.g. `S8`), the background is permanently alive and the population counts dead cells instead.

## Commits
- Do not run `git commit` unless the user explicitly permits that specific commit.
- When a commit is explicitly permitted, use a single GitHub emoji shortcode (text that starts and ends with `:`, for example `:bug:`) as the entire commit message.

## Style
- Match the length and tone of surrounding human-readable text (docs, comments, help strings, `CHANGELOG.md`, `ROADMAP.md`); do not add a long item to a list of short ones.

## Verify
- Normal CI uses stable Rust. Only Miri setup/tests need nightly.
- After making changes, run `cargo fmt` to format the code before committing.
- `just test` now matches `.github/workflows/test.yml` and runs, in order: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test --package factoriosrc-lib --no-default-features`, `cargo test --all-features`.
- Focused checks: `cargo test -p ca-rules2`, `cargo test -p factoriosrc-lib --no-default-features`, `cargo test -p factoriosrc-lib`, `cargo test --all-features`, `cargo test -p factoriosrc-lib test_miri -- --exact`, `cargo check -p factoriosrc-egui --target wasm32-unknown-unknown`.
- If you touch unsafe search internals (`lib/src/world.rs`, `lib/src/search.rs`, `lib/src/cell.rs`), run Miri after `just init`: `cargo +nightly miri test test_miri`.
- Keep Miri tests (`test_miri*` in `lib/src/world.rs`) fast: they are a UB smoke suite, so use tiny worlds and bounded searches, and prefer small-neighborhood rules (for example von Neumann MAP rules) for non-totalistic table paths. Full behavior belongs to the native tests and `lib/tests/completeness.rs`.

## Features
- `factoriosrc-lib` has no default features. The frontends rely on different implicit optional-dependency features: TUI uses `clap` and `serde`; egui uses `documented`; egui's default `save` feature also pulls in `serde`.
- Changes to `Config`, `World`, or public enums need to preserve the `cfg(feature = "...")` derives and serde renames in `lib/src/config.rs`, `lib/src/world.rs`, and `lib/src/symmetry.rs`.
- `factoriosrc-lib` and `ca-rules2` both enable `#![warn(missing_docs)]`; new public API there needs docs or `cargo clippy -- -D warnings` will fail.

## Runtime Quirks
- `factoriosrc-tui` auto-falls back to non-TUI mode when stdout is not a TTY (`tui/src/main.rs`). In agent/CI shells, `cargo run --bin factoriosrc-tui ...` behaves like `--no-tui`.
- Interactive TUI mode defaults `step` to `100_000` in `tui/src/app.rs`; non-TUI mode only gets periodic output if you pass `--step`.
- egui runs the search on a background thread in `egui/src/search.rs`; keep TUI and egui start/pause/no-stop behavior aligned when changing search control flow.
- TUI and egui save files are not interchangeable: TUI serializes `tui::App`, egui serializes `egui::search::Search`. Both include `format_version` and reject unknown versions; see `docs/save-format.md`.
- `just gui` is the quickest GUI debug path because it sets `RUST_LOG=factoriosrc_egui=DEBUG`.

## SAT Ideas Documentation
- `docs/dev/sat-ideas.md` is a concise note about the retained SAT-inspired implementation, its semantic limits, the consolidation status, and a canonical benchmark snapshot. The SAT exploration is closed; reopen it explicitly before adding new SAT-derived options. Treat code, especially `Config::check()`, as the source of truth.
- Keep the status vocabulary precise: `Implemented` means code exists, `Tested` means repository tests cover the stated behavior, `Measured` means a reproducible benchmark result is recorded, and `Proposed` means no current code path exists.
- Update the single benchmark table in place after a unified rerun. Do not append date-specific benchmark or profiling tables; record protocol and environment with the current table instead.
- Keep external comparisons such as LLS as clearly labeled archived snapshots; do not mix them into the canonical factoriosrc table or append one row per rerun. Produce a new canonical table only with `scripts/bench.py` on the benchmark machine.
- Use paths and symbol names rather than line numbers, keep SAT terminology tied to an actual factoriosrc mechanism, and update the status row and detailed section together.
