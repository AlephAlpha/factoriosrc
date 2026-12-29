# Roadmap

Long-term direction: after the search core and interfaces mature, factoriosrc may be renamed to `rlifesrc2` and switch its default rule from Factorio to the Life-like rule `B3/S23`. The original [rlifesrc](https://github.com/AlephAlpha/rlifesrc) repository remains available as legacy.

## Features rlifesrc has but factoriosrc does not

- [x] Improve performance, including using unsafe code where useful.
- [x] Support transformations (rotation and reflection).
- [x] Count the number of living cells.
  - [x] Max population constraint.
  - [x] Dynamically adjust the max population constraint to find the smallest pattern.
- [x] Support more rules.
  - [x] Parse rule strings.
  - [x] Isotropic non-totalistic rules.
  - [x] Non-isotropic non-totalistic rules.
  - [x] Generations rules.
  - [x] Hexagonal rules.
  - [x] Rules with B0.
  - [x] Check the symmetry of a rule, which determines whether [the front optimization](docs/dev/front.md) applies.
- [x] Support trying a random state for unknown cells.
  - [x] Guess background states for B0 rules.
- [x] Set some cells to be known in the configuration.
  - [x] Import known cells from RLE strings (`?` leaves a cell unknown and `!` separates generations).
- [ ] Custom cell-by-cell search order (for example, serpentine rows or a spiral).
- [x] Skip subperiods and subsymmetries (`skip_subperiod` default on, `skip_subsymmetry` default off).
- [x] Save and load the search state.
- [x] Web UI.
  - [x] Run search in a WebWorker; deploy to GitHub Pages from `main`.

## Features rlifesrc does not have

- [ ] Improve the search algorithm, or support multiple search algorithms.
  - [x] SAT/CDCL and constraint-programming ideas ([docs/dev/sat-ideas.md](docs/dev/sat-ideas.md)); exploration closed, retained options opt-in.
  - [ ] Ideas from row-by-row searchers such as [qfind](https://github.com/Matthias-Merzenich/qfind).
  - [ ] Automatic per-workload strategy selection or portfolio.
  - [ ] Parallel root decomposition and parallel search.
  - [ ] Component decomposition and caching by boundary signature.
  - [ ] Less redundant descriptor work in the plain hot path.
  - [ ] Build-level optimization (PGO, BOLT).
- [ ] Support searching non-periodic patterns (for example, finding a parent).
- [ ] Support more symmetries and transformations ([rlifesrc#51](https://github.com/AlephAlpha/rlifesrc/issues/51)).
  - [ ] Support hexagonal symmetries and transformations.
  - [ ] Support custom symmetries and transformations (including skew-gutter-like symmetries).
  - [ ] Design a DSL for symmetries, transformations, and known cells.
  - [x] Separate symmetries and transformations into another crate (`ca-symmetry`, shared by `ca-rules2` and `factoriosrc-lib`).
- [ ] Support extra rule families beyond rlifesrc.
  - [x] Higher-range outer-totalistic rules.
  - [ ] Larger non-totalistic and weighted/custom neighborhoods.
- [x] Validate that the configured symmetry and transformation are compatible with the rule.
- [ ] More search and output options.
  - [ ] Minimum population constraint ([rlifesrc#177](https://github.com/AlephAlpha/rlifesrc/issues/177)); deferred.
  - [x] Configurable probability for random guessing ([rlifesrc#180](https://github.com/AlephAlpha/rlifesrc/issues/180)).
  - [x] Output results as apgcode alongside RLE (two-state rules).
  - [x] Option to disable non-empty front pruning (`disable_front`, default off).
  - [x] Reverse spatial search order (`--reverse-search-order`).
- [x] A seedable RNG ([rlifesrc#183](https://github.com/AlephAlpha/rlifesrc/issues/183)).
  - [x] Use an RNG with `serde` support so its state can be saved and loaded.
- [x] Desktop GUI.
  - [x] Save and load the search state in the GUI.
- [ ] More user-friendly UI.
  - [x] Add scrollbars in the TUI.
  - [x] Support mouse input in the TUI.
  - [x] Set cells to be known by clicking in the TUI and GUI.
  - [ ] Show results as a cell grid with zoom/fit controls.
  - [ ] Make help touch-accessible instead of hover-only.
  - [ ] Automatically save search state in the browser cache ([rlifesrc#366](https://github.com/AlephAlpha/rlifesrc/issues/366)).
  - [ ] Make the UI responsive on narrow screens.
- [ ] Better documentation.
  - [x] Keep lib, TUI, and GUI field descriptions and help text aligned.
- [ ] Testing and verification.
  - [x] Brute-force completeness oracle for small worlds ([`lib/tests/completeness.rs`](lib/tests/completeness.rs)).
  - [ ] Differential comparison against an external solver (for example, LLS).
  - [ ] Automated tests for the WebWorker protocol and the web UI.
- [ ] Set some cells to be known during the search.
- [ ] Extend `increase_world_size` to let the user choose how the world grows.
- [x] Automatically save results to files using a user-specified naming scheme.
- [ ] More; see [rlifesrc issues](https://github.com/AlephAlpha/rlifesrc/issues).
