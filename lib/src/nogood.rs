//! The nogood database: a persistent memory of forbidden local patterns.
//!
//! Conflict analysis derives nogoods: sets of cell states that cannot all hold
//! in any solution. Keeping them here preserves that knowledge across the
//! backtracking that discards the trail.
//!
//! Nogoods use absolute cell indices and are valid only within the world where
//! they were learned. Their derivation may depend on configuration-specific
//! facts, such as the background outside the search range, so the database is
//! cleared when the world is rebuilt.

use crate::rule::CellState;
use rustc_hash::{FxHashMap, FxHashSet, FxHasher};
use std::hash::Hasher;

/// Maps each literal to the ids of the entries containing it.
type LiteralMap = FxHashMap<u64, Vec<u32>>;

/// The hashes of the stored nogoods, used to reject duplicates.
type LiteralSet = FxHashSet<u64>;

/// Pack a cell index and state into an index key.
#[inline]
fn literal_key(cell: u32, state: CellState) -> u64 {
    debug_assert!(matches!(state, CellState::Dead | CellState::Alive));
    (u64::from(cell) << 1) | u64::from(state.number() & 1)
}

/// Hash a canonical literal list.
///
/// A collision can only reject a distinct entry and lose pruning; it never
/// affects correctness.
fn literals_hash(literals: &[(u32, CellState)]) -> u64 {
    let mut hasher = FxHasher::default();
    for &(cell, state) in literals {
        hasher.write_u32(cell);
        hasher.write_u8(state.number());
    }
    hasher.finish()
}

/// The minimum database capacity.
const DEFAULT_CAPACITY: usize = 1 << 11;

/// The capacity multiplier for large worlds.
const ADAPTIVE_CAPACITY_FACTOR: usize = 4;

/// The maximum number of candidates evaluated by one query.
///
/// Exceeding the bound only loses pruning, never correctness.
const MAX_QUERY_CANDIDATES: usize = 64;

/// The maximum number of index entries visited by one query.
///
/// This larger bound limits scans of pathologically large buckets. The
/// unmatched-literal filter keeps visits cheaper than full evaluations.
const MAX_QUERY_VISITS: usize = 512;

/// The maximum number of literals in a learned nogood.
const MAX_NOGOOD_LITERALS: usize = 96;

/// Statistics and control counters of the nogood database.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct NogoodStats {
    /// The number of nogoods accepted into the database.
    pub learned: u64,

    /// The number of guesses or backtrack flips blocked by a nogood.
    pub hits: u64,

    /// The number of propagation firings reported by the caller.
    pub fired: u64,

    /// The number of database reductions, also used as the eviction epoch.
    pub reductions: u64,

    /// The number of index entries visited while updating counters.
    ///
    /// The search cost guard uses this to measure maintenance work.
    pub bucket_updates: u64,
}

/// A learned nogood, stored as a canonical list of literals.
#[derive(Debug)]
struct Nogood {
    /// Literal pairs sorted by `(cell, state)`.
    literals: Box<[(u32, CellState)]>,
}

/// A database of learned nogoods indexed by their literals.
#[derive(Debug)]
pub struct NogoodDb {
    /// Stored nogoods in insertion order; index ids are positions here.
    entries: Vec<Nogood>,

    /// The number of literals in each entry that do not currently hold.
    ///
    /// Real assignments update these counters through [`on_set`](Self::on_set)
    /// and [`on_unset`](Self::on_unset). One unmatched literal whose cell is
    /// unknown makes the entry eligible to fire; zero is a full match.
    remaining: Vec<u32>,

    /// Use counts parallel to [`entries`](Self::entries).
    ///
    /// Firing, blocking a guess or flip, and a full match count as uses. After
    /// recency, these counts are the next eviction ranking key.
    uses: Vec<u32>,

    /// The reduction epoch of each entry's latest use.
    ///
    /// A new entry starts at its learning epoch. This is the primary eviction
    /// ranking key, so recently used entries are retained preferentially.
    last_used_epoch: Vec<u32>,

    /// For each literal, the ids of the nogoods containing it.
    index: LiteralMap,

    /// Hashes of the stored canonical literal lists.
    hashes: LiteralSet,

    /// The entry count at which half of the database is evicted.
    ///
    /// Zero disables learning and queries.
    capacity: usize,

