# SAT-Inspired Search in factoriosrc

> **Scope.** This note records the SAT-inspired search mechanisms that were
> kept after the consolidation, their correctness boundaries, and one archived
> benchmark snapshot. The SAT exploration is closed: the cost guard and pair
> consistency were removed. It is not a SAT-solver survey. `Config::check()`
> and the implementation are the source of truth.

`factoriosrc` searches finite cellular-automaton worlds with incremental
transition descriptors, symmetry deductions, and chronological backtracking.
Some experiments borrow ideas from SAT solving, but a descriptor is an n-ary
constraint, not a CNF clause, and enumeration matters as much as finding one
solution.

## Current Options

All experimental options are disabled by default. None is recommended as a
universal replacement for the plain search.

| Option | Mechanism | Important limit |
| --- | --- | --- |
| `--phase-saving` | Try a cell's last real assignment before `new_state`. | Changes polarity only. |
| `--lookahead` | Probe both polarities with bounded propagation, then choose one. | Two-state rules; does not choose a different cell. |
| `--activity` | Choose the most conflict-active cell in a window of eight chain cells. | Changes local branching order only. |
| `--backjump` | Resolve selected local conflicts to a 1-UIP and resume non-chronologically. | Two-state rules; without persistent nogoods it often revisits work. |
| `--nogood` | Learn absolute-position forbidden assignments and propagate them; resume chronologically. | Two-state rules; valid only in the current `World`. |
| `--nogood --backjump` | Combine persistent learning with non-chronological resumption. | Same restrictions; helps some regimes and hurts others. |
| `--restart` | Perform Luby-scheduled restarts while retaining nogoods, phases, and activity. | Implies `--nogood`; restricted during enumeration. |
| `--nogood-capacity`, `--restart-interval` | Tune the database and restart schedule. | Do not enable a method by themselves. |

`restart` implies `nogood`; `backjump` remains independent. Lookahead, conflict
analysis, nogoods, and restarts reject rules with more than two states. Phase
saving and activity also work for Generations rules.

The former `--nogood-guard` and `--pair-consistency` options were removed in
the consolidation. Their implementation and measurements remain available at
the `sat-final` tag, but they are not part of the current configuration.

**Status terms.** *Implemented* means a code path exists, not that it is
faster. *Measured* refers only to the archived table below. *Rejected* means a
prototype was measured and removed. Older capacity measurements and the LLS
comparison are historical material, not current benchmark results.

## Search Model

`World` owns a finite `(x, y, t)` cell graph, including padding and cells fixed
by the background, symmetry, or known-cell constraints. Coordinates outside
`0..period` are canonicalized through the configured transformation and
translation. `RuleTable::implies()` checks a cell, its successor, and its
neighborhood through a precomputed descriptor table.

A search step performs the following work:

1. `set_cell()` updates descriptors, the trail, front and population counters,
   and any enabled heuristic state.
2. `check_stack()` propagates from the unchecked trail suffix. `check_affected()`
   checks global constraints, symmetry, pending nogoods, and affected
   descriptors.
3. At a fixed point, `guess()` chooses the next branch. Activity can alter the
   cell; lookahead and phase saving can alter its polarity.
4. A conflict either enters 1-UIP analysis or uses chronological backtracking.
   With `--nogood` alone, analysis learns a nogood but still resumes
   chronologically.
5. Restarts may unwind to the known cells while retaining learned and heuristic
   state.
6. A complete assignment must pass `check_period()`. A later `search()` call
   resumes enumeration, optionally with a tighter population bound.

The closest SAT analogies are useful but limited: descriptor checks resemble
unit propagation, the search chain resembles DPLL branching, `TrailMeta` and
`Antecedent` form an implication graph, and `NogoodDb` is a world-local learned
clause database. None of these turns the search into CDCL over Boolean CNF.

### Plain Hot Path

`Config::is_plain()` is true only when every experimental search option is off.
The search then uses `step_impl::<true>()`, with const-generic propagation,
assignment, guessing, and backtracking paths that remove experimental hooks at
compile time. Experimental and plain searches share the same source rather
than maintaining two algorithms.

Detailed profiling counters were removed from inner loops. The remaining
`SearchStats` and `NogoodStats` fields are lightweight diagnostics; `conflicts`
also drives restarts. This restored the plain search to the performance level
of `main` in the deterministic comparisons recorded below; no experiment had
to be deleted for that reason.

## Correctness Boundaries

### N-ary and global constraints

