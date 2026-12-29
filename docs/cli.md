# CLI Reference

The CLI binary is `factoriosrc-tui`. It starts the TUI when stdout is a TTY, and switches to non-TUI output otherwise. `--no-tui` forces non-TUI mode.

```bash
factoriosrc-tui new [OPTIONS] [WIDTH] [HEIGHT] [PERIOD]
factoriosrc-tui load [OPTIONS] <LOAD>
```

Run `factoriosrc-tui --version` to print the version, and `factoriosrc-tui new --help` / `factoriosrc-tui load --help` for the complete option list and field documentation.

## `new`

Positional arguments are `[WIDTH] [HEIGHT] [PERIOD]` (defaults: `0`, `0`, `1`). In interactive TUI mode, a zero width or height opens the configuration form with default dimensions instead.

Common search options:

| Option | Description |
| --- | --- |
| `-r, --rule-str <RULE>` | Rule string (default `R3,C2,S2,B3,N+`). See [reference.md](reference.md#rules). |
| `-x, --dx <DX>` | Horizontal translation over one period. |
| `-y, --dy <DY>` | Vertical translation over one period. |
| `-d, --diagonal-width <N>` | Diagonal width. |
| `-s, --symmetry <SYMMETRY>` | Symmetry (default `C1`). |
| `-t, --transformation <TRANSFORMATION>` | Transformation (default `R0`). |
| `-o, --search-order <ORDER>` | `row`, `column`, or `diagonal`; omit for automatic selection. |
| `--reverse-search-order` | Start the spatial traversal from the far side, keeping ascending generations per cell. |
| `-n, --new-state <STATE>` | `alive`, `dead` (default), or `random`. For `B0` rules, `dead` is the background state and `alive` is its opposite. |
| `--seed <SEED>` | Random seed, used only with `--new-state random`. |
| `-m, --max-population <N>` | Upper bound on population. |
| `--reduce-max-population` | Lower the population bound as solutions are found. |
| `--skip-subperiod <BOOL>` | Skip patterns with a smaller fundamental period (default `true`). |
| `--skip-subsymmetry <BOOL>` | Skip patterns with a larger symmetry group (default `false`). |
| `--disable-front <BOOL>` | Disable non-empty front pruning (default `false`). |
| `--random-probability <PERCENT>` | Percent chance (0–100) of guessing non-background when `--new-state random` (two-state rules). |
| `-k, --known-cell <X,Y,T,STATE>` | Add a known cell; repeatable. |
| `--known-cells-file <PATH>` | Read known cells from a file. |
| `--known-cells-rle <RLE>` | Import known cells from an RLE string (`?` is unknown, `!` separates generations). |
| `--known-cells-rle-file <PATH>` | Import known cells from an RLE file with the same syntax. |

Search control and output options:

| Option | Description |
| --- | --- |
| `--step <N>` | Display/update interval in search steps. In non-TUI mode, output is printed every `N` steps; if omitted, only the final result is printed. |
| `--increase-world-size` | Restart with a larger world after the search is exhausted. |
| `--no-stop` | Keep searching after the first solution. |
| `--export-results <TEMPLATE>` | Export each found solution as RLE files, or apgcode with `.apgcode` templates. TUI mode only. |
| `--save <PATH>` | Save search state on exit. TUI mode only; ignored with `--no-tui`. |
| `--no-tui` | Force non-TUI output. |
| `--format <FORMAT>` | Non-TUI output format: `rle` (default), `json`, `human`, or `apgcode` (two-state rules). |
| `-g, --generation <GEN>` | Generation to print in non-TUI mode (default `0`). |

Experimental options `--phase-saving`, `--lookahead`, `--backjump`, `--nogood`, `--nogood-capacity`, and `--activity` are all opt-in. See [reference.md](reference.md#search-settings) and `new --help`.

### Result export template

`--export-results` takes a filename template. Supported placeholders are `{rule}`, `{width}`, `{height}`, `{period}`, `{dx}`, `{dy}`, `{symmetry}`, `{transformation}`, `{index}`, `{generation}`, and `{population}`.

- Numeric fields can be zero-padded, for example `{index:04}`.
- `rule`, `symmetry`, and `transformation` are sanitized for filenames; use `{rule:raw}` and similar to keep them unchanged.
- Parent directories are created automatically, and `.rle` is appended if missing (or `.apgcode` for `.apgcode` templates).
- Templates ending in `.apgcode` write single-generation apgcode instead of compact RLE (two-state rules only).
- If the period is greater than 1 and the template has no `{generation}` placeholder, `_g<generation>` is added before the extension.
- All found solutions are written; existing files with the same name are overwritten.

Example:

```bash
factoriosrc-tui new --no-stop 30 10 2 -x 1 -s D2- \
  --export-results "results/{rule}_{width}x{height}_{dx},{dy}_{symmetry}_{index:04}.rle"
```

`--export-results` is ignored in non-TUI mode and is not available in the web UI.

## `load`

```bash
factoriosrc-tui load <LOAD>
```

`<LOAD>` is a JSON save file. If `--save` is omitted, saving on exit uses the loaded path. `--save` is TUI-only. The loaded search can be overridden with `--step`, `--no-stop <true|false>`, `--increase-world-size <true|false>`, `--export-results`, and `--no-tui`; `--generation` overrides the displayed generation in non-TUI mode.

For example:

```bash
factoriosrc-tui load save.json --step 50000 --no-stop true
factoriosrc-tui load save.json --no-tui --format json --generation 1
```

## Non-TUI output

RLE output prints the compact RLE pattern on success. Apgcode output (`--format apgcode`) prints the cycle apgcode on success (two-state rules only). Human output prints a status/summary line and then the RLE. JSON output prints one JSON object per update line.

The JSON object has these fields:

| Field | Meaning |
| --- | --- |
| `status` | `NotStarted`, `Running`, `Solved`, or `NoSolution`. |
| `generation` | Displayed generation. |
| `population` | Population of the displayed generation. |
| `min_population` | Minimum population across all generations of the period. |
| `max_population` | Configured population bound, or `null`. |
| `elapsed_secs` | Elapsed wall time since the command started, in seconds. |
| `steps` | Search steps performed. |
| `cells_checked` | Number of cells checked. |
| `world_size` | Number of cells in the search world, including padding. |
| `nogood_capacity` | Configured/automatic nogood capacity, or `null`. |
| `nogood_entries` | Number of learned nogoods currently stored, or `null`. |
| `search_stats` | Object with `steps` and `conflicts`. |
| `nogood` | `null`, or an object with `learned`, `hits`, `fired`, and `reductions`. |
| `rle` | Compact RLE string when the status is `Solved`, otherwise `null`. |
| `apgcode` | Cycle apgcode when the status is `Solved` (two-state rules), otherwise `null`. |

Example:

```bash
factoriosrc-tui new --no-tui --format json -r B3/S23 3 3 1
```

```json
{"apgcode":"xs4_252","cells_checked":25,"elapsed_secs":0.000034896,"generation":0,"max_population":null,"min_population":4,"nogood":null,"nogood_capacity":null,"nogood_entries":null,"population":4,"rle":"x = 3, y = 3, rule = B3/S23\nbo$obo$bo!","search_stats":{"conflicts":2,"steps":9},"status":"Solved","steps":9,"world_size":25}
```

In non-TUI mode the search cannot be paused and `--save` is ignored. Kill the process or use `--no-stop`/`--step` as appropriate when scripting.