    /// Whether counter maintenance, learning, and queries are active.
    active: bool,

    /// Database statistics and control counters.
    stats: NogoodStats,
}

impl Default for NogoodDb {
    fn default() -> Self {
        Self::with_default_capacity()
    }
}

impl NogoodDb {
    /// Create an empty database with the given capacity.
    ///
    /// A capacity of zero disables the database.
    pub fn new(capacity: usize) -> Self {
        Self {
            entries: Vec::new(),
            remaining: Vec::new(),
            uses: Vec::new(),
            last_used_epoch: Vec::new(),
            index: LiteralMap::default(),
            hashes: LiteralSet::default(),
            capacity,
            active: true,
            stats: NogoodStats::default(),
        }
    }

    /// Create an empty enabled database with the default capacity.
    pub fn with_default_capacity() -> Self {
        Self::new(DEFAULT_CAPACITY)
    }

    /// Create a database with capacity `max(2048, 4 * world_size)`.
    pub fn with_world_size(world_size: usize) -> Self {
        Self::new(DEFAULT_CAPACITY.max(ADAPTIVE_CAPACITY_FACTOR.saturating_mul(world_size)))
    }

    /// Whether the database has nonzero capacity.
    #[inline]
    pub const fn is_enabled(&self) -> bool {
        self.capacity > 0
    }

    /// Whether the database is currently active.
    #[inline]
    pub const fn is_active(&self) -> bool {
        self.active
    }

    /// Suspend or re-enable the database.
    ///
    /// A suspended database retains its entries but does not learn, maintain
    /// counters, or answer queries. Call [`resync`](Self::resync) before
    /// re-enabling it if any cell assignments changed during suspension.
    #[inline]
    pub(crate) const fn set_active(&mut self, active: bool) {
        self.active = active;
    }

    /// Rebuild unmatched-literal counters from the current world state.
    ///
    /// Entries, usage metadata, and statistics are left unchanged.
    pub(crate) fn resync<F>(&mut self, state_of: &mut F)
    where
        F: FnMut(u32) -> Option<CellState>,
    {
        for (id, entry) in self.entries.iter().enumerate() {
            let matched = entry
                .literals
                .iter()
                .filter(|&&(cell, state)| state_of(cell) == Some(state))
                .count() as u32;
            self.remaining[id] = entry.literals.len() as u32 - matched;
        }
    }

    /// Learn a nogood from `(cell index, state)` pairs.
    ///
    /// Literals are sorted before storage. Empty entries, entries with a
    /// repeated cell, overlong entries, and exact duplicates are rejected.
    /// `state_of` initializes the unmatched-literal counter and resynchronizes
    /// retained entries if this insertion triggers a reduction.
    pub fn learn<F>(&mut self, mut literals: Box<[(u32, CellState)]>, state_of: &mut F)
    where
        F: FnMut(u32) -> Option<CellState>,
    {
        if !self.is_enabled() || !self.active {
            return;
        }
        if literals.is_empty() || literals.len() > MAX_NOGOOD_LITERALS {
            return;
        }

        literals.sort_unstable();
        if literals.windows(2).any(|window| window[0].0 == window[1].0) {
            return;
        }

        let hash = literals_hash(&literals);
        if !self.hashes.insert(hash) {
            return;
        }
        self.stats.learned += 1;

        let id = self.entries.len() as u32;
        for &(cell, state) in literals.iter() {
            self.index
                .entry(literal_key(cell, state))
                .or_default()
                .push(id);
        }

        let matched = literals
            .iter()
            .filter(|&&(cell, state)| state_of(cell) == Some(state))
            .count() as u32;
        debug_assert!(matched <= literals.len() as u32);
        self.remaining.push(literals.len() as u32 - matched);
        self.uses.push(0);
        self.last_used_epoch.push(self.stats.reductions as u32);
        self.entries.push(Nogood { literals });

        if self.entries.len() >= self.capacity {
            self.reduce(state_of);
        }
    }