A learned nogood is sound only for the assignments and assumptions from which
it was derived. `front_count` and `below_max` are global constraints and
produce `Confl::Global`; they do not enter conflict analysis. The period check
likewise remains a complete assignment check. The front invariant is
documented in [`docs/front.md`](front.md).

### Background, padding, and B0

Without `B0`, the background is dead. A `B0` rule without maximum survival has
a periodic background; with both `B0` and maximum survival it is permanently
alive. The searched period must be compatible with the background period. For
`B0`, “empty” means equal to the background, and with a permanently alive
background the population counts dead cells.

Padding, diagonal boundaries, known cells, and background phases can all affect
a deduction. Consequently nogoods use absolute cell indices and are discarded
on save/load reconstruction and world growth. They are not normalized by
translation, symmetry, generation rotation, rule, or world size.

### Generations rules

Dying states advance deterministically and count as dead only in the underlying
two-state neighborhood relation. A binary deduction is therefore not
automatically valid for every dying state. Lookahead, conflict analysis,
nogoods, and restarts are rejected instead of approximated.

### Enumeration and persistence

The search normally enumerates solutions, not just one satisfying assignment.
A chronological flip carrier marks an exhausted first branch. Backjumping must
not pop such a carrier or restore its exhausted value, or it can report old
solutions again. Analysis therefore clamps its target and falls back to
chronological backtracking when necessary. This is a correctness requirement,
not a heuristic.

Serialization preserves the ordinary configuration, visible trail, RNG, and
reported-solution count. It does not preserve antecedents, nogoods, activity,
restart schedules, or phases of already unset cells. Loading can change the
heuristic path but must not change the intended solution set. Old saves that
still contain the removed `pair_consistency` or `nogood_guard` fields load
normally because unknown configuration fields are ignored.

## Mechanisms

### Branching heuristics

- **Phase saving** remembers the last non-probe state of each cell. Unsetting
  does not clear it; lookahead probes run before it is consulted.
- **Lookahead** tries `Dead` and `Alive`, propagating at most 256 newly set
  cells per probe. A conflicting polarity is rejected; otherwise the polarity
  with more deductions wins, with ties choosing `Dead`.
- **Activity** bumps cells participating in conflicts and decays over time.
  Only the first eight unknown chain cells are considered, and ties preserve
  chain order. The cursor remains at the earliest unknown cell.

### Conflict analysis and backjumping

Analysis is enabled by `backjump` or `nogood`. `Reason` stays small; parallel
`TrailMeta` entries store levels, decision and flip markers, and optional
antecedents. Descriptor antecedents are reconstructed from the source and
include only cells earlier on the trail. Clause antecedents live in a compacted
world-local arena and become stale when their recorded trail positions change.

For rule, symmetry, and nogood conflicts, `World::analyze()` resolves
current-level literals to a 1-UIP when possible. With `--backjump`, it pops to
the highest remaining clause level, subject to the flip-carrier guard, and
assigns the opposite 1-UIP state with a clause reason. With `--nogood` alone,
it learns the nogood and calls ordinary `backtrack()`. Global conflicts,
failed lookahead, failed period checks, stale reasons, and unusable analyses
also fall back chronologically.

### Exact-position nogoods

A nogood is a sorted list of `(absolute cell index, state)` literals that must
not all hold simultaneously. The literal index supports incremental unmatched
literal counters:

- one unmatched literal whose cell is unknown forces the opposite state with a
  clause antecedent;
- a full match is revalidated and reported as `Confl::Nogood`;
- a completion query can skip a blocked chronological flip.

Lookahead probes do not update these counters.

The automatic capacity is `max(2048, 4 * world_size)`, including padding.
Learned entries are limited to 96 literals. Completion queries visit at most
512 index entries and evaluate at most 64 candidates. At capacity, the worse
half is evicted by `(last-used reduction epoch, use count, id)`. These bounds
can lose pruning but cannot change the solution set.

### Restarts

Restarts use the Luby sequence with a default base interval of 16 conflicts.
They unwind search assignments to the known cells but retain nogoods, phases,
activity, and the RNG. At most 512 restarts occur per population-bound phase;
the final non-restarting segment preserves completeness.

Before the first reported solution, revisiting exhausted branches is safe but
may repeat work. After a solution, restarts stop unless
`reduce_max_population` is active. In that mode every old solution exceeds the
new bound, so revisiting cannot duplicate it. Tightening the bound starts a new
restart schedule.

## Consolidation Status

The SAT exploration is closed. The retained mechanisms stay opt-in; none is a
universal replacement for the plain search.

