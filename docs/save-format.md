# Save File Format

Search state is saved as JSON. TUI saves and desktop GUI/web saves use different top-level layouts and are **not interchangeable**.

## Compatibility

| Save source | Loads in TUI | Loads in desktop GUI | Loads in web UI |
| --- | --- | --- | --- |
| TUI | Yes | No | No |
| Desktop GUI | No | Yes | Yes |
| Web UI | No | Yes | Yes |

The desktop GUI and web UI share the same browser-compatible save structure. A file can be moved between them, for example by downloading it from the web UI and opening it in the desktop GUI.

The current save format version is `1`. New saves contain a top-level `format_version` field.

- Saves without `format_version` (from pre-release 0.1.0 files) are treated as version `1`.
- Unknown `format_version` values are rejected with an error instead of being loaded with guessed semantics.
- Unknown fields in a save are ignored so that removing an option does not break old save files. In particular, removed experimental fields such as `pair_consistency` and `nogood_guard` are ignored.
- Fields added after format version 1 use defaults when missing: `skip_subperiod` defaults to `true`; `skip_subsymmetry`, `reverse_search_order`, and `disable_front` default to `false`; `random_probability` defaults to `null` (`None`).
- A save file contains the search world, configuration, RNG state, population bounds, frontier count, stack, and search status. Learned nogoods and other heuristic state are not preserved and may be discarded when loading; loading can change the path taken by heuristic search modes, but not the intended solution set.
- The TUI additionally stores its displayed generation and found solutions so you can continue browsing after loading. The GUI/web format stores its own runtime controls (`step`, `increase_world_size`, `no_stop`, `export`).

## Loading and saving

- TUI: `factoriosrc-tui load save.json` loads a file; use `--save path` to write elsewhere on exit. Non-TUI mode loads the file and runs the search, but `--save` is ignored there.
- Desktop GUI: use the Load and Save buttons; native file dialogs are used.
- Web UI: browser file picking or drag & drop loads a save; Save downloads `save.json`.

Save files are JSON text and can be inspected or copied like any other text file. When reporting a problem, include the version from `factoriosrc-tui --version` or the web UI header, and if possible the save file.