    /// Evict the worse half of the entries and rebuild the index.
    ///
    /// Entries are ordered by `(last_used_epoch, uses, id)`, and the lowest
    /// `entries.len() / 2` are evicted: least recent first, then fewer uses,
    /// then older id. Kept entries retain their insertion order and metadata.
    /// Their counters are recomputed because compaction changes their ids.
    fn reduce<F>(&mut self, state_of: &mut F)
    where
        F: FnMut(u32) -> Option<CellState>,
    {
        let count = self.entries.len();
        let evict_count = count / 2;
        self.stats.reductions += 1;

        let mut order = (0..count as u32).collect::<Vec<_>>();
        order.select_nth_unstable_by_key(evict_count, |&id| {
            let id = id as usize;
            (self.last_used_epoch[id], self.uses[id], id)
        });
        let mut evict = vec![false; count];
        for &id in &order[..evict_count] {
            evict[id as usize] = true;
        }

        let entries = std::mem::take(&mut self.entries);
        let uses = std::mem::take(&mut self.uses);
        let last_used_epoch = std::mem::take(&mut self.last_used_epoch);
        let keep = count - evict_count;
        let mut new_entries = Vec::with_capacity(keep);
        let mut new_remaining = Vec::with_capacity(keep);
        let mut new_uses = Vec::with_capacity(keep);
        let mut new_last_used_epoch = Vec::with_capacity(keep);
        self.index.clear();
        self.hashes.clear();

        for (id, entry) in entries.into_iter().enumerate() {
            if evict[id] {
                continue;
            }

            let new_id = new_entries.len() as u32;
            self.hashes.insert(literals_hash(&entry.literals));
            let matched = entry
                .literals
                .iter()
                .filter(|&&(cell, state)| state_of(cell) == Some(state))
                .count() as u32;
            new_remaining.push(entry.literals.len() as u32 - matched);
            new_uses.push(uses[id]);
            new_last_used_epoch.push(last_used_epoch[id]);
            for &(cell, state) in entry.literals.iter() {
                self.index
                    .entry(literal_key(cell, state))
                    .or_default()
                    .push(new_id);
            }
            new_entries.push(entry);
        }

        self.entries = new_entries;
        self.remaining = new_remaining;
        self.uses = new_uses;
        self.last_used_epoch = new_last_used_epoch;
    }

    /// Update counters after setting a cell.
    ///
    /// Entries that become one literal short are appended to `out`. If an
    /// entry becomes fully matched, its id is returned as a conflict. Re-setting
    /// a cell can skip the one-short state, so the full-match check is required.
    pub fn on_set(&mut self, cell: u32, state: CellState, out: &mut Vec<u32>) -> Option<u32> {
        if !self.active {
            return None;
        }

        let mut full_match = None;
        if let Some(ids) = self.index.get(&literal_key(cell, state)) {
            self.stats.bucket_updates += ids.len() as u64;
            for &id in ids.iter() {
                let remaining = &mut self.remaining[id as usize];
                debug_assert!(*remaining > 0);
                *remaining -= 1;
                match *remaining {
                    0 => full_match = Some(id),
                    1 => out.push(id),
                    _ => {}
                }
            }
        }

        if let Some(id) = full_match {
            self.note_entry_used(id);
        }
        full_match
    }

    /// Update counters after unsetting a cell.
    pub fn on_unset(&mut self, cell: u32, state: CellState) {
        if !self.active {
            return;
        }

        if let Some(ids) = self.index.get(&literal_key(cell, state)) {
            self.stats.bucket_updates += ids.len() as u64;
            for &id in ids.iter() {
                let remaining = &mut self.remaining[id as usize];
                debug_assert!(*remaining < self.entries[id as usize].literals.len() as u32);
                *remaining += 1;
            }
        }
    }

    /// Return the unknown cell forced by an entry and its forbidden state.
    ///
    /// Candidates are re-evaluated because queued ids can be stale. An entry
    /// fires only when exactly one literal is unmatched and its cell is unknown.
    pub fn fire_candidate<F>(&mut self, id: u32, state_of: &mut F) -> Option<(u32, CellState)>
    where
        F: FnMut(u32) -> Option<CellState>,
    {
        if !self.active || *self.remaining.get(id as usize)? != 1 {
            return None;
        }

        let entry = self.entries.get(id as usize)?;
        let mut target = None;
        for &(cell, state) in entry.literals.iter() {
            match state_of(cell) {
                Some(current) if current == state => {}
                None if target.is_none() => target = Some((cell, state)),
                _ => return None,
            }
        }
        target
    }