| Mechanism | Status | Reason |
| --- | --- | --- |
| Phase saving | Retained, opt-in. | Small implementation, useful on several first-solution and enumeration workloads. |
| Lookahead | Retained, opt-in. | Expensive in some searches, but exceptionally effective on shallow large worlds. |
| Activity | Retained, opt-in. | Localized branching change; activity plus nogood is the fastest measured minimization mode. |
| Nogood learning | Retained, opt-in. | Strongest general learning experiment, especially for enumeration and minimization. |
| Backjumping | Retained, opt-in with nogoods. | The combination is decisive on the large period-1 case; standalone backjumping is usually poor. |
| Restarts | Retained, opt-in pending a new benchmark. | `--restart --phase-saving` wins on `c5`, but other restart combinations are unstable. |
| Cost guard | Removed. | It limited some pathological costs but failed badly on others and added scheduling complexity. |
| Pair consistency | Removed. | It was the most isolated and unsafe-heavy experiment, with overhead on most hard rows. |

The removed mechanisms remain in the `sat-final` tag for reference. The
const-generic plain path and the remaining diagnostics are independent of
those removals. A unified canonical rerun on the benchmark machine is still
pending; do not treat the archived snapshot below as a current comparison.

## Rejected Prototypes

These results are retained only to avoid repeating work; none is current code.

- **Two-watched-literal nogoods:** reduced maintenance but lost re-propagation
  after backtracking, increased steps and wall time on `c1`, `c5`, and `c7`.
- **Recursive clause minimization:** shortened clauses by about 6% while
  increasing analysis cost roughly fivefold and wall time by 15–21%.
- **LBD-aware eviction:** consistently slower despite slightly fewer steps on
  some cases. Current production code no longer computes or stores LBD.
- **Translation-relative and cross-world nogoods:** watch-based placement
  creation was orders of magnitude slower than exact-position entries. A new
  attempt would need a fundamentally cheaper representation, not just tuning.
- **Cost guard:** suspended analysis and database maintenance when a
  deterministic operation budget was exceeded. It failed badly on some
  regimes, added scheduling complexity, and was removed in the consolidation.
- **Bounded descriptor-pair consistency:** exactly joined a small set of
  overlapping descriptor pairs at propagation fixed points. It was local,
  non-persistent, unsafe-heavy, and added overhead on most hard rows; it was
  removed in the consolidation. The code remains at `sat-final`.

Detailed historical capacity sweeps are archived in
[`docs/capacity-study.md`](capacity-study.md); their diagnostic fields are not
part of the current JSON interface.

## Future Ideas

These are proposals, not commitments. The SAT-specific follow-up is closed:
items 1, 4, 5, and 8 are engineering directions, while items 2, 6, and 7 would
reopen search-theory work and are not planned now. Start with a differential
correctness test and a small benchmark before adding a permanent option.

1. **Automatic per-workload strategy selection.** Use a short deterministic
   probe to choose among plain, phase saving, activity plus nogood, and restart
   plus phase saving. The measured wins are complementary; choosing one global
   flag wastes that diversity. A portfolio frontend is a simpler first step.
2. **Population-bound-aware learning.** Current nogoods explain rule conflicts,
   not `Confl::Global`. Derive valid lower bounds or bound-sensitive reasons
   from population conflicts, with explicit handling of the changing bound in
   minimization. This targets the case where learning already helps most.
3. **Component decomposition and caching.** Detect independent spatial or
   temporal components and cache a component by its boundary signature. This is
   likely more promising than translated clauses because it avoids placing the
   same learned pattern everywhere.
4. **Less redundant descriptor work.** Profile descriptor revisions, then try
   dirty stamps, better queue ordering, or more compact hot-cell storage. This
   optimizes the existing engine without changing its search tree and should
   benefit every option, including plain.
5. **Parallel root decomposition.** Split enumeration at a shallow set of root
   assignments and run independent workers. This preserves determinism within
   each partition and avoids the rejected cross-world nogood representation.
   A first-solution portfolio is an even simpler variant.
6. **Multi-valued domains for Generations.** A small state bitset per cell could
   support multi-valued lookahead and conflict reasons without pretending dying
   states are binary. This is a substantial redesign and should follow, not
   precede, simpler propagation work.
7. **Earlier period and symmetry deductions.** Investigate whether partially
   assigned generations can safely reject smaller-period divisors or complete a
   symmetry orbit earlier. Any such rule must preserve generation rotations and
   enumeration multiplicities.
8. **Build-level optimization.** Representative PGO, followed by careful BOLT
   evaluation, may improve all search modes without new semantics. Use separate
   training workloads so the result is not fitted to one benchmark case.

