# Roadmap

Long-term direction: after the search core and interfaces mature, factoriosrc may be renamed to `rlifesrc2` and switch its default rule from Factorio to the Life-like rule `B3/S23`. The original [rlifesrc](https://github.com/AlephAlpha/rlifesrc) repository remains available as legacy.

## Features rlifesrc has but factoriosrc does not

- [x] Improve the performance, including using unsafe code where useful.
- [x] Support transformations (rotation and reflection).
- [x] Count the number of living cells.
  - [x] Max population constraint.
  - [x] Dynamically adjust the max population constraint to find the smallest pattern.
- [ ] Support more rules.
  - [x] Parse rule strings.
  - [x] Isotropic non-totalistic rules.
  - [x] Non-isotropic non-totalistic rules.
  - [x] Generations rules.
  - [x] Hexagonal rules.
  - [x] Rules with B0.
  - [x] Check the symmetry of a rule. This determines compatible symmetries and transformations, and whether [the front optimization](docs/dev/front.md) applies.
- [x] Support trying a random state for unknown cells.
- [x] Set some cells to be known in the configuration.
- [ ] Fully custom search order, where the user specifies cell-by-cell traversal (for example, serpentine rows or a spiral from the center).
- [x] Save and load the search state.
- [x] GUI.
  - [x] Save and load the search state in the GUI.
- [ ] Web UI.
  - [x] Port the GUI to the web. The search runs in a WebWorker and the web UI is deployed to GitHub Pages from the `main` branch.
  - [ ] Better support for mobile devices.
- [ ] Better documentation.
  - [x] Keep lib, TUI, and GUI field descriptions and help text aligned.

## Features rlifesrc does not have

- [ ] Improve the search algorithm, or support multiple search algorithms.
  - [x] Taking inspiration from SAT solvers (CDCL) and constraint programming. See [docs/dev/sat-ideas.md](docs/dev/sat-ideas.md). The exploration is closed; the retained mechanisms are opt-in, and the cost guard and pair consistency were removed.
  - [ ] Taking inspiration from row-by-row searchers, such as [qfind](https://github.com/Matthias-Merzenich/qfind).
- [ ] Support searching non-periodic patterns (for example, finding a parent of a given pattern).
- [ ] Support more symmetries and transformations ([rlifesrc#51](https://github.com/AlephAlpha/rlifesrc/issues/51)).
  - [ ] Support hexagonal symmetries and transformations.
  - [ ] Support custom symmetries and transformations.
  - [ ] Design a DSL for defining symmetries and transformations. The same DSL could express known cells.
  - [x] Separate symmetries and transformations into another crate (`ca-symmetry`, shared by `ca-rules2` and `factoriosrc-lib`).
- [x] A seedable RNG ([rlifesrc#183](https://github.com/AlephAlpha/rlifesrc/issues/183)).
  - [x] Use an RNG with `serde` support so its state can be saved and loaded.
- [ ] More user-friendly UI.
  - [x] Add scrollbars in the TUI.
  - [x] Support mouse input in the TUI (for example, selecting fields in the configuration form).
  - [x] Set cells to be known by clicking in both the TUI and GUI.
  - [ ] Automatically save search state in the browser cache ([rlifesrc#366](https://github.com/AlephAlpha/rlifesrc/issues/366)).
- [ ] Set some cells to be known during the search.
- [ ] Extend `increase_world_size`: let the user specify how the world grows, or use a more complex strategy.
- [x] Automatically save results to files using a user-specified naming scheme with search parameters and result index.
- [ ] More; see [rlifesrc issues](https://github.com/AlephAlpha/rlifesrc/issues).