    /// Return an entry's literals for conflict analysis.
    #[inline]
    pub(crate) fn entry_literals(&self, id: u32) -> &[(u32, CellState)] {
        &self.entries[id as usize].literals
    }

    /// Whether an entry is still fully matched by the current assignment.
    pub(crate) fn is_full_match<F>(&self, id: u32, state_of: &mut F) -> bool
    where
        F: FnMut(u32) -> Option<CellState>,
    {
        self.active
            && self.entries.get(id as usize).is_some_and(|entry| {
                entry
                    .literals
                    .iter()
                    .all(|&(cell, state)| state_of(cell) == Some(state))
            })
    }

    /// Whether assigning `state` to `cell` would complete a nogood.
    ///
    /// Counters must be synchronized with `state_of` through
    /// [`on_set`](Self::on_set) and [`on_unset`](Self::on_unset). Query bounds
    /// can miss a completion, but cannot invent one.
    pub fn blocks<F>(&mut self, cell: u32, state: CellState, mut state_of: F) -> bool
    where
        F: FnMut(u32) -> Option<CellState>,
    {
        if !self.is_enabled() {
            return false;
        }

        let hit = self.completed(cell, state, &mut state_of).is_some();
        if hit {
            self.stats.hits += 1;
        }
        hit
    }

    /// Find a nogood completed by the hypothetical assignment.
    ///
    /// Return all literals except the queried one. The unmatched-literal
    /// counter filters the bucket before full evaluation; at most
    /// [`MAX_QUERY_VISITS`] entries are visited and at most
    /// [`MAX_QUERY_CANDIDATES`] entries are evaluated.
    pub(crate) fn completed<F>(
        &mut self,
        cell: u32,
        state: CellState,
        state_of: &mut F,
    ) -> Option<Box<[(u32, CellState)]>>
    where
        F: FnMut(u32) -> Option<CellState>,
    {
        if !self.active {
            return None;
        }

        let ids = self.index.get(&literal_key(cell, state))?;
        let mut found = None;
        let mut evaluated = 0usize;
        for (visited, &id) in ids.iter().enumerate() {
            if visited >= MAX_QUERY_VISITS {
                break;
            }
            if self.remaining[id as usize] > 1 {
                continue;
            }
            if evaluated >= MAX_QUERY_CANDIDATES {
                break;
            }
            evaluated += 1;

            let entry = &self.entries[id as usize];
            let complete = entry.literals.iter().all(|&(c, s)| {
                (c == cell && s == state) || state_of(c).is_some_and(|current| current == s)
            });
            if complete {
                let literals = entry
                    .literals
                    .iter()
                    .copied()
                    .filter(|&(c, s)| c != cell || s != state)
                    .collect();
                found = Some((id, literals));
                break;
            }
        }

        let (id, literals) = found?;
        self.note_entry_used(id);
        Some(literals)
    }

    /// Record that a guess was blocked by a nogood.
    pub(crate) const fn note_hit(&mut self) {
        self.stats.hits += 1;
    }

    /// Record that an entry fired during propagation.
    pub(crate) fn note_fired(&mut self, id: u32) {
        self.stats.fired += 1;
        self.note_entry_used(id);
    }

    /// Update the usage metadata used by eviction ranking.
    fn note_entry_used(&mut self, id: u32) {
        let id = id as usize;
        debug_assert!(id < self.entries.len());
        self.uses[id] = self.uses[id].saturating_add(1);
        self.last_used_epoch[id] = self.stats.reductions as u32;
    }

    /// Clear the database while retaining statistics.
    ///
    /// Learned nogoods do not transfer to a rebuilt world.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.remaining.clear();
        self.uses.clear();
        self.last_used_epoch.clear();
        self.index.clear();
        self.hashes.clear();
        self.active = true;
    }

    /// The number of stored nogoods.
    #[inline]
    pub const fn len(&self) -> usize {
        self.entries.len()
    }

    /// The entry count that triggers reduction.
    #[inline]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Whether the database stores no nogoods.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The database statistics and control counters.
    #[inline]
    pub const fn stats(&self) -> &NogoodStats {
        &self.stats
    }
}

#[cfg(test)]
mod test {
    use super::*;

    const D: CellState = CellState::Dead;
    const A: CellState = CellState::Alive;