A direct CNF backend remains an external comparison rather than a drop-in
replacement. Boundary, front, B0, symmetry, and enumeration semantics would
need to be specified before its results could be compared fairly.

## Verification and Source Map

| Concern | Source of truth |
| --- | --- |
| Rule support, option implications, automatic order | `lib/src/config.rs` |
| Cell graph, counters, persistence, public diagnostics | `lib/src/world.rs` |
| Propagation, branching, backtracking, analysis, restarts | `lib/src/search.rs` |
| States, descriptors, rule-table implications | `lib/src/rule.rs` |
| Reasons and antecedents | `lib/src/cell.rs` |
| Nogood storage, propagation, and eviction | `lib/src/nogood.rs` |
| Front invariant | [`docs/front.md`](front.md) |

For search changes:

- Compare solution **multisets**, not only sets or counts, against plain search.
- Cover B0, symmetry and transformation, known cells, population bounds,
  minimization, save/load, world growth, and forced nogood eviction as relevant.
- Run `just test`, the wasm check, and the Miri tests required by
  [`AGENTS.md`](../AGENTS.md) for unsafe internals.
- Record performance only with a command, commit, build profile, environment,
  stopping condition, and result. The driver is `scripts/bench.py`; update the
  single canonical table in place after a unified rerun, and do not append
  date-specific benchmark logs.

## Benchmark Protocol

The current driver is `scripts/bench.py`, with the matrix in
`scripts/bench_cases.json`. It repeats each case, stops a 10th-solution run
after the 10th solution instead of enumerating further, enforces per-cell
timeouts, and records commit, toolchain, CPU, memory, binary hash, wall time,
and the program's internal `elapsed_secs`. Run it on the benchmark machine
with a release build:

```sh
just bench-canonical --runs 3
```

Local relative measurements are valid on other machines when the same binary,
profile, and protocol are used, but they must not replace the canonical table.
To measure the removed mechanisms, build the `sat-final` tag in a separate
worktree and point the driver at its binary and repository:

```sh
git worktree add ../factoriosrc-sat-final sat-final
cargo build --release --manifest-path ../factoriosrc-sat-final/Cargo.toml
python3 scripts/bench.py \
  --binary ../factoriosrc-sat-final/target/release/factoriosrc-tui \
  --repo ../factoriosrc-sat-final \
  --include-legacy --label before-sat-final --runs 3
```

## Archived Pre-Consolidation Benchmark

This snapshot predates the removal of `--nogood-guard` and
`--pair-consistency`. It is kept only as historical evidence for the
consolidation decisions; it is not a current comparison. A unified rerun with
`scripts/bench.py` on the benchmark machine is pending.

Measured on 2026-11-27 and 2026-11-28 with `cargo build --release` at commit
`805a973f867d57395a27999e87de6493cc0b08a5`. The three `main` cells use
`656859df6de927d844c9f3f5b19dd0f4caf4910c` as a pre-experiment baseline.
The environment was Linux x86-64, an Intel i9-12900KS (24 threads), and 31 GiB
RAM. These are single runs with up to six concurrent single-threaded
processes, not repeated or isolated timing medians.

Each cell runs
`target/release/factoriosrc-tui new --no-tui --format json --step 100000 <case> <options>`
and reports the program's `elapsed_secs` at its stopping condition. The 10th
solution and exhaustion rows add `--no-stop`. Per-cell timeouts are 120 s by
default, 30 s for `c2`, 60 s for `c3`, 180 s for `c4`, and 300 s for
minimization; plain minimization has a 60 s cap, and guarded `c6` has a 30 s
cap. `> N s` marks a timeout. `N/A` is rejected by `Config::check()`; `—` was
not selected for this sparse recurring matrix. Omissions avoid repeatedly
measuring combinations already known to be dominated or very expensive; they
are not claims about unmeasured cells.

The 10th-solution cells all reported 10 solutions, and every completed
exhaustion cell reported 9,537. Completed minimization modes are checked for
the same record-low population rather than the population in the final
backtracked `NoSolution` state. Step counts and the remaining compact
statistics are available in the JSON output.

### Core Options

