# Search Order Notes

This note documents the non-custom search-order options and the checks that
keep them correct. `Config::check()` and `lib/src/world.rs` remain the source
of truth.

## Chain construction

`World::init_next()` builds the search chain by pushing unknown cells to the
front of a singly linked list. The chain excludes cells fixed by `init_known()`
(background padding, diagonal width, and known cells) and applies the symmetry
halving of the automatic orders:

- row-first: rows ascending, then columns ascending (with the left half
  skipped when the symmetry contains horizontal reflection `S2`);
- column-first: columns ascending, then rows ascending (with the upper half
  skipped when the symmetry contains vertical reflection `S0`);
- diagonal: anti-diagonals ascending, then columns ascending.

The front definition in `init_front()` depends only on the search-order
category and geometry, not on the traversal direction (`disable_front`
disables front pruning entirely). See [`front.md`](front.md) for the front
proof.

## Reverse search order

`Config::reverse_search_order` (CLI `--reverse-search-order`) starts the
spatial traversal from the far side:

- row-first: rows descending, columns descending;
- column-first: columns descending, rows descending;
- diagonal: anti-diagonals descending, columns descending.

Within each cell, the generations remain in ascending order. This differs from
reversing the whole linked list, which would also reverse the generation order
inside each cell. The two semantics were compared locally on a non-canonical
machine (Intel i5-1245U, release build, `scripts/bench.py` protocol) on the
canonical cases that finish with reverse enabled: both produced the same
solution set, the spatial reversal was faster on the period-4 spaceship case
(`c1`, about 321M versus 362M steps), and the already-completed `c6`/`c7` cases
were essentially tied. Both variants were much slower than plain search on
`c1`/`c3`/`c5`, so the option stays opt-in; measurements on the canonical
benchmark machine have not been recorded.

`reverse_search_order` is independent of `search_order`, symmetry,
transformation, diagonal width, and the experimental heuristics. `Config`
serialization keeps old saves valid with the default `false`, and the chain is
rebuilt from the configuration on load, so the saved cursor index stays
meaningful.

## Skip options

- `skip_subperiod` (default `true`) keeps the historical behavior: after a
  complete assignment passes the rule checks, `check_period()` rejects it if
  its fundamental period (including the configured translation) divides the
  requested period.
- `skip_subsymmetry` (default `false`) rejects a complete assignment if it is
  invariant under a rotation or reflection that is not an element of the
  configured symmetry. Transformations that require a square world are ignored
  for non-square worlds.

Both checks run only on complete assignments, so they never affect propagation
or the front optimization. The brute-force oracle in `lib/tests/completeness.rs`
checks both enabled and disabled settings against the solution sets to catch
regressions in either filter.

## Verification

`lib/tests/completeness.rs` verifies soundness (every engine solution is valid
and no duplicates) and completeness (every equivalence class under spatial
translation without clipping, box symmetries, and generation rotation contains
an engine solution; the all-background pattern is excluded because the
non-empty-front optimization always rejects it). New search-order options must
be added to its curated matrix and random generator, and the front geometry
must remain identical when only the traversal direction changes.
