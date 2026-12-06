# SAT-Inspired Search in factoriosrc

> **Scope.** This note records the SAT-inspired search mechanisms that were
> kept after the consolidation, their correctness boundaries, and one canonical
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
faster. *Measured* refers only to the canonical table below. *Rejected* means a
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
| Activity | Retained, opt-in. | Localized branching change; the fastest measured minimization mode and the best partner for nogoods on `c6`. |
| Nogood learning | Retained, opt-in. | Strongest general learning experiment, especially for enumeration and minimization; the learning modes time out on `c4`. |
| Backjumping | Retained, opt-in with nogoods. | The combination is decisive on the large period-1 case; standalone backjumping is usually poor. |
| Restarts | Retained, opt-in; removal candidate. | `--restart --phase-saving` wins `c5`, but standalone restarts are negligible except on `c2` and far slower on minimization. |
| Cost guard | Removed. | It limited some pathological costs but failed badly on others and added scheduling complexity. |
| Pair consistency | Removed. | It was the most isolated and unsafe-heavy experiment, with overhead on most hard rows. |

The removed mechanisms remain in the `sat-final` tag for reference. The
const-generic plain path and the remaining diagnostics are independent of
those removals. The canonical rerun below supersedes the earlier
pre-consolidation snapshot; restart remains implemented only because the
removal decision is still open.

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
   probe to choose among plain, phase saving, activity, and activity plus
   nogood. The measured wins are complementary; choosing one global flag
   wastes that diversity. Restart plus phase saving adds only the `c5` niche
   while remaining a removal candidate. A portfolio frontend is a simpler
   first step.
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

## Canonical Benchmark

Measured on 2026-12-05 and 2026-12-06 (UTC) with `cargo build --release` at
commit `6fdee2d8e17e0ed2a075c2e058cd15264e908d02`, using
`just bench-canonical --runs 3`. The only difference from that commit was the
documentation-only `AGENTS.md` change; no source, benchmark case, or mode
definition changed. The environment was Linux x86-64, an Intel i9-12900KS
(24 threads), 31 GiB RAM, and rustc 1.100.1. The driver ran three sequential
runs per cell, and the table reports the median internal `elapsed_secs`.

Each cell runs
`target/release/factoriosrc-tui new --no-tui --format json --step 100000 <case> <options>`
and reports the program's `elapsed_secs` at its stopping condition. The 10th
solution and exhaustion rows add `--no-stop`. Per-cell timeouts are 120 s by
default, 30 s for `c2`, 60 s for `c3`, 180 s for `c4`, and 300 s for
minimization; plain minimization has a 60 s cap. `> N s` marks a timeout.
`N/A` is rejected by `Config::check()`. The Generations case is omitted from
the combinations table because `--activity --nogood` and both restart modes
require two-state rules.

All completed repeats produced identical status, step count, and solution
count; only wall time varied. The 10th-solution cells all reported 10
solutions, and every completed exhaustion cell reported 9,537. Completed
minimization modes are checked for the same record-low population rather than
the population in the final backtracked `NoSolution` state. Every completed
minimization mode reached population 3; plain minimization timed out before
finding a comparable solution. Step counts and the remaining compact
statistics are available in the JSON output.

### Core Options

| Case | Stop | Plain | `--phase-saving` | `--lookahead` | `--activity` | `--backjump` | `--nogood` | `--nogood --backjump` |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `B3/S23 26 8 4 -y 1 -n a` | First | 1.127 s | 3.901 s | 6.367 s | 1.527 s | 40.84 s | 1.602 s | 2.825 s |
| `B3/S23 64 64 1 -n a` | First | > 30 s | 1.960 s | 0.056 s | 0.021 s | 0.023 s | 5.949 s | 0.0076 s |
| `3457/357/5 20 16 7 -x 3 -s D2- -n a` | First | 2.036 s | 3.251 s | N/A | 2.500 s | N/A | N/A | N/A |
| `R3,C2,S2,B3,N+ 50 10 4 -x 2 -s D2- -n a` | First | 64.71 s | 14.22 s | 34.71 s | 61.78 s | > 180 s | > 180 s | > 180 s |
| `B2n3/S23-q 30 9 4 -x 1 -n a` | First | 3.911 s | 3.494 s | 4.222 s | 2.605 s | > 120 s | 7.859 s | 15.08 s |
| `B3/S23 20 20 2 -n r --seed 1 --no-stop` | 10th | 5.069 s | 0.909 s | 107.2 s | 2.107 s | > 120 s | 0.263 s | 0.408 s |
| `B3/S23 7 7 2 -n a --no-stop` | Exhaustion | 0.580 s | 0.676 s | 1.082 s | 0.661 s | 2.331 s | 1.863 s | 2.110 s |
| `B3/S23 16 16 2 -n r --seed 1 --reduce-max-population --no-stop` | Minimum | > 60 s | 43.47 s | 48.90 s | 10.26 s | 45.91 s | 15.77 s | 150.1 s |