    fn learn(db: &mut NogoodDb, literals: &[(u32, CellState)]) {
        let mut none = |_| None;
        db.learn(literals.to_vec().into_boxed_slice(), &mut none);
    }

    fn db_with_entries(entries: &[&[(u32, CellState)]]) -> NogoodDb {
        let mut db = NogoodDb::with_default_capacity();
        for entry in entries {
            learn(&mut db, entry);
        }
        db
    }

    /// Assigned cells; every other cell is unknown.
    type State = Vec<(u32, CellState)>;

    fn state_of_assignments(
        assignments: &[(u32, CellState)],
    ) -> impl FnMut(u32) -> Option<CellState> + '_ {
        move |cell| {
            assignments
                .iter()
                .find(|&&(assigned, _)| assigned == cell)
                .map(|&(_, state)| state)
        }
    }

    fn unset(db: &mut NogoodDb, state: &mut State, cell: u32) {
        if let Some(position) = state.iter().position(|(assigned, _)| *assigned == cell) {
            let (_, old_state) = state.remove(position);
            db.on_unset(cell, old_state);
        }
    }

    /// Set a cell while keeping the database counters synchronized.
    fn set(db: &mut NogoodDb, state: &mut State, cell: u32, new_state: CellState) {
        unset(db, state, cell);
        state.push((cell, new_state));
        let mut candidates = Vec::new();
        db.on_set(cell, new_state, &mut candidates);
    }

    #[test]
    fn learn_canonicalizes_and_deduplicates() {
        let mut db = NogoodDb::with_default_capacity();
        learn(&mut db, &[(9, A), (1, D), (5, A)]);
        learn(&mut db, &[(5, A), (9, A), (1, D)]);

        assert_eq!(db.entry_literals(0), &[(1, D), (5, A), (9, A)]);
        assert_eq!(db.len(), 1);
        assert_eq!(db.stats().learned, 1);
    }

    #[test]
    fn learn_rejects_empty_entries_and_repeated_cells() {
        let mut db = NogoodDb::with_default_capacity();
        learn(&mut db, &[]);
        learn(&mut db, &[(1, D), (1, D)]);
        learn(&mut db, &[(1, A), (1, D)]);

        assert!(db.is_empty());
        assert_eq!(db.stats().learned, 0);
    }

    #[test]
    fn learn_enforces_the_literal_limit() {
        let mut db = NogoodDb::with_default_capacity();
        let accepted = (0..MAX_NOGOOD_LITERALS as u32)
            .map(|cell| (cell, D))
            .collect::<Vec<_>>();
        let rejected = (1000..1000 + MAX_NOGOOD_LITERALS as u32 + 1)
            .map(|cell| (cell, A))
            .collect::<Vec<_>>();
        learn(&mut db, &accepted);
        learn(&mut db, &rejected);

        assert_eq!(db.len(), 1);
        assert_eq!(db.entry_literals(0).len(), MAX_NOGOOD_LITERALS);
        assert_eq!(db.stats().learned, 1);
    }

    #[test]
    fn learn_initializes_remaining_from_world_state() {
        let mut db = NogoodDb::with_default_capacity();
        let mut state_of = |cell| Some(if cell == 1 { D } else { A });
        db.learn(vec![(1, D), (2, A)].into_boxed_slice(), &mut state_of);

        assert_eq!(db.remaining[0], 0);
        assert!(db.is_full_match(0, &mut state_of));
    }

    #[test]
    fn blocks_requires_every_literal_and_the_exact_state() {
        let mut db = db_with_entries(&[&[(10, D), (11, A), (12, D)]]);
        let mut state = State::new();
        set(&mut db, &mut state, 10, D);
        set(&mut db, &mut state, 11, A);

        assert!(db.blocks(12, D, state_of_assignments(&state)));
        assert!(!db.blocks(12, A, state_of_assignments(&state)));
        set(&mut db, &mut state, 11, D);
        assert!(!db.blocks(12, D, state_of_assignments(&state)));
        assert_eq!(db.stats().hits, 1);
    }

    #[test]
    fn completion_filter_checks_beyond_the_candidate_cap() {
        let mut db = NogoodDb::with_default_capacity();
        for i in 0..100u32 {
            learn(&mut db, &[(0, D), (100 + i, A)]);
        }
        learn(&mut db, &[(0, D), (1000, A)]);
        let mut state = State::new();
        set(&mut db, &mut state, 1000, A);

        // The fillers are two literals short and are skipped without spending
        // any of the 64 full evaluations.
        assert!(db.blocks(0, D, state_of_assignments(&state)));
    }

    #[test]
    fn completed_candidate_cap_bounds_full_evaluations() {
        let mut db = NogoodDb::with_default_capacity();
        for i in 0..MAX_QUERY_CANDIDATES as u32 {
            learn(&mut db, &[(0, D), (1000 + i, A)]);
        }
        learn(&mut db, &[(0, D), (2000, A)]);

        // Isolate the evaluation cap by making every entry pass the counter
        // filter. Only the entry beyond the cap actually matches.
        db.remaining.fill(1);
        assert!(!db.blocks(0, D, |cell| (cell == 2000).then_some(A)));
    }

    #[test]
    fn completed_visit_cap_bounds_the_bucket_scan() {
        let mut db = NogoodDb::with_default_capacity();
        for i in 0..(MAX_QUERY_VISITS + 1) as u32 {
            learn(&mut db, &[(0, D), (1000 + i, A)]);
        }
        learn(&mut db, &[(0, D), (2000, A)]);
        let mut candidates = Vec::new();
        db.on_set(2000, A, &mut candidates);

        // The sole matching entry lies beyond the visit cap.
        assert!(!db.blocks(0, D, |cell| (cell == 2000).then_some(A)));
    }

    #[test]
    fn on_set_queues_candidates_and_reports_full_matches() {
        let mut db = db_with_entries(&[&[(0, D), (1, A), (2, D)]]);
        let mut candidates = Vec::new();

        assert_eq!(db.on_set(0, D, &mut candidates), None);
        assert!(candidates.is_empty());
        assert_eq!(db.on_set(2, D, &mut candidates), None);
        assert_eq!(candidates, [0]);
        assert_eq!(db.on_set(1, A, &mut candidates), Some(0));
        assert_eq!(db.uses.as_slice(), &[1]);
        assert_eq!(db.stats().bucket_updates, 3);
    }

    #[test]
    fn fire_candidate_forces_the_unknown_cell() {
        let mut db = db_with_entries(&[&[(0, D), (1, A), (3, A)]]);
        let mut candidates = Vec::new();
        db.on_set(0, D, &mut candidates);
        assert!(candidates.is_empty());

        let mut one_known = |cell| match cell {
            0 => Some(D),
            _ => None,
        };
        assert_eq!(db.fire_candidate(0, &mut one_known), None);

        db.on_set(1, A, &mut candidates);
        assert_eq!(candidates, [0]);
        let mut two_known = |cell| match cell {
            0 => Some(D),
            1 => Some(A),
            _ => None,
        };
        assert_eq!(
            db.fire_candidate(candidates[0], &mut two_known),
            Some((3, A))
        );
        db.note_fired(candidates[0]);
        assert_eq!(db.stats().fired, 1);
        assert_eq!(db.uses.as_slice(), &[1]);
    }

    #[test]
    fn fire_candidate_rejects_wrong_states_and_stale_candidates() {
        let mut db = db_with_entries(&[&[(0, D), (1, A), (2, D)]]);
        let mut candidates = Vec::new();
        db.on_set(0, D, &mut candidates);
        db.on_set(1, A, &mut candidates);
        assert_eq!(candidates, [0]);

        let mut wrong_state = |cell| match cell {
            0 => Some(D),
            1 | 2 => Some(A),
            _ => None,
        };
        assert_eq!(db.fire_candidate(0, &mut wrong_state), None);

        db.on_unset(1, A);
        let mut stale = |cell| (cell == 0).then_some(D);
        assert_eq!(db.fire_candidate(candidates[0], &mut stale), None);
        assert_eq!(db.fire_candidate(9999, &mut stale), None);
    }

    #[test]
    fn suspension_disables_work_and_resync_restores_counters() {
        let mut db = db_with_entries(&[&[(0, D), (1, A)]]);
        db.set_active(false);
        learn(&mut db, &[(2, D)]);
        assert_eq!(db.len(), 1);

        let mut state = State::new();
        set(&mut db, &mut state, 0, D);
        let mut candidates = Vec::new();
        assert_eq!(db.on_set(1, A, &mut candidates), None);
        assert!(candidates.is_empty());
        assert_eq!(db.stats().bucket_updates, 0);
        assert!(!db.blocks(1, A, state_of_assignments(&state)));
        assert_eq!(
            db.fire_candidate(0, &mut state_of_assignments(&state)),
            None
        );

        let mut state_of = state_of_assignments(&state);
        db.resync(&mut state_of);
        assert_eq!(db.remaining[0], 1);
        db.set_active(true);
        assert!(db.blocks(1, A, state_of_assignments(&state)));
    }

    #[test]
    fn reduce_evicts_oldest_ties_and_rebuilds_the_index() {
        let mut db = NogoodDb::new(4);
        for cell in 0..6u32 {
            learn(&mut db, &[(cell, D), (cell + 100, A)]);
        }

        assert_eq!(db.len(), 2);
        assert_eq!(db.stats().reductions, 2);
        assert_eq!(db.entry_literals(0), &[(4, D), (104, A)]);
        assert_eq!(db.entry_literals(1), &[(5, D), (105, A)]);

        let mut state = State::new();
        set(&mut db, &mut state, 104, A);
        set(&mut db, &mut state, 105, A);
        assert!(db.blocks(4, D, state_of_assignments(&state)));
        assert!(db.blocks(5, D, state_of_assignments(&state)));
    }

    #[test]
    fn reduce_breaks_recency_ties_by_uses() {
        let mut db = NogoodDb::new(8);
        for cell in 0..4u32 {
            learn(&mut db, &[(cell, D), (cell + 100, A)]);
        }
        for id in 0..4u32 {
            for _ in 0..=id {
                db.note_entry_used(id);
            }
        }
        assert_eq!(db.stats().reductions, 0);

        let mut none = |_| None;
        db.reduce(&mut none);

        assert_eq!(db.entry_literals(0), &[(2, D), (102, A)]);
        assert_eq!(db.entry_literals(1), &[(3, D), (103, A)]);
        assert_eq!(db.uses.as_slice(), &[3, 4]);
        assert_eq!(db.stats().reductions, 1);
    }

    #[test]
    fn reduce_evicts_a_stale_used_entry_before_fresh_entries() {
        let mut db = NogoodDb::new(4);
        learn(&mut db, &[(0, D), (100, A)]);
        let mut state = State::new();
        set(&mut db, &mut state, 0, D);
        assert!(db.blocks(100, A, state_of_assignments(&state)));

        for cell in 1..4u32 {
            learn(&mut db, &[(cell, D), (cell + 100, A)]);
        }
        assert_eq!(db.uses.iter().filter(|&&uses| uses > 0).count(), 1);

        for cell in 4..6u32 {
            learn(&mut db, &[(cell, D), (cell + 100, A)]);
        }
        assert_eq!(db.stats().reductions, 2);

        // If the old entry survived, this synchronized state would make it
        // block the query. Its absence is therefore tested behavior, not just
        // an empty bucket or an unrelated counter mismatch.
        let mut state = State::new();
        set(&mut db, &mut state, 0, D);
        assert!(!db.blocks(100, A, state_of_assignments(&state)));
        set(&mut db, &mut state, 4, D);
        assert!(db.blocks(104, A, state_of_assignments(&state)));
    }

    #[test]
    fn disabled_db_never_learns_or_blocks() {
        let mut db = NogoodDb::new(0);
        assert!(!db.is_enabled());
        learn(&mut db, &[(1, D)]);
        assert!(db.is_empty());
        assert!(!db.blocks(1, D, |_| None));
    }

    #[test]
    fn clear_empties_the_database_but_keeps_stats() {
        let mut db = db_with_entries(&[&[(1, D), (2, A)]]);
        db.clear();
        assert!(db.is_empty());
        assert!(db.is_active());
        assert_eq!(db.stats().learned, 1);
    }

    #[test]
    fn world_size_scales_the_capacity() {
        assert_eq!(NogoodDb::with_world_size(0).capacity(), DEFAULT_CAPACITY);
        assert_eq!(NogoodDb::with_world_size(512).capacity(), DEFAULT_CAPACITY);
        assert_eq!(
            NogoodDb::with_world_size(1000).capacity(),
            ADAPTIVE_CAPACITY_FACTOR * 1000
        );
    }
}
