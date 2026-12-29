# Flexible Search Notes

This note sketches long-term search features beyond the current periodic-box model. Nothing
here is implemented unless stated otherwise; `Config::check()` and the search internals remain
the source of truth. See [`front.md`](front.md) and [`search-order.md`](search-order.md) for
the invariants that any extension must preserve or explicitly disable.

## Current model

The current world is a finite spatial box with a fixed exterior background and a periodic time
axis:

- every cell has states for generations `0..period-1`;
- generation `period` wraps to generation `0` with the configured translation and
  transformation;
- the border ring around the box is fixed to the rule background;
- symmetries identify cells within the box;
- known cells pin individual spacetime coordinates.

Temporal periodicity and spatial boundary conditions are both identifications or constraints on
a finite spacetime graph. Relaxing or generalizing either one affects propagation, search order,
save reconstruction, and the assumptions behind the front optimization.

## Spacetime domains and boundary conditions

### Non-periodic time

Searching non-periodic patterns, such as finding a parent of a given pattern, means opening the
time axis. A practical first form is a finite time horizon: fix the target at the final
generation and search backwards for a bounded number of generations. An unbounded horizon or
parent search is a later extension.

Opening the time axis disables the temporal wrap, period checks, and the generation-rotation
arguments used by the front optimization. Known cells at the final generation are the natural
way to express the target pattern.

### Partial temporal periodicity and ignored cells

There are two related but distinct ideas:

- **Partial periodicity:** cells still obey the local evolution rule, but some cells or regions
  do not have to return to their initial state across the temporal wrap. This includes cells
  with a shorter period than the global period, or completely static regions in an oscillator.
  rlifesrc issue [#278](https://github.com/AlephAlpha/rlifesrc/issues/278) describes the
  extreme case of "ignored" cells that affect other cells but are not checked for returning to
  their initial state.
- **External environment / open boundary:** cells outside the searched region act as free
  inputs rather than fixed background cells. For a finite time horizon, a padding buffer wider
  than the causal cone is enough to isolate the interior; for unbounded time this is not a
  finite approximation without extra assumptions.

Relaxing only the tail periodicity of a spaceship can produce puffer-like candidates, but a
bounded box with an unrestricted tail does not prove that a candidate is an infinite puffer.
Verification or additional constraints on the tail are still needed.

Different periods for different regions can be expressed as equality constraints between a
region and its translated or transformed image at a later generation. The global search period
must then be compatible with all regional periods.

### Spatial periodicity and boundaries

A torus or cylinder in space would allow searching for agars and wicks. This is more than
routing border neighbors to the opposite side:

- small periods can make neighbor offsets overlap or point to the same cell;
- hexagonal and non-isotropic neighborhoods must wrap consistently;
- symmetries and transformations must be automorphisms of the periodic box;
- the automatic search order and front proof must be rechecked because the translation
  argument changes on a closed domain;
- a wick may need periodicity in one direction and a finite or open transverse boundary.

A general boundary setting should distinguish at least fixed background, spatial periodicity,
and open/don't-care boundaries.

## Flexible constraint DSL

The long-term goal is a declarative constraint layer that covers known cells, symmetries,
partial periodicity, ignored regions, and LifeFind-style searches. A textual DSL is useful, but
the core should first be a serializable internal constraint model; RLE input, coordinate lists,
click editing, and a future text syntax are all frontends to that model.

### Candidate primitives

- **Cell or region predicates:** boxes, lines, coordinate formulas, RLE masks, disks, or other
  masks relative to the search box or torus.
- **Affine transformations with translation:** enough to express centered symmetries, glide
  reflections, offsets, gutter-like axes, and mappings between subregions. This is broader than
  the current centered box transformations.
- **Unary constraints:** set a cell/region to a state, or require a region to be in a state.
- **Equality and inequality constraints:** relate two cells across generations or two regions
  under a transformation. Equality can potentially share equivalence-class machinery with
  symmetries; general disequality is natural for two-state rules but weak for Generations rules.
- **Periodicity/recurrence constraints:** require a region to match itself after a time shift,
  or explicitly exempt a region from the temporal wrap.
- **Logical expressions:** arbitrary Boolean conditions over cells, such as the example in
  rlifesrc issue [#365](https://github.com/AlephAlpha/rlifesrc/issues/365). These are a stretch
  goal because the current engine is not a general clause solver.

### Engine integration requirements

- A transformed-region constraint must define what happens when the image leaves the box or
  crosses a periodic boundary, and when regions partially overlap.
- Equality constraints can reduce variables, but the existing symmetry path remains specialized:
  symmetry also drives search-order halving and the front certificate.
- Arbitrary constraints can break translation/reflection invariance. The front optimization must
  fall back or be disabled unless the constraints themselves preserve the relevant invariance,
  as known cells already force a conservative fallback.
- The search chain must skip cells fixed or implied by constraints and keep save/load
  reconstruction deterministic.
- `skip_subperiod`, `skip_subsymmetry`, population bounds, and experimental search modes need
  defined interactions with new constraints.
- The brute-force completeness oracle in `lib/tests/completeness.rs` should gain small-world
  cases for each new constraint shape, and the save format needs explicit defaults/versioning.

### Suggested staging

1. Introduce a serializable constraint model and migrate known cells onto it without changing
   search behavior.
2. Add unary and simple equality/disequality constraints, including region transforms, with
   conservative front/search-order handling.
3. Add partial periodicity, ignored cells/regions, and open time horizons.
4. Add spatial boundary modes and periodic spatial domains.
5. Add a text DSL syntax and UI editing over the same model.
6. Evaluate general Boolean expressions and a separate constraint/SAT backend only if the
   structured constraints are not enough.

Support for gutter and other minor static symmetries can use the generalized affine transform
support earlier, without waiting for the full DSL.

## Unknown rule search

Searching for an unknown rule, as LLS and LifeFind can do, is a different problem from fixing a
rule and adding constraints. The current engine precomputes rule implication tables and relies
on them throughout propagation; an unknown rule makes the transition table itself part of the
solution and couples rule variables to neighborhood configurations.

Enumerating very small rule spaces may be practical, but general isotropic non-totalistic or
Generations rule searches likely need a separate SAT/CP formulation. A first design should state
the supported rule family, how trivial rules and B0 backgrounds are excluded, how patterns are
verified, how multiple rules for one pattern are handled, and how the rule and pattern are
returned. LifeFind's `KnownRules` style constraints (require a known pattern to remain valid in
the searched rule) are part of the same design space.

## LifeFind use cases

The LifeFind examples at <https://alephalpha.github.io/posts/18a3d91c/> are a useful coverage
catalogue because they push beyond plain fixed-rule pattern search:

- known cells as masks/predicates, such as cells inside a disk;
- arbitrary per-cell conditions, such as no cell alive in two consecutive generations
  (phoenix);
- cross-generation/cross-coordinate equalities, such as glide symmetry that is not a built-in
  transformation;
- "changing" constraints requiring some generation to differ, or specific generations to
  differ, to exclude still lifes or smaller periods;
- non-periodic searches (`Periodic -> False`), including glider-eater and parent searches;
- spatial periodicity (`Agar -> True`);
- unknown-rule searches (`Rule -> ""`) and rule constraints such as requiring a glider to work
  in the found rule;
- custom symmetry specifications and known-cell masks.

Not every example is feasible in the current engine, and LifeFind itself is slow, but the set
clarifies which primitives are genuinely useful versus merely convenient Mathematica syntax.

## Open questions

- Should ignored cells break only the temporal wrap, or also allow free external states?
- How should puffer candidates be verified beyond a finite relaxed box?
- What is the minimum transform algebra needed for regions, torus boundaries, and minor
  symmetries?
- Can structured constraints and search-order/front reductions stay fast enough in the plain
  hot path?
- Is a separate constraint or SAT/CP backend needed for general Boolean expressions and unknown
  rules, or can a bounded subset live in `World`?