### Combinations

| Case | Stop | `--activity --nogood` | `--restart` | `--restart --phase-saving` |
| --- | --- | ---: | ---: | ---: |
| `B3/S23 26 8 4 -y 1 -n a` | First | 1.808 s | 1.923 s | 5.661 s |
| `B3/S23 64 64 1 -n a` | First | 0.739 s | 0.0058 s | 0.012 s |
| `R3,C2,S2,B3,N+ 50 10 4 -x 2 -s D2- -n a` | First | > 180 s | > 180 s | 18.41 s |
| `B2n3/S23-q 30 9 4 -x 1 -n a` | First | 4.449 s | 8.187 s | 1.382 s |
| `B3/S23 20 20 2 -n r --seed 1 --no-stop` | 10th | 0.061 s | 0.999 s | 0.680 s |
| `B3/S23 7 7 2 -n a --no-stop` | Exhaustion | 2.015 s | 1.894 s | 1.856 s |
| `B3/S23 16 16 2 -n r --seed 1 --reduce-max-population --no-stop` | Minimum | 12.34 s | 286.6 s | 235.0 s |

### Reading The Results

The best option is workload-dependent: plain wins `c1`, `c3`, and `c7`;
phase saving wins `c4`; activity wins minimization; `--activity --nogood`
wins `c6`; and `--restart --phase-saving` wins `c5`. `c2` is decided in
milliseconds, with `--restart` at 0.0058 s and `--nogood --backjump` at
0.0076 s; that difference should not drive a design decision. This
complementarity is still the reason to keep several small heuristics rather
than promote one universal SAT-inspired mode.

The largest qualitative result is `c4`: every learning and standalone restart
mode timed out at 180 s, while phase saving completed in 14.22 s and restart
plus phase saving in 18.41 s. Lookahead remains exceptionally effective on
shallow `c2` (0.056 s) but costs 107 s on `c6`.

Chronological nogood learning is faster than `--nogood --backjump` on `c1`,
`c5`, `c6`, `c7`, and minimization; `c2` remains the important exception,
where backjumping changes 5.95 s into 0.0076 s. Activity alone is now the
fastest minimization mode at 10.26 s, ahead of activity plus nogood at 12.34 s;
activity plus nogood remains best on `c6` at 0.061 s. Standalone backjumping
times out on `c4`, `c5`, and `c6` and is poor on `c1` and `c7`, so it remains
useful mainly with nogoods.

The restart result is narrow. `--restart --phase-saving` has one clear win
(`c5`, 1.38 s versus 2.61 s for activity), but phase saving alone beats it on
`c4`, and standalone `--restart` is fastest only in the millisecond `c2` race.
On minimization, the restart modes take 287 s and 235 s, roughly 23-28 times
the 10.26 s activity result. Removing `--restart` and `--restart-interval`
would therefore remove one niche `c5` result and otherwise simplify the option
set; they are retained here pending that decision.

## External CNF Reference

[Logic Life Search](https://gitlab.com/OscarCunningham/logic-life-search)
(LLS) is the useful external CNF reference. An older, single-run snapshot with
LLS `ecf6c24` and kissat 4.0.4 found factoriosrc much faster on the measured
first-solution cases, but nominally equal boxes were not always semantically
equal: LLS constructs `p + 1` generations, treats drifting boundaries
differently, and lacks the non-empty-front constraint. Those archived numbers
are deliberately not mixed into the canonical table. A future comparison
should rerun a matched protocol rather than extend the old table.
