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
  - [ ] Larger non-totalistic neighborhoods and weighted/custom neighborhoods (the parser already accepts them; the app currently limits non-totalistic neighborhoods to size 8 and rejects custom neighborhoods because of descriptor bit width and the fixed 24-neighbor cell array).
- [x] Support trying a random state for unknown cells.
  - [x] Guess the background state (and its opposite) for B0 rules instead of always guessing literal dead/alive.
- [x] Set some cells to be known in the configuration.
- [ ] Fully custom search order, where the user specifies cell-by-cell traversal (for example, serpentine rows or a spiral from the center).
  - [x] Reverse the spatial search order (`--reverse-search-order`): traverse rows, columns, or diagonals from the far side while keeping ascending generations within each cell.
  - [ ] Fully custom cell-by-cell search order.
- [x] Skip patterns with a smaller fundamental period (`skip_subperiod`, default on) or a larger symmetry group (`skip_subsymmetry`, default off).
- [x] Save and load the search state.
- [x] GUI.
  - [x] Save and load the search state in the GUI.
- [ ] Web UI.
  - [x] Port the GUI to the web. The search runs in a WebWorker and the web UI is deployed to GitHub Pages from the `main` branch.
  - [ ] Better support for mobile devices.
- [ ] Better documentation.
  - [x] Keep lib, TUI, and GUI field descriptions and help text aligned.
- [ ] Testing and verification.
  - [x] Independent brute-force completeness oracle for small worlds ([`lib/tests/completeness.rs`](lib/tests/completeness.rs)), covering rule transitions, boundary conditions, symmetries, transformations, B0 rules, Generations, known cells, diagonal width, population bounds, skip options, experimental modes, and randomized configurations.
  - [ ] Differential comparison against an external solver (for example LLS) with a matched protocol.
  - [ ] Automated tests for the WebWorker protocol and the web UI.

## Features rlifesrc does not have

- [ ] Improve the search algorithm, or support multiple search algorithms.
  - [x] Taking inspiration from SAT solvers (CDCL) and constraint programming. See [docs/dev/sat-ideas.md](docs/dev/sat-ideas.md). The exploration is closed; the retained mechanisms are opt-in, and the cost guard and pair consistency were removed.
  - [ ] Taking inspiration from row-by-row searchers, such as [qfind](https://github.com/Matthias-Merzenich/qfind). A first step would be a design note on row-wise frontier state and soundness of duplicate-row pruning; rotor hashing would need a careful soundness argument.
  - [ ] Automatic per-workload strategy selection or a portfolio of plain, phase saving, activity, and activity plus nogood, since the measured wins are complementary (see [docs/dev/sat-ideas.md](docs/dev/sat-ideas.md)).
  - [ ] Parallel root decomposition and parallel first-solution search: split at shallow root assignments and run independent worlds, preserving deterministic partitions without requiring `World: Send`.
  - [ ] Component decomposition and caching by boundary signature.
  - [ ] Less redundant descriptor work in the plain hot path (dirty stamps, better queue ordering, or more compact hot-cell storage).
  - [ ] Build-level optimization (representative PGO, then careful BOLT evaluation).
- [ ] Support searching non-periodic patterns (for example, finding a parent of a given pattern). A design note should cover the open time axis, boundary conditions, disabling the front and period checks, and how known cells at the final generation express the target pattern.
- [ ] Support more symmetries and transformations ([rlifesrc#51](https://github.com/AlephAlpha/rlifesrc/issues/51)).
  - [ ] Support hexagonal symmetries and transformations (the current hexagonal rules are emulated on the square grid and only accept the square symmetries that preserve that emulation).
  - [ ] Support custom symmetries and transformations (including skew-gutter-like symmetries), which require an affine automorphism of the search box compatible with periodicity.
  - [ ] Design a DSL for defining symmetries and transformations. The same DSL could express known cells.
  - [x] Separate symmetries and transformations into another crate (`ca-symmetry`, shared by `ca-rules2` and `factoriosrc-lib`).
- [ ] More search and output options.
  - [ ] Minimum population constraint ([rlifesrc#177](https://github.com/AlephAlpha/rlifesrc/issues/177)); deferred (upstream semantics unclear).
  - [x] Configurable probability for random guessing ([rlifesrc#180](https://github.com/AlephAlpha/rlifesrc/issues/180)).
  - [x] Output results as apgcode alongside RLE (two-state rules).
  - [x] Import known cells from RLE strings (`?` leaves a cell unknown and `!` separates generations).
  - [x] Option to disable non-empty front pruning (`disable_front`, default off).
- [x] A seedable RNG ([rlifesrc#183](https://github.com/AlephAlpha/rlifesrc/issues/183)).
  - [x] Use an RNG with `serde` support so its state can be saved and loaded.
- [ ] More user-friendly UI.
  - [x] Add scrollbars in the TUI.
  - [x] Support mouse input in the TUI (for example, selecting fields in the configuration form).
  - [x] Set cells to be known by clicking in both the TUI and GUI.
  - [ ] Show results as a cell grid with zoom/fit controls, and make help touch-accessible instead of hover-only (needed for mobile support).
  - [ ] Automatically save search state in the browser cache ([rlifesrc#366](https://github.com/AlephAlpha/rlifesrc/issues/366)); save is currently a manual download and is only available while paused.
  - [ ] Make the UI responsive on narrow screens (collapsible sidebars, wrapping status bar, touch-friendly known-cells editor), for better mobile support.
- [ ] Set some cells to be known during the search (requires a pinned-cell reason, reasserting pins across backtracking, and relaxing the save invariant that known cells precede all other trail entries).
- [ ] Extend `increase_world_size`: let the user specify how the world grows, or use a more complex strategy. Growth now propagates configuration errors instead of panicking and the frontends stop growing and display the reason.
- [x] Automatically save results to files using a user-specified naming scheme with search parameters and result index.
- [ ] More; see [rlifesrc issues](https://github.com/AlephAlpha/rlifesrc/issues).
- [ ] Long-term: switch the default rule from Factorio to `B3/S23` and consider renaming the project to `rlifesrc2`.