| Case | Stop | `main` plain | Plain | `--phase-saving` | `--lookahead` | `--activity` | `--backjump` | `--nogood` | `--nogood-guard` | `--pair-consistency` |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `B3/S23 26 8 4 -y 1 -n a` | First | 1.16 s | 1.12 s | 3.95 s | 6.40 s | 1.58 s | 38.6 s | 1.61 s | 1.42 s | 1.70 s |
| `B3/S23 64 64 1 -n a` | First | — | > 30 s | 2.06 s | 0.049 s | 0.020 s | 0.015 s | 5.97 s | 5.94 s | — |
| `3457/357/5 20 16 7 -x 3 -s D2- -n a` | First | 2.05 s | 2.07 s | 3.33 s | N/A | 2.58 s | N/A | N/A | N/A | N/A |
| `R3,C2,S2,B3,N+ 50 10 4 -x 2 -s D2- -n a` | First | — | 65.9 s | 14.4 s | 35.4 s | 65.3 s | — | > 180 s | 79.6 s | — |
| `B2n3/S23-q 30 9 4 -x 1 -n a` | First | 3.96 s | 3.83 s | 3.55 s | 4.17 s | 2.70 s | — | 8.02 s | 4.55 s | 5.04 s |
| `B3/S23 20 20 2 -n r --seed 1 --no-stop` | 10th | — | 5.11 s | 0.96 s | — | 2.16 s | — | 0.28 s | > 30 s | 11.9 s |
| `B3/S23 7 7 2 -n a --no-stop` | Exhaustion | — | 0.60 s | 0.70 s | 1.11 s | 0.69 s | 2.32 s | 1.91 s | 0.76 s | 0.93 s |

### Combinations

| Case | Stop | `--nogood --backjump` | `--activity --nogood` | `--restart` | `--restart --phase-saving` | `--pair-consistency --nogood` | `--pair-consistency --nogood --backjump` |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `B3/S23 26 8 4 -y 1 -n a` | First | 2.77 s | — | — | 5.83 s | 1.72 s | — |
| `B3/S23 64 64 1 -n a` | First | 0.0036 s | — | — | 0.0060 s | — | — |
| `R3,C2,S2,B3,N+ 50 10 4 -x 2 -s D2- -n a` | First | — | — | > 180 s | 20.3 s | — | — |
| `B2n3/S23-q 30 9 4 -x 1 -n a` | First | 15.1 s | 4.55 s | 8.26 s | 1.42 s | 8.28 s | — |
| `B3/S23 20 20 2 -n r --seed 1 --no-stop` | 10th | 0.41 s | 0.067 s | 1.02 s | 0.68 s | 0.15 s | 0.21 s |
| `B3/S23 7 7 2 -n a --no-stop` | Exhaustion | 2.15 s | 2.09 s | 1.92 s | 1.91 s | 1.99 s | 2.15 s |

### Minimization

| Case | Stop | Plain | `--phase-saving` | `--nogood` | `--nogood --backjump` | `--activity --nogood` | `--restart --phase-saving` | `--pair-consistency --nogood` |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `B3/S23 16 16 2 -n r --seed 1 --reduce-max-population --no-stop` | Minimum | > 60 s | 45.6 s | 16.1 s | 152.7 s | 12.7 s | 238.4 s | 42.3 s |

Every completed minimization mode reached population 3. Plain did not find a
solution within its 60-second cap, so it has no comparable record-low value.

### Reading The Results

The plain path no longer shows a systematic regression against `main`: it is
about 3% faster on `c1` and `c5`, and about 1% slower on `c3`. These are
single concurrent runs, so small differences should not be overinterpreted.

The best option is workload-dependent: plain wins `c1` and `c7`;
`--nogood --backjump` wins `c2`; phase saving wins `c4`;
`--restart --phase-saving` wins `c5`; and `--activity --nogood` wins both `c6`
and minimization. This complementarity is the main reason to keep several
small heuristics rather than promote one universal SAT-inspired mode.

Chronological nogood learning is faster than `--nogood --backjump` on `c1`,
`c5`, `c6`, `c7`, and minimization. The large period-1 case is the important
exception, where backjumping changes 5.97 s into 0.0036 s. In this snapshot the
guard remains unreliable: on `c6` it exceeds 30 s while unguarded nogood
learning takes 0.28 s. Pair consistency improves the `c6` learning
combinations but adds overhead as a standalone mode and on the other measured
hard rows. Those two mechanisms were removed after this snapshot.

## External CNF Reference

[Logic Life Search](https://gitlab.com/OscarCunningham/logic-life-search)
(LLS) is the useful external CNF reference. An older, single-run snapshot with
LLS `ecf6c24` and kissat 4.0.4 found factoriosrc much faster on the measured
first-solution cases, but nominally equal boxes were not always semantically
equal: LLS constructs `p + 1` generations, treats drifting boundaries
differently, and lacks the non-empty-front constraint. Those archived numbers
are deliberately not mixed into the canonical table. A future comparison
should rerun a matched protocol rather than extend the old table.
