# Reference

This page summarizes the search model, interfaces, and terminology. Search strings always follow `Config::check()` in `lib/src/config.rs`; when in doubt, use `factoriosrc-tui new --help` or the GUI Help window for the exact field descriptions.

## Rules

`rule_str` uses the same general notation as Golly and the Life community:

- [Life-like outer-totalistic rules](https://conwaylife.com/wiki/Life-like_cellular_automaton) (`B3/S23`): Moore, von Neumann, and hexagonal neighborhoods.
- [Higher-range outer-totalistic rules](https://conwaylife.com/wiki/Higher-range_outer-totalistic_cellular_automaton): Moore, von Neumann, cross, hash, and hexagonal neighborhoods, with neighborhood size at most 24.
- [Isotropic non-totalistic rules](https://conwaylife.com/wiki/Isotropic_non-totalistic_rule): range-1 Moore and range-1 hexagonal (emulated on a square grid). Hexagonal isotropic non-totalistic rules must use the class letters `o`, `m`, and `p`; otherwise they are read as outer-totalistic rules.
- [Non-isotropic rules](https://conwaylife.com/wiki/Non-isotropic_rule) in MAP form: range-1 Moore, von Neumann, and hexagonal neighborhoods.
- [Generations rules](https://conwaylife.com/wiki/Generations): up to 255 states, with any of the neighborhoods above.

The search world supports rules containing `B0`, but cells outside the searched box then follow a uniform periodic background instead of being dead. The searched period must be a multiple of the background period. For `B0` rules that also contain the maximum survival condition, the background is permanently alive.

The app supports a narrower rule set than the `ca-rules2` parser crate; see [ca-rules2/README.md](../ca-rules2/README.md) for parser-level details.

## Symmetry

The symmetry notation is shared with rlifesrc, qfind, and Logic Life Search. Symmetry names are case-sensitive; `factoriosrc-tui new --help` prints the exact CLI values (including `D4x`).

| Value | Meaning | Requirements |
| --- | --- | --- |
| `C1` | No symmetry | Any world/translation |
| `C2` | 180° rotation | `dx = dy = 0` |
| `C4` | 90° rotation | Square world, no diagonal width, `dx = dy = 0` |
| `D2\|` | Horizontal reflection | No diagonal width, `dx = 0` |
| `D2-` | Vertical reflection | No diagonal width, `dy = 0` |
| `D2\` | Diagonal reflection | Square world, `dx = dy` |
| `D2/` | Antidiagonal reflection | Square world, `dx = -dy` |
| `D4+` | Horizontal and vertical reflections | No diagonal width, `dx = dy = 0` |
| `D4x` | Diagonal and antidiagonal reflections | Square world, `dx = dy = 0` |
| `D8` | All rotations and reflections | Square world, no diagonal width, `dx = dy = 0` |

The symmetry must also be compatible with the rule. Invalid combinations are rejected during configuration validation.

## Transformations

Transformations give the symmetry of a translated pattern. At each period boundary, the cell at position `(x, y)` on the `p`-th generation has the same state as the cell at position `T(x + dx, y + dy)` on the 0-th generation, where `T` is the transformation around the center of the world. The transformation must be compatible with the configured symmetry and geometry.

| Value | Meaning | Requirements |
| --- | --- | --- |
| `R0` | Identity | Any translation |
| `R1` | 90° clockwise rotation | Square world, no diagonal width, `dx = dy = 0` |
| `R2` | 180° rotation | `dx = dy = 0` |
| `R3` | 270° clockwise rotation | Square world, no diagonal width, `dx = dy = 0` |
| `S0` | Vertical reflection | No diagonal width, `dy = 0` (`dx` is allowed) |
| `S1` | Diagonal reflection | Square world, `dx = dy` |
| `S2` | Horizontal reflection | No diagonal width, `dx = 0` (`dy` is allowed) |
| `S3` | Antidiagonal reflection | Square world, `dx = -dy` |

For rotations, a nonzero translation would move the rotation center away from the center of the world box. For reflections, translation along the reflection axis is allowed and gives a glide reflection; translation perpendicular to the axis is rejected because it moves the mirror axis away from the center of the world box.

## Search settings

- **Width / Height**: dimensions of the searched box in cells. A square world is required by some symmetries and transformations.
- **Period**: number of generations in the repeating cycle.
- **DX / DY**: translation applied over one period. Positive `dx` moves the pattern left; positive `dy` moves it up.
- **Diagonal width**: if set to `n`, cells with `|x - y| >= n` are fixed to the background state. This is useful for diagonal spaceships.
- **Search order**: `row`, `column`, or `diagonal`. Automatic mode chooses based on the world geometry; diagonal order requires a square world.
- **Reverse search order**: start the spatial traversal from the far side (last row, column, or diagonal first) while keeping the generations of each cell in ascending order. The front optimization does not depend on the traversal direction.
- **New state**: state guessed first for an unknown cell: `dead` guesses the background state of the cell's generation, `alive` guesses the opposite state, and `random` guesses uniformly over the rule's states. For rules without `B0` these are literal dead and alive. Set **Seed** for a reproducible search.
- **Random probability**: optional percent (0–100) chance of guessing the non-background state when **New state** is `random`; two-state rules only (default unset, uniform random).
- **Max population**: optional upper bound. For periods greater than 1 it applies to the minimum population across the generations.
- **Reduce max population**: after finding a solution, lower the bound to its population minus one to search for smaller patterns.
- **Skip subperiod**: skip patterns whose fundamental period is smaller than the configured period (default on).
- **Skip subsymmetry**: skip patterns whose symmetry group properly contains the configured symmetry (default off).
- **Disable front**: disable non-empty front pruning (default off), allowing all-background patterns and all translations. Useful for differential testing.
- **Known cells**: cells pinned before the search. See below.
- **Experimental search options** (`--phase-saving`, `--lookahead`, `--backjump`, `--nogood`, `--nogood-capacity`, `--activity`): disabled by default. None is a general speedup over the plain search; they are workload-dependent and may be slower. Lookahead, backjumping, and nogoods require two-state rules. See `factoriosrc-tui new --help` and the GUI Help window for field descriptions.

## Known cells

Known cells are given as `x,y,t,state`, where `x`/`y` are cell coordinates inside the world, `t` is the generation, and `state` is `alive`, `dead`, or a numeric state number for Generations rules.

From the CLI, repeat `-k/--known-cell`, or use `--known-cells-file PATH`. A known-cells file has one `x,y,t,state` entry per line; blank lines and lines starting with `#` are ignored.

Known cells can also be imported from RLE with `--known-cells-rle STRING` or `--known-cells-rle-file PATH`, placed at `(0, 0)` starting at generation `0`:

- `?` leaves a cell unknown; `b` or `.` pins dead and `o` pins alive. `A`..`Z` pin states 1..26 (`A` is `o`), and `p`..`y` prefixes pin higher Golly states (`pA` is 25).
- Blocks separated by `!` map to generations `0, 1, ...`. Newlines inside a block are just whitespace.
- With both `x = W` and `y = H` in the header, omitted cells inside that `W` by `H` box are pinned dead and only `?` stays unknown. Without both fields, omitted cells stay unknown.
- `#` comment lines are skipped, and `rule` in the header is ignored (it does not change the configured rule).

Example (`?o?` on generation 0 and `o` on generation 1):

```rle
x = 3, y = 1
?o?!o!
```

In the TUI, select **Known cells** in the configuration form to open the known-cells editor. In the desktop GUI and web UI, use **Edit known cells** in the configuration sidebar. Click a cell to cycle `? -> o -> . -> ?`; dragging paints with the same starting result.

The editors accept the same RLE syntax (including Generations dying-state letters, which click-cycling does not set) and skip out-of-bounds imported cells with a count:

- **TUI**: press `i` (or paste directly) for the RLE popup. `Left`/`Right` set `start gen`, `Tab` switches Merge/Replace, `Enter` imports, and `Esc` closes the popup.
- **GUI / web UI**: expand **Import / export RLE** in the Known Cells window to paste RLE (`Ctrl+V`/browser paste works) and choose offsets, Merge, or Replace gens. **Load current gen into text** loads the current generation for text editing; click **Apply** on the window to save.

Cell constraints are checked against the world size and period; all known cells in the final configuration must lie inside the current world.

## Apgcode output

apgcode is available for two-state rules only. Only `Alive` cells encode as 1; dead and unknown cells encode as 0. Two formats are produced:

- **Cycle apgcode** (`xs<pop>_...`, `xp<period>_...`, or `xq<period>_...`): for complete assignments, using the fundamental period (`--format apgcode` and the non-TUI JSON `apgcode` field).
- **Single-generation apgcode** (`xs<pop>_...`): one generation for copying and `.apgcode` file export. The `xs` prefix is a single-frame container and does not assert a still life.

The Wechsler body is normalized over rotations, reflections, and position, so orientation and box position are not preserved; use RLE when exact placement matters. `.apgcode` export templates write one single-generation file per generation with the `.apgcode` extension, and require a two-state rule.

## Interface notes

### TUI

The TUI starts automatically when stdout is a TTY; otherwise use `--no-tui` or any script-friendly invocation as described in [CLI](cli.md).

- `o`: open configuration.
- Arrow keys / `PgUp` / `PgDn`: pan or scroll.
- `Space`/`Enter`: start or pause; `=`/`-`: change displayed generation; `n`/`p`: browse found solutions.
- `c`: copy current RLE; `a`: copy current generation as apgcode; `h`: help; `q`/`Esc`: quit or close the current overlay.

### GUI and web UI

The configuration sidebar contains the search settings, search controls, and known-cells editor. Once a search is running, the Config, Details, and History buttons control the sidebars around the result view. **Copy RLE** copies the visible generation, and **Copy apgcode** copies it as single-generation apgcode (two-state rules only). Each configuration field label has a **?** button that opens its short help on tap or click; the **Help** window also lists all search, workspace, status, and known-cell actions so no explanation depends on hovering. Its **Option reference** describes every value of **Symmetry**, **Transformation**, **Search order**, and **New state**, including world-size and translation requirements.

The result workspace has **Grid** and **RLE** views. The grid displays the current generation as cells and provides zoom controls plus **Fit**, which shows the whole world; the percentage is relative to Fit. Scrollbars pan the grid when zoomed in. Live grid updates are cached and refreshed at most ten times per second, independently of the search loop.

On narrow windows (below about 720 px), the layout switches to a single pane. The command bar hides the branding, compacts its buttons, and omits unavailable search/copy actions. The configuration or details panel replaces the result workspace while open, and opening one closes the other. The history list stacks above the result instead of sharing a row, and the status bar shows only the current status. Resizing back to a wider window restores the side-by-side layout.

The desktop GUI uses native file dialogs and can export solutions to files. The web UI runs the search in a WebWorker and uses browser downloads/uploads for save files; local result export is not available in the browser. See [save-format.md](save-format.md) for save compatibility.

**Reset** in the TUI configuration form or the GUI/web configuration sidebar restores the editable search settings to their defaults and clears known cells after confirmation. It does not change the current search or its results; in the TUI, the restored settings take effect only when you apply the form.
