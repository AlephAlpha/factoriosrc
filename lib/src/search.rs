use rand::RngExt;

use crate::{
    cell::{Antecedent, LifeCell, Reason},
    config::NewState,
    consistency::{self, PairCheck},
    rule::{CellState, CheckResult, Implication, MAX_NEIGHBORHOOD_SIZE},
    world::{ACTIVITY_WINDOW, Confl, RESTART_INTERVAL, RESTART_LIMIT, Status, World},
};

/// The maximum number of cells that a lookahead probe may set before it stops.
const MAX_PROBE_DEDUCTIONS: usize = 256;

/// The maximum number of same-generation neighbor descriptors considered at
/// one fixed point of ordinary propagation.
const MAX_PAIR_CANDIDATES: usize = 4;

/// The maximum number of complete joint enumerations at one fixed point.
///
/// Pairs skipped by the size or sharing checks do not count: their screening
/// is cheap compared with a joint enumeration.
const MAX_PAIR_JOINS: usize = 1;

/// The result of the bounded pair consistency check in a search step.
enum PairStep {
    /// No pair produced a conclusion, so the ordinary guess continues.
    None,
    /// A pair forced one cell, which has been assigned.
    Deduced,
    /// A pair found that the current partial assignment is contradictory.
    Conflict(Confl),
}

/// Add a candidate peer descriptor to the bounded pair list.
fn push_pair_candidate(
    candidates: &mut [usize; MAX_PAIR_CANDIDATES],
    len: &mut usize,
    source_index: usize,
    candidate_index: usize,
) {
    if candidate_index == source_index
        || candidates[..*len].contains(&candidate_index)
        || *len == MAX_PAIR_CANDIDATES
    {
        return;
    }
    candidates[*len] = candidate_index;
    *len += 1;
}

/// Count the shared and private unknown cells of two descriptor scopes.
///
/// `unknown` is the de-duplicated unknown-cell list of the source scope. The
/// returned pair is the number of those cells that also occur in `second` and
/// the total unknown-cell union size. This is a cheap screening step before
/// the full role table and joint enumeration are built.
unsafe fn pair_overlap(second: &LifeCell, unknown: &[*const LifeCell]) -> (usize, usize) {
    let mut seen = [std::ptr::null(); MAX_NEIGHBORHOOD_SIZE + 2];
    let mut seen_len = 0;
    let mut shared = 0;
    let mut extra = 0;

    macro_rules! visit {
        ($cell:expr) => {{
            let cell = $cell;
            unsafe {
                if (*cell).state().is_none() && !seen[..seen_len].contains(&cell) {
                    seen[seen_len] = cell;
                    seen_len += 1;
                    if unknown.contains(&cell) {
                        shared += 1;
                    } else {
                        extra += 1;
                    }
                }
            }
        }};
    }

    visit!(second as *const LifeCell);
    if let Some(successor) = unsafe { second.successor.as_ref() } {
        visit!(successor as *const LifeCell);
    }
    for neighbor in &second.neighborhood[..second.neighborhood_len] {
        if let Some(neighbor) = unsafe { neighbor.as_ref() } {
            visit!(neighbor as *const LifeCell);
        }
    }

    (shared, unknown.len() + extra)
}

/// The result of a guess.
enum GuessResult {
    /// A guess was made, and the search continues.
    Guessed,
    /// All cells are known, so a solution was found.
    Solved,
    /// Lookahead found that no state of the next unknown cell is possible,
    /// so the search should backtrack.
    Conflict,
}

impl World {
    /// Check the neighborhood descriptor for a cell to see what it implies.
    ///
    /// It may deduce the state of some related cells, or find a conflict.
    ///
    /// If a conflict is found, return [`None`].
    ///
    /// # Safety
    ///
    /// The cell must be in the same world as `self`.
    /// Otherwise the behavior is undefined.
    #[inline(always)]
    unsafe fn check_descriptor<const PLAIN: bool>(&mut self, cell: &LifeCell) -> Option<()> {
        unsafe {
            // For a Generations rule, the exact states of the cell and its
            // successor matter, so a different check is needed.
            if self.rule.is_generations() {
                return self.check_generations::<PLAIN>(cell);
            }

            let result = self.rule.implies(cell.descriptor());

            // The descriptor does not imply anything.
            //
            // For a non-totalistic rule, the flags are empty when the states of
            // the individual unknown neighbors are not deduced, but some of them
            // may still be forced to be dead or alive.
            if result.is_empty() {
                return Some(());
            }

            // A conflict was found.
            if result.flags().contains(Implication::Conflict) {
                return None;
            }

            self.check_descriptor_implied::<PLAIN>(cell, result)
        }
    }

    /// Check the implication of a neighborhood descriptor that is not empty.
    ///
    /// This is the slow path of [`check_descriptor`](World::check_descriptor),
    /// handling the implications that require setting the states of some cells.
    ///
    /// # Safety
    ///
    /// The cell must be in the same world as `self`.
    /// Otherwise the behavior is undefined.
    #[inline(never)]
    unsafe fn check_descriptor_implied<const PLAIN: bool>(
        &mut self,
        cell: &LifeCell,
        result: CheckResult,
    ) -> Option<()> {
        unsafe {
            // The descriptor implies that the successor is dead or alive.
            //
            // In this case, the successor was unknown, so there is no implication about the cell
            // itself or its neighbors. So we can return early.
            if result
                .flags()
                .intersects(Implication::SuccessorDead | Implication::SuccessorAlive)
                && let Some(successor) = cell.successor.as_ref()
            {
                let state = if result.flags().contains(Implication::SuccessorAlive) {
                    CellState::Alive
                } else {
                    CellState::Dead
                };

                self.set_cell::<PLAIN>(
                    successor,
                    state,
                    Reason::Deduced,
                    Some(Antecedent::Descriptor(cell)),
                    false,
                );

                return Some(());
            }

            // The descriptor implies that the current cell is dead or alive.
            if result
                .flags()
                .intersects(Implication::CurrentDead | Implication::CurrentAlive)
            {
                let state = if result.flags().contains(Implication::CurrentAlive) {
                    CellState::Alive
                } else {
                    CellState::Dead
                };

                self.set_cell::<PLAIN>(
                    cell,
                    state,
                    Reason::Deduced,
                    Some(Antecedent::Descriptor(cell)),
                    false,
                );
            }

            // The descriptor implies that all unknown neighbors are dead or alive.
            if result
                .flags()
                .intersects(Implication::NeighborhoodDead | Implication::NeighborhoodAlive)
            {
                let state = if result.flags().contains(Implication::NeighborhoodAlive) {
                    CellState::Alive
                } else {
                    CellState::Dead
                };

                for i in 0..cell.neighborhood_len {
                    // Safety: the neighbors are in the same world as the cell.
                    if let Some(neighbor) = cell.neighborhood[i].as_ref()
                        && neighbor.state().is_none()
                    {
                        self.set_cell::<PLAIN>(
                            neighbor,
                            state,
                            Reason::Deduced,
                            Some(Antecedent::Descriptor(cell)),
                            false,
                        );
                    }
                }
            }

            // For a non-totalistic rule, set the individual unknown neighbors
            // that are forced to be dead or alive.
            //
            // The "all unknown neighbors are dead or alive" implication above is too strong
            // for a non-totalistic rule, where the arrangement of the neighbors matters.
            if result.forced() != 0 {
                self.set_forced_neighbors::<PLAIN>(cell, result);
            }

            Some(())
        }
    }

    /// Check the neighborhood descriptor of a cell for a Generations rule.
    ///
    /// In a Generations rule, a cell in a dying state transitions to the next
    /// state in each generation, regardless of the rule. Only a dead cell and
    /// an alive cell follow the underlying 2-state rule, which is what the
    /// lookup table describes. This check handles the exact states of the cell
    /// and its successor, and applies the lookup table only when it is sound to
    /// do so.
    ///
    /// In particular, the deductions of the lookup table assume that the cell
    /// and its neighbors are dead or alive, not dying, so:
    ///
    /// - the successor of a cell can only be deduced when the cell itself is
    ///   known to be dead or alive;
    /// - the state of the cell can only be deduced from the successor, or
    ///   deduced to be dead or alive when the successor is known to be alive;
    /// - a neighbor can only be deduced to be alive, because a neighbor in a
    ///   dying state would also behave as dead;
    /// - a conflict can only be trusted when the successor is known to be
    ///   alive, because a cell in the last dying state would otherwise be a
    ///   valid candidate.
    ///
    /// If a conflict is found, return [`None`].
    ///
    /// # Safety
    ///
    /// The cell must be in the same world as `self`.
    /// Otherwise the behavior is undefined.
    #[inline(always)]
    unsafe fn check_generations<const PLAIN: bool>(&mut self, cell: &LifeCell) -> Option<()> {
        unsafe {
            let num_states = self.rule.num_states();
            let state = cell.state();
            let successor_state = cell.successor_state.get();

            match state {
                // A dying cell always transitions to the next state.
                Some(CellState::Dying(i)) => {
                    let expected =
                        CellState::from_number(((i as u16 + 1) % num_states as u16) as u8);
                    match successor_state {
                        Some(successor) if successor == expected => Some(()),
                        Some(_) => None,
                        None => {
                            if let Some(successor) = cell.successor.as_ref() {
                                self.set_cell::<PLAIN>(
                                    successor,
                                    expected,
                                    Reason::Deduced,
                                    None,
                                    false,
                                );
                            }
                            Some(())
                        }
                    }
                }

                // A dead cell can never have a dying successor.
                Some(CellState::Dead) if matches!(successor_state, Some(CellState::Dying(_))) => {
                    None
                }

                // An alive cell can only have an alive successor or a successor
                // in the first dying state.
                Some(CellState::Alive)
                    if matches!(successor_state, Some(CellState::Dead))
                        || matches!(successor_state, Some(CellState::Dying(i)) if i != 2) =>
                {
                    None
                }

                // The state of the cell is unknown.
                None => match successor_state {
                    // The cell must be dead, or in the last dying state, which
                    // transitions to dead. If a dead cell would be born in this
                    // neighborhood, the cell must be in the last dying state.
                    Some(CellState::Dead) => {
                        if self
                            .rule
                            .implies(cell.descriptor())
                            .flags()
                            .contains(Implication::CurrentAlive)
                        {
                            self.set_cell::<PLAIN>(
                                cell,
                                CellState::from_number(num_states - 1),
                                Reason::Deduced,
                                None,
                                false,
                            );
                        }
                        Some(())
                    }

                    // The cell must be dead or alive, as determined by the rule.
                    Some(CellState::Alive) => {
                        let result = self.rule.implies(cell.descriptor());
                        if result.flags().contains(Implication::Conflict) {
                            return None;
                        }
                        if result.flags().contains(Implication::CurrentAlive) {
                            self.set_cell::<PLAIN>(
                                cell,
                                CellState::Alive,
                                Reason::Deduced,
                                None,
                                false,
                            );
                        } else if result.flags().contains(Implication::CurrentDead) {
                            self.set_cell::<PLAIN>(
                                cell,
                                CellState::Dead,
                                Reason::Deduced,
                                None,
                                false,
                            );
                        }
                        if result.flags().contains(Implication::NeighborhoodAlive) {
                            for neighbor in &cell.neighborhood[..cell.neighborhood_len] {
                                // Safety: the neighbors are in the same world as the cell.
                                if let Some(neighbor) = neighbor.as_ref()
                                    && neighbor.state().is_none()
                                {
                                    self.set_cell::<PLAIN>(
                                        neighbor,
                                        CellState::Alive,
                                        Reason::Deduced,
                                        None,
                                        false,
                                    );
                                }
                            }
                        }
                        Some(())
                    }

                    // The cell must be in the previous dying state.
                    Some(CellState::Dying(i)) => {
                        self.set_cell::<PLAIN>(
                            cell,
                            CellState::from_number(i - 1),
                            Reason::Deduced,
                            None,
                            false,
                        );
                        Some(())
                    }

                    // Nothing can be deduced from the successor.
                    None => Some(()),
                },

                // The cell is dead or alive, and the successor is dead, alive, or unknown.
                _ => {
                    let result = self.rule.implies(cell.descriptor());

                    // The descriptor does not imply anything.
                    if result.is_empty() {
                        return Some(());
                    }

                    // A conflict was found.
                    if result.flags().contains(Implication::Conflict) {
                        return None;
                    }

                    self.check_generations_implied::<PLAIN>(cell, state, result)
                }
            }
        }
    }

    /// Check a non-empty implication of a neighborhood descriptor for a
    /// Generations rule, when the cell itself is dead or alive.
    ///
    /// This is the slow path of [`check_generations`](World::check_generations),
    /// handling the implications that require setting the states of some cells.
    ///
    /// # Safety
    ///
    /// The cell must be in the same world as `self`.
    /// Otherwise the behavior is undefined.
    #[inline(never)]
    unsafe fn check_generations_implied<const PLAIN: bool>(
        &mut self,
        cell: &LifeCell,
        state: Option<CellState>,
        result: CheckResult,
    ) -> Option<()> {
        unsafe {
            // The descriptor implies that the successor is dead or alive.
            //
            // In this case, the successor was unknown, so there is no implication about
            // the cell itself or its neighbors. So we can return early.
            if result
                .flags()
                .intersects(Implication::SuccessorDead | Implication::SuccessorAlive)
                && let Some(successor) = cell.successor.as_ref()
            {
                let state = if result.flags().contains(Implication::SuccessorAlive) {
                    CellState::Alive
                } else if matches!(state, Some(CellState::Alive)) {
                    // An alive cell that does not survive enters the first dying state.
                    CellState::from_number(2)
                } else {
                    CellState::Dead
                };

                self.set_cell::<PLAIN>(successor, state, Reason::Deduced, None, false);

                return Some(());
            }

            // The descriptor implies that all unknown neighbors are alive.
            //
            // There is no "all unknown neighbors are dead" implication here: a neighbor
            // in a dying state would also behave as dead.
            if result.flags().contains(Implication::NeighborhoodAlive) {
                for neighbor in &cell.neighborhood[..cell.neighborhood_len] {
                    // Safety: the neighbors are in the same world as the cell.
                    if let Some(neighbor) = neighbor.as_ref()
                        && neighbor.state().is_none()
                    {
                        self.set_cell::<PLAIN>(
                            neighbor,
                            CellState::Alive,
                            Reason::Deduced,
                            None,
                            false,
                        );
                    }
                }
            }

            // For a non-totalistic rule, set the individual unknown neighbors
            // that are forced to be alive.
            //
            // The neighbors forced to be dead are ignored: a neighbor in a
            // dying state would also behave as dead.
            if result.forced() != 0 {
                let flags = result.flags();
                let mut forced = result.forced();
                for i in 0..self.rule.neighborhood_size {
                    if forced & (0b10 << (2 * i)) != 0 {
                        forced &= !(0b11 << (2 * i));
                    }
                }
                if forced != 0 {
                    self.set_forced_neighbors::<PLAIN>(cell, CheckResult::new(flags, forced));
                }
            }

            Some(())
        }
    }

    /// Set the individual unknown neighbors of a cell that are forced to be
    /// dead or alive.
    ///
    /// This is only meaningful for non-totalistic rules, where the arrangement
    /// of the neighbors matters.
    ///
    /// # Safety
    ///
    /// The cell must be in the same world as `self`.
    /// Otherwise the behavior is undefined.
    unsafe fn set_forced_neighbors<const PLAIN: bool>(
        &mut self,
        cell: &LifeCell,
        result: CheckResult,
    ) {
        unsafe {
            let mut forced = result.forced();

            while forced != 0 {
                let i = (forced.trailing_zeros() >> 1) as usize;
                forced &= !(0b11 << (2 * i));

                if let Some(state) = result.forced_neighbor(i)
                    && let Some(neighbor) = cell.neighborhood[i].as_ref()
                    && neighbor.state().is_none()
                {
                    self.set_cell::<PLAIN>(
                        neighbor,
                        state,
                        Reason::Deduced,
                        Some(Antecedent::Descriptor(cell)),
                        false,
                    );
                }
            }
        }
    }

    /// Check the neighborhood descriptor of a cell, its neighbors, and its predecessor.
    ///
    /// When the state of a cell is set, these are all the cells whose descriptors
    /// may be affected.
    ///
    /// This also checks if the front becomes empty, checks if the population is too large,
    /// and deduces the state of some cells by symmetry.
    ///
    /// If a conflict is found, return the reason as an [`Err`].
    ///
    /// # Safety
    ///
    /// The cell must be in the same world as `self`.
    /// Otherwise the behavior is undefined.
    #[inline]
    unsafe fn check_affected<const PLAIN: bool>(&mut self, cell: &LifeCell) -> Result<(), Confl> {
        unsafe {
            // A learned nogood is fully matched by the current partial
            // assignment: no solution can extend it. The flag is re-validated
            // here, because the search may have unwound past the match since
            // it was queued (the queue can empty right after the match, and
            // the step may end with a direct backtrack).
            if !PLAIN && let Some(id) = self.pending_nogood_confl {
                self.pending_nogood_confl = None;
                let cells = self.cells_ptr as *const LifeCell;
                let mut state_of = |i: u32| (*cells.add(i as usize)).state();
                if self.nogood_db.is_full_match(id, &mut state_of) {
                    return Err(Confl::Nogood(id));
                }
            }

            // Check if the front becomes empty.
            if self.front_count == 0 {
                return Err(Confl::Global);
            }

            // Check if the population is too large.
            if self.max_population.is_some() && self.below_max == 0 {
                return Err(Confl::Global);
            }

            // Deduce the state of some cells by symmetry.
            let state = cell.state().unwrap();
            for i in 0..cell.symmetry.len() {
                let symmetry = &*cell.symmetry[i];
                match symmetry.state() {
                    None => self.set_cell::<PLAIN>(
                        symmetry,
                        state,
                        Reason::Deduced,
                        Some(Antecedent::Symmetry(cell)),
                        false,
                    ),
                    Some(symmetry_state) if symmetry_state != state => {
                        return Err(Confl::Symmetry(cell, symmetry));
                    }
                    Some(_) => {}
                }
            }

            // Check the neighborhood descriptor of the cell itself.
            self.check_descriptor::<PLAIN>(cell)
                .ok_or(Confl::Rule(cell))?;

            // Check the neighborhood descriptor of the predecessor.
            if let Some(predecessor) = cell.predecessor.as_ref() {
                self.check_descriptor::<PLAIN>(predecessor)
                    .ok_or(Confl::Rule(predecessor))?;
            }

            // Check the neighborhood descriptors of the neighbors.
            //
            // For a totalistic rule, the non-null neighbors are packed to the
            // front of the array, so no null checks are needed.
            if self.rule.is_totalistic() {
                for neighbor in &cell.neighborhood[..cell.neighborhood_len] {
                    // Safety: the neighbors are in the same world as the cell.
                    let neighbor = &**neighbor;
                    self.check_descriptor::<PLAIN>(neighbor)
                        .ok_or(Confl::Rule(neighbor))?;
                }
            } else {
                for neighbor in &cell.neighborhood[..cell.neighborhood_len] {
                    // Safety: the neighbors are in the same world as the cell.
                    if let Some(neighbor) = neighbor.as_ref() {
                        self.check_descriptor::<PLAIN>(neighbor)
                            .ok_or(Confl::Rule(neighbor))?;
                    }
                }
            }

            Ok(())
        }
    }

    /// Check all cells in the stack that have not been checked yet.
    ///
    /// If a conflict is found, return the reason as an [`Err`].
    fn check_stack<const PLAIN: bool>(&mut self) -> Result<(), Confl> {
        if !PLAIN && self.config.nogood_guard {
            self.search_stats.queued_cells += (self.stack.len() - self.stack_index) as u64;
        }

        while self.stack_index < self.stack.len() {
            unsafe {
                let cell = &*self.stack[self.stack_index].0;
                self.check_affected::<PLAIN>(cell)?;
                self.stack_index += 1;
            }
        }

        Ok(())
    }

    /// Check the propagation queue during a lookahead probe.
    ///
    /// Stop after `cap` cells have been set since the beginning of the call,
    /// even if there are more cells to check.
    fn check_stack_with_cap(&mut self, cap: usize) -> Result<(), Confl> {
        let stack_len = self.stack.len();
        if self.config.nogood_guard {
            self.search_stats.queued_cells += (self.stack.len() - self.stack_index) as u64;
        }

        while self.stack_index < self.stack.len() {
            if self.stack.len() - stack_len > cap {
                break;
            }

            unsafe {
                let cell = &*self.stack[self.stack_index].0;
                self.check_affected::<false>(cell)?;
                self.stack_index += 1;
            }
        }

        Ok(())
    }

    /// Run the bounded joint checks on descriptor pairs near the next branch
    /// cell.
    ///
    /// This is called only after ordinary propagation has reached a fixed
    /// point. It examines a small, deterministic set of descriptors adjacent
    /// to the earliest unknown cell of the search chain. A deduction is
    /// committed with a complete explicit clause antecedent, so conflict
    /// analysis and nogood learning remain sound. A pair that is too large is
    /// skipped without drawing a conclusion.
    fn pair_consistency_step(&mut self) -> PairStep {
        if !self.config.pair_consistency {
            return PairStep::None;
        }

        let mut start = self.start;
        while let Some(cell) = unsafe { start.as_ref() } {
            if cell.state().is_some() {
                start = cell.next;
            } else {
                break;
            }
        }
        let Some(source) = (unsafe { start.as_ref() }) else {
            return PairStep::None;
        };
        let source_ptr = source as *const LifeCell;
        let source_index = unsafe { self.cell_index(source_ptr) };

        // Every pair includes the whole scope of the source, so if that scope
        // alone has more unknown cells than the pair limit, no pair can be
        // eligible. This cheap check avoids collecting candidate scopes on the
        // many early fixed points where the pair check would only be skipped.
        let mut source_unknowns = [std::ptr::null(); consistency::PAIR_UNKNOWN_LIMIT + 1];
        let mut source_unknown_len = 0;
        unsafe {
            let source_cells = std::iter::once(source_ptr)
                .chain(
                    source
                        .successor
                        .as_ref()
                        .map(|cell| cell as *const LifeCell),
                )
                .chain(
                    source.neighborhood[..source.neighborhood_len]
                        .iter()
                        .filter_map(|neighbor| neighbor.as_ref())
                        .map(|neighbor| neighbor as *const LifeCell),
                );
            for cell in source_cells {
                if (*cell).state().is_some() {
                    continue;
                }
                if source_unknowns[..source_unknown_len].contains(&cell) {
                    continue;
                }
                if source_unknown_len == consistency::PAIR_UNKNOWN_LIMIT {
                    return PairStep::None;
                }
                source_unknowns[source_unknown_len] = cell;
                source_unknown_len += 1;
            }
        }

        // A temporal predecessor/successor normally shares only the source
        // cell with the source scope, so it can never pass the shared >= 2
        // check. Only same-generation neighbors are considered.
        if source_unknown_len < 2 {
            return PairStep::None;
        }

        let mut candidates = [usize::MAX; MAX_PAIR_CANDIDATES];
        let mut candidate_len = 0;
        unsafe {
            for neighbor in &source.neighborhood[..source.neighborhood_len] {
                if let Some(neighbor) = neighbor.as_ref() {
                    let index = self.cell_index(neighbor as *const LifeCell);
                    push_pair_candidate(&mut candidates, &mut candidate_len, source_index, index);
                }
            }
        }

        // Screen on the exact shared/union counts before constructing the
        // role tables and enumerating. The first candidate decides whether
        // screening pays off: if it is ineligible, screen the remaining
        // candidates as well; if it is already eligible, keep the normal order
        // and avoid extra scans when most candidates will pass anyway.
        let mut eligible = [usize::MAX; MAX_PAIR_CANDIDATES];
        let mut eligible_len = 0;
        if candidate_len > 0 {
            let first_index = candidates[0];
            let first = unsafe { self.cell_by_index(first_index as u32) };
            let (shared, union) =
                unsafe { pair_overlap(&*first, &source_unknowns[..source_unknown_len]) };
            let first_eligible = shared >= 2 && union <= consistency::PAIR_UNKNOWN_LIMIT;
            if first_eligible {
                eligible[..candidate_len].copy_from_slice(&candidates[..candidate_len]);
                eligible_len = candidate_len;
            } else {
                for &candidate_index in &candidates[1..candidate_len] {
                    let candidate = unsafe { self.cell_by_index(candidate_index as u32) };
                    let (shared, union) = unsafe {
                        pair_overlap(&*candidate, &source_unknowns[..source_unknown_len])
                    };
                    if shared >= 2 && union <= consistency::PAIR_UNKNOWN_LIMIT {
                        eligible[eligible_len] = candidate_index;
                        eligible_len += 1;
                    }
                }
            }
        }
        let mut joins = 0;
        for &candidate_index in &eligible[..eligible_len] {
            let candidate = unsafe { self.cell_by_index(candidate_index as u32) };
            let result = unsafe { consistency::check_pair(&self.rule, source, &*candidate) };
            self.search_stats.pair_consistency_checks += 1;

            if result.assignments > 0 {
                joins += 1;
            }

            match result.outcome {
                PairCheck::TooFewShared | PairCheck::TooManyUnknowns => {}
                PairCheck::NoNewFact => {}
                PairCheck::Conflict => {
                    self.search_stats.pair_consistency_conflicts += 1;
                    return PairStep::Conflict(Confl::RulePair(source_ptr, candidate));
                }
                PairCheck::Deduced { target, state } => {
                    self.search_stats.pair_consistency_deductions += 1;
                    let antecedent = unsafe { self.pair_antecedent(source_ptr, candidate, target) };
                    unsafe {
                        self.set_cell::<false>(&*target, state, Reason::Deduced, antecedent, false);
                    }
                    return PairStep::Deduced;
                }
            }

            if joins >= MAX_PAIR_JOINS {
                break;
            }
        }

        PairStep::None
    }

    /// Build the explicit antecedent of a bounded pair deduction.
    ///
    /// The antecedent contains every cell that was known in either descriptor
    /// when the joint check ran, except the deduced cell itself. The pair
    /// check is exact, so these known inputs together with the two transition
    /// constraints are a complete explanation of the deduction.
    ///
    /// # Safety
    ///
    /// The source cells and the target must belong to the same world as
    /// `self`.
    unsafe fn pair_antecedent(
        &mut self,
        first: *const LifeCell,
        second: *const LifeCell,
        target: *const LifeCell,
    ) -> Option<Antecedent> {
        if !self.config.analysis_enabled() {
            return None;
        }

        let mut literals = Vec::new();
        unsafe {
            self.pair_descriptor_literals(first, second, target, self.stack.len(), &mut literals);
        }

        self.clause_scratch.clear();
        for &cell in &literals {
            let pos = unsafe { self.cell_pos[self.cell_index(cell)] };
            self.clause_scratch.push((cell, pos));
        }
        Some(Self::push_clause_reason(
            &mut self.reason_arena,
            &mut self.reason_arena_live,
            &self.clause_scratch,
        ))
    }

    /// Collect the known cells of two descriptors, without duplicate cells.
    ///
    /// The `before` filter and the `exclude` target have the same meaning as
    /// in [`descriptor_literals`](World::descriptor_literals).
    ///
    /// # Safety
    ///
    /// The source cells must belong to the same world as `self`.
    unsafe fn pair_descriptor_literals(
        &self,
        first: *const LifeCell,
        second: *const LifeCell,
        exclude: *const LifeCell,
        before: usize,
        literals: &mut Vec<*const LifeCell>,
    ) {
        literals.clear();
        let mut part = Vec::new();
        for source in [first, second] {
            unsafe {
                self.descriptor_literals(&*source, exclude, before, &mut part);
            }
            for &cell in &part {
                if !literals.contains(&cell) {
                    literals.push(cell);
                }
            }
        }
    }

    /// Backtrack to the last cell whose state was chosen as a guess,
    /// and try another state for it.
    ///
    /// For a 2-state rule, the cell is set to the opposite state.
    /// For a Generations rule, the cell is set to the next state, until all
    /// states have been tried.
    ///
    /// Return the status of the search after backtracking:
    /// - If this goes back to the time before the search started, return [`NoSolution`](Status::NoSolution).
    /// - Otherwise, return [`Running`](Status::Running).
    fn backtrack(&mut self) -> Status {
        self.backtrack_impl::<false>()
    }

    /// The backtracking implementation, specialized for the plain search.
    fn backtrack_impl<const PLAIN: bool>(&mut self) -> Status {
        if !PLAIN {
            // Rebuild the clause-reason arena if the unwind has left garbage.
            self.maybe_compact_reason_arena();
        }

        // With activity-based branching, a decision may be made on a cell that
        // is later in the chain than the earliest unknown cell, so the cells
        // before it can be set and unset during its subtree. The cursor must
        // then be moved to the earliest cell that becomes unknown again,
        // instead of the chain successor of the guessed cell. When activity is
        // disabled, the classic `cell.next` behavior is kept unchanged.
        let track = !PLAIN && self.config.activity;

        // The earliest unknown cell of the chain seen so far. The cursor is
        // always unknown at this point, so it is the initial candidate.
        let mut resume = self.start;
        let mut resume_rank = if track && !self.start.is_null() {
            unsafe { self.chain_pos[self.cell_index(self.start)] }
        } else {
            u32::MAX
        };

        while let Some((cell, reason)) = self.stack.pop() {
            unsafe {
                if !PLAIN {
                    self.pop_meta();
                }
                let cell = &*cell;
                match reason {
                    Reason::Known => break,
                    Reason::Deduced => {
                        if track {
                            let rank = self.chain_pos[self.cell_index(cell)];
                            if rank < resume_rank {
                                resume_rank = rank;
                                resume = cell;
                            }
                        }
                        self.unset_cell::<PLAIN>(cell);
                    }
                    Reason::Guessed => {
                        let state = cell.state().unwrap();
                        self.stack_index = self.stack.len();
                        if !track {
                            self.start = cell.next;
                        }
                        self.unset_cell::<PLAIN>(cell);

                        if self.rule.is_generations() {
                            let next = CellState::from_number(
                                ((state.number() as u16 + 1) % self.rule.num_states() as u16) as u8,
                            );
                            self.set_cell::<PLAIN>(
                                cell,
                                next,
                                Reason::TryAnother(self.rule.num_states() - 2),
                                None,
                                false,
                            );
                        } else {
                            // If the nogood database blocks the opposite
                            // state in the current context, the whole
                            // remaining subtree of this guess is known to
                            // be empty: do not re-enter it, and keep
                            // popping instead. This is the same check as
                            // in `nogood_check`, applied to the flip that
                            // restarts the enumeration.
                            //
                            // The cell itself has been unset, so the query
                            // sees exactly the context that the flipped
                            // assignment would live in.
                            if !PLAIN && self.config.nogood && self.guard.active {
                                let index = self.cell_index(cell) as u32;
                                // Read the cell states through a copy of the
                                // cells pointer, so that the closure does not
                                // borrow `self` while the database (a field
                                // of `self`) is borrowed mutably.
                                let cells = self.cells_ptr as *const LifeCell;
                                let mut state_of = |i: u32| (*cells.add(i as usize)).state();
                                let blocked = self
                                    .nogood_db
                                    .completed(index, !state, &mut state_of)
                                    .is_some();
                                if blocked {
                                    self.nogood_db.note_hit();
                                    // The cell stays unknown, so it becomes
                                    // the new cursor candidate.
                                    if track {
                                        let rank = self.chain_pos[self.cell_index(cell)];
                                        if rank < resume_rank {
                                            resume_rank = rank;
                                            resume = cell;
                                        }
                                    }
                                    continue;
                                }
                            }

                            self.set_cell::<PLAIN>(cell, !state, Reason::Deduced, None, true);
                        }
                        if track {
                            self.start = resume;
                        }
                        return Status::Running;
                    }
                    Reason::TryAnother(n) => {
                        let state = cell.state().unwrap();
                        self.stack_index = self.stack.len();
                        if !track {
                            self.start = cell.next;
                        }
                        self.unset_cell::<PLAIN>(cell);

                        let next = CellState::from_number(
                            ((state.number() as u16 + 1) % self.rule.num_states() as u16) as u8,
                        );
                        let reason = if n == 1 {
                            Reason::Deduced
                        } else {
                            Reason::TryAnother(n - 1)
                        };
                        self.set_cell::<PLAIN>(cell, next, reason, None, false);
                        if track {
                            self.start = resume;
                        }
                        return Status::Running;
                    }
                }
            }
        }

        Status::NoSolution
    }

    /// The value of the 1-based Luby sequence at `index`.
    ///
    /// The sequence starts `1, 1, 2, 1, 1, 2, 4, ...`. The definition is
    /// evaluated iteratively:
    ///
    /// - `luby(2^k - 1) = 2^(k - 1)`, and
    /// - `luby(i) = luby(i - 2^(k - 1) + 1)` for `2^(k - 1) <= i < 2^k - 1`.
    pub(crate) const fn luby(mut index: u64) -> u64 {
        let mut k = 1u32;
        while k < 63 && (1u64 << k) <= index {
            k += 1;
        }
        while index != (1u64 << k) - 1 {
            index -= (1u64 << (k - 1)) - 1;
            k = 1;
            while k < 63 && (1u64 << k) <= index {
                k += 1;
            }
        }
        1u64 << (k - 1)
    }

    /// The base interval of the Luby restart sequence, in conflicts.
    fn restart_unit(&self) -> u64 {
        self.config
            .restart_interval
            .map_or(RESTART_INTERVAL, |interval| interval as u64)
    }

    /// Whether a restart is due at the current conflict count.
    const fn restart_due(&self) -> bool {
        if !self.config.restart || !self.config.nogood {
            return false;
        }

        // The final segment after the cap is an ordinary complete search, so
        // `NoSolution` remains reachable.
        if self.restart_index >= RESTART_LIMIT {
            return false;
        }

        // A restart pops the flip carriers. Before the first reported solution
        // they only describe branches with no reported solution, so popping
        // them is safe. After a solution they must stay in place during an
        // enumeration. With `reduce_max_population`, every reported solution
        // is above the tightened bound, so re-entering its branch cannot
        // report a duplicate.
        if self.reported_solutions > 0 && !self.config.reduce_max_population {
            return false;
        }

        // A suspended machinery would make a deterministic restart repeat the
        // same path without learned clauses to prune it.
        if self.config.nogood_guard && !self.guard.active {
            return false;
        }

        self.search_stats.conflicts >= self.next_restart
    }

    /// Restart the search from the beginning of the search order.
    ///
    /// All search assignments are unset. The known cells, the learned
    /// nogoods, the saved phases, the conflict activity, and the random
    /// generator are kept; the flip carriers, the decision levels, and any
    /// pending nogood conflict are discarded because they describe the
    /// discarded trail. The Luby schedule advances.
    fn restart(&mut self) -> Status {
        self.search_stats.restarts += 1;

        // Pop the trail down to the known cells. Known entries are at the
        // bottom of the stack and must stay set.
        while let Some(&(cell, reason)) = self.stack.last() {
            if matches!(reason, Reason::Known) {
                break;
            }
            self.stack.pop();
            self.pop_meta();
            unsafe { self.unset_cell::<false>(&*cell) };
        }

        self.stack_index = self.stack.len();
        self.start = self.chain_head;
        self.pending_nogood_confl = None;
        self.current_level = 0;
        self.flip_levels.clear();
        self.maybe_compact_reason_arena();

        debug_assert_eq!(self.stack.len(), self.trail_meta.len());
        debug_assert_eq!(self.current_level, 0);
        debug_assert!(self.flip_levels.is_empty());

        self.restart_index += 1;
        let unit = self.restart_unit();
        let interval = unit.saturating_mul(Self::luby(self.restart_index + 1));
        self.next_restart = self.search_stats.conflicts.saturating_add(interval);

        Status::Running
    }

    /// Find a cell whose state is unknown, and make a guess.
    ///
    /// The cursor [`start`](World::start) always points at the earliest unknown
    /// cell of the search-order chain. When activity-based branching is
    /// enabled, the guessed cell may be a later cell of the chain: the cursor
    /// is then left unchanged, so that no unknown cell is skipped.
    ///
    /// If lookahead is enabled for a 2-state rule, the two states of the cell
    /// are probed first, and the result determines the state to guess, or
    /// whether the search should backtrack.
    fn guess<const PLAIN: bool>(&mut self) -> GuessResult {
        unsafe {
            // Advance the cursor past the cells that are already known. The
            // cells before the cursor are always known, so reaching the end of
            // the chain means that all cells are known.
            while let Some(cell) = self.start.as_ref() {
                if cell.state().is_some() {
                    self.start = cell.next;
                } else {
                    break;
                }
            }

            if self.start.is_null() {
                return GuessResult::Solved;
            }

            // Choose the cell to branch on. With activity-based branching the
            // cell may be later in the chain than the cursor, so the cursor is
            // not advanced here; the next call advances it past the cells that
            // this guess made known.
            let cell = if !PLAIN && self.config.activity {
                self.select_branch_cell(self.start)
            } else {
                self.start
            };
            let cell = &*cell;

            // If lookahead is enabled for a 2-state rule, probe both
            // states of the cell before guessing.
            //
            // The `Config::check` rejects lookahead for Generations
            // rules, so this condition is only a defense in depth.
            if !PLAIN && self.config.lookahead && !self.rule.is_generations() {
                match self.probe(cell) {
                    Some(state) => {
                        self.set_cell::<PLAIN>(cell, state, Reason::Guessed, None, true);
                        return GuessResult::Guessed;
                    }
                    // Neither state is possible: the current partial
                    // assignment is contradictory.
                    None => return GuessResult::Conflict,
                }
            }

            // If phase saving is enabled and the cell has been set
            // before, guess its last state first.
            let state = if !PLAIN
                && self.config.phase_saving
                && let Some(phase) = cell.phase.get()
            {
                phase
            } else {
                match self.config.new_state {
                    NewState::Alive => CellState::Alive,
                    NewState::Dead => CellState::Dead,
                    NewState::Random => {
                        if self.rule.is_generations() {
                            CellState::from_number(self.rng.random_range(0..self.rule.num_states()))
                        } else {
                            self.rng.random()
                        }
                    }
                }
            };
            self.set_cell::<PLAIN>(cell, state, Reason::Guessed, None, true);
            if PLAIN {
                self.start = cell.next;
            }
            GuessResult::Guessed
        }
    }

    /// Choose the cell to guess among the first
    /// [`ACTIVITY_WINDOW`](crate::world::ACTIVITY_WINDOW) unknown cells of the
    /// search-order chain, starting at `first`.
    ///
    /// The cell with the highest conflict activity is chosen; ties keep the
    /// search order, so the default order is preserved when no cell has any
    /// activity yet. `first` must be unknown.
    ///
    /// # Safety
    ///
    /// `first` must be in the same world as `self`.
    /// Otherwise the behavior is undefined.
    unsafe fn select_branch_cell(&self, first: *const LifeCell) -> *const LifeCell {
        let mut best = first;
        let mut best_activity = self.activity[unsafe { self.cell_index(first) }];
        let mut cell = unsafe { (*first).next };

        for _ in 1..ACTIVITY_WINDOW {
            if cell.is_null() {
                break;
            }

            // Safety: the cells of the chain are in the same world as `self`.
            if unsafe { (*cell).state().is_none() } {
                let activity = self.activity[unsafe { self.cell_index(cell) }];
                if activity > best_activity {
                    best_activity = activity;
                    best = cell;
                }
            }

            cell = unsafe { (*cell).next };
        }

        best
    }

    /// Probe the two states of a cell to see which one is better to guess.
    ///
    /// For each state, the cell is temporarily set to that state, and the
    /// propagation is run until the queue is empty or
    /// [`MAX_PROBE_DEDUCTIONS`] cells have been set. The probe is then rolled
    /// back.
    ///
    /// Return the state that should be guessed:
    /// - If one state leads to a conflict, return the other state.
    /// - If both states are consistent, return the state that led to more
    ///   deductions (dead on ties).
    /// - If both states lead to a conflict, return [`None`], meaning that the
    ///   current partial assignment is contradictory.
    ///
    /// This is only called for 2-state rules.
    ///
    /// # Safety
    ///
    /// The cell must be in the same world as `self`, and its state must be
    /// unknown. Otherwise the behavior is undefined.
    unsafe fn probe(&mut self, cell: &LifeCell) -> Option<CellState> {
        let mut scores = [0usize; 2];
        let mut conflict = [false; 2];

        let states = [CellState::Dead, CellState::Alive];
        for (i, &state) in states.iter().enumerate() {
            let stack_len = self.stack.len();
            let stack_index = self.stack_index;

            self.in_probe = true;
            unsafe {
                self.set_cell::<false>(cell, state, Reason::Guessed, None, true);
            }
            let ok = self.check_stack_with_cap(MAX_PROBE_DEDUCTIONS).is_ok();

            let score = self.stack.len() - stack_len;

            // Roll back the probe. This must happen while `in_probe` is still
            // set: the nogood counters of the probe's own assignments were
            // not updated, and the rollback must skip them symmetrically.
            while self.stack.len() > stack_len {
                let (probe_cell, _) = self.stack.pop().unwrap();
                unsafe {
                    self.pop_meta();
                    self.unset_cell::<false>(&*probe_cell);
                }
            }
            self.in_probe = false;
            self.stack_index = stack_index;

            scores[i] = score;
            conflict[i] = !ok;
        }

        if conflict[0] && conflict[1] {
            None
        } else if conflict[0] {
            Some(CellState::Alive)
        } else if conflict[1] {
            Some(CellState::Dead)
        } else if scores[1] > scores[0] {
            Some(CellState::Alive)
        } else {
            Some(CellState::Dead)
        }
    }

    /// Update the matched-literal counters after a cell was set to a state,
    /// and fire the nogoods that became one literal short of a full match.
    ///
    /// A firing forces the remaining unknown cell of a nogood away from its
    /// recorded state during propagation — this is unit propagation on the
    /// learned nogoods, and it is what intercepts the forbidden patterns that
    /// are completed by *deductions*, which the guess-time checks alone never
    /// see. The forced assignment is an ordinary deduction justified by an
    /// `Antecedent::Clause` built from the other literals of the nogood; if
    /// that reason goes stale later, the conflict analysis falls back to
    /// chronological backtracking.
    ///
    /// If setting the cell completed a nogood fully, the id of the entry is
    /// recorded in [`pending_nogood_confl`](World::pending_nogood_confl), and
    /// `check_affected` reports it as a [`Confl::Nogood`] conflict.
    ///
    /// # Safety
    ///
    /// The cell index and state must describe the assignment that was just
    /// made by [`set_cell`](World::set_cell). Otherwise the behavior is
    /// undefined.
    pub(crate) unsafe fn nogood_after_set(&mut self, index: u32, state: CellState) {
        // Read the cell states through a copy of the cells pointer, so that
        // the callbacks do not borrow `self` while the database (a field of
        // `self`) is borrowed mutably.
        let cells = self.cells_ptr as *const LifeCell;

        let full_match = self
            .nogood_db
            .on_set(index, state, &mut self.nogood_scratch);
        if full_match.is_some() && self.pending_nogood_confl.is_none() {
            self.pending_nogood_confl = full_match;
        }

        while let Some(id) = self.nogood_scratch.pop() {
            // A full match has already been queued: the current partial
            // assignment is doomed, so there is no point in forcing more
            // cells before the conflict is raised.
            if self.pending_nogood_confl.is_some() {
                break;
            }

            let mut state_of = |i: u32| unsafe { (*cells.add(i as usize)).state() };
            let Some((target, blocked)) = self.nogood_db.fire_candidate(id, &mut state_of) else {
                continue;
            };

            self.nogood_db.note_fired(id);

            // Build the clause literals in the reusable scratch buffer, then
            // append them to the reason arena. The scratch buffer and the
            // arena are disjoint fields, so both can be borrowed at once, and
            // neither step allocates.
            unsafe {
                let target_cell = &*cells.add(target as usize);
                self.clause_scratch.clear();
                for &(i, s) in self.nogood_db.entry_literals(id) {
                    if i != target {
                        let other = cells.add(i as usize);
                        debug_assert_eq!((*other).state(), Some(s));
                        let pos = self.cell_pos[self.cell_index(other)];
                        self.clause_scratch.push((other, pos));
                    }
                }
                let antecedent = Self::push_clause_reason(
                    &mut self.reason_arena,
                    &mut self.reason_arena_live,
                    &self.clause_scratch,
                );

                self.set_cell::<false>(
                    target_cell,
                    !blocked,
                    Reason::Deduced,
                    Some(antecedent),
                    false,
                );
            }
        }
    }

    /// The machinery work counter of the cost guard.
    ///
    /// It sums the propagation re-checks after a backjump, the descriptor
    /// cells scanned by conflict analysis, and the index bucket updates of
    /// the nogood database: the work that exists only because the
    /// experimental machinery is enabled.
    #[inline]
    const fn machinery_work(&self) -> u64 {
        self.search_stats.queued_cells
            + self.search_stats.analysis_scanned
            + self.nogood_db.stats().bucket_updates
    }

    /// Evaluate the cost guard and suspend or resume the machinery.
    ///
    /// The guard is opt-in via [`Config::nogood_guard`](crate::Config::nogood_guard);
    /// without it the machinery always stays active and this is a no-op. With
    /// it, the guard measures the machinery work over the last
    /// `GUARD_INTERVAL` search steps and suspends the machinery when the work
    /// exceeds the budget; a suspended machinery is re-probed after an
    /// exponentially growing cooldown.
    fn guard_check(&mut self) {
        if !self.config.nogood_guard {
            return;
        }

        let steps = self.search_stats.steps;
        if self.guard.active {
            let interval = steps - self.guard.check_step;
            if interval < self.guard.interval {
                return;
            }
            let work = self.machinery_work() - self.guard.check_work;
            if work > self.guard.budget.saturating_mul(interval) {
                self.suspend_machinery();
            } else {
                // A clean interval decays the backoff, so the machinery is
                // re-probed sooner when it has been cheap.
                self.guard.suspensions = self.guard.suspensions.saturating_sub(1);
                self.guard.check_step = steps;
                self.guard.check_work = self.machinery_work();
            }
        } else if steps >= self.guard.resume_step {
            self.resume_machinery();
        }
    }

    /// Suspend the conflict analysis and the nogood database.
    ///
    /// The search then behaves like the plain chronological search: conflicts
    /// backtrack without analysis, and the database neither propagates nor
    /// learns. The database keeps its entries; its counters are rebuilt by
    /// [`resume_machinery`](World::resume_machinery) before it is used again.
    fn suspend_machinery(&mut self) {
        self.guard.active = false;
        self.guard.suspensions = self.guard.suspensions.saturating_add(1);
        self.search_stats.guard_suspensions += 1;
        let backoff = self.guard.suspensions.min(crate::world::GUARD_MAX_BACKOFF);
        self.guard.resume_step = self
            .search_stats
            .steps
            .saturating_add(self.guard.suspension << backoff);
        self.pending_nogood_confl = None;
        self.nogood_db.set_active(false);
    }

    /// Re-enable the machinery after a suspension.
    ///
    /// The nogood counters were not maintained while the database was
    /// suspended, so they are rebuilt from the world state before propagation
    /// resumes.
    fn resume_machinery(&mut self) {
        self.guard.active = true;
        self.search_stats.guard_resumes += 1;
        self.guard.check_step = self.search_stats.steps;
        self.guard.check_work = self.machinery_work();
        if self.config.nogood {
            let cells = self.cells_ptr as *const LifeCell;
            let mut state_of = |i: u32| unsafe { (*cells.add(i as usize)).state() };
            self.nogood_db.resync(&mut state_of);
        }
        self.nogood_db.set_active(true);
    }

    /// One step of the search.
    ///
    /// `PLAIN` removes every experimental hook at compile time. Both variants
    /// share the same source, so the default path stays close to the original
    /// chronological search without duplicating its logic.
    fn step_impl<const PLAIN: bool>(&mut self) -> Status {
        if !PLAIN {
            self.guard_check();
        }

        match self.check_stack::<PLAIN>() {
            Ok(()) => {
                if !PLAIN {
                    match self.pair_consistency_step() {
                        PairStep::Deduced => return Status::Running,
                        PairStep::Conflict(confl) => return self.handle_conflict(confl),
                        PairStep::None => {}
                    }
                }

                match self.guess::<PLAIN>() {
                    GuessResult::Guessed => Status::Running,
                    GuessResult::Solved => Status::Solved,
                    GuessResult::Conflict => {
                        self.search_stats.conflicts += 1;
                        self.backtrack_impl::<PLAIN>()
                    }
                }
            }
            Err(confl) => {
                if PLAIN {
                    self.search_stats.conflicts += 1;
                    self.backtrack_impl::<true>()
                } else {
                    self.handle_conflict(confl)
                }
            }
        }
    }

    /// Handle a conflict by conflict analysis or chronological backtracking.
    ///
    /// This is shared by the ordinary propagation conflicts and the conflicts
    /// found by the pair consistency check.
    fn handle_conflict(&mut self, confl: Confl) -> Status {
        self.search_stats.conflicts += 1;
        match confl {
            Confl::Rule(_) | Confl::RulePair(_, _) | Confl::Symmetry(_, _) | Confl::Nogood(_)
                if self.config.analysis_enabled() && self.guard.active =>
            {
                self.analyze(confl)
            }
            _ => {
                // Conflicts handled by chronological backtracking do not
                // reach `analyze`, so record their activity here. The
                // analyzed conflicts bump the literals of their learned
                // clause in `analyze` instead.
                if self.config.activity {
                    self.bump_conflict(confl);
                }
                self.backtrack()
            }
        }
    }

    /// Bump the activity of the cells of a local conflict that is handled by
    /// chronological backtracking.
    ///
    /// This is a no-op when [`Config::activity`](crate::Config::activity) is
    /// disabled. A [`Global`](Confl::Global) conflict has no cells to bump.
    fn bump_conflict(&mut self, confl: Confl) {
        match confl {
            // Safety: the cells of a conflict are in the same world as `self`.
            Confl::Rule(source) => unsafe { self.bump_activity(source) },
            Confl::RulePair(first, second) => unsafe {
                self.bump_activity(first);
                self.bump_activity(second);
            },
            Confl::Symmetry(cell, symmetry) => unsafe {
                self.bump_activity(cell);
                self.bump_activity(symmetry);
            },
            // A `Nogood` conflict is always analyzed when it occurs, because
            // the database is only active when the conflict analysis machinery
            // is enabled. It is therefore not handled here.
            Confl::Nogood(_) | Confl::Global => {}
        }
    }

    /// Update the lowest re-check position for a cell whose descriptor changed
    /// when a popped cell was unset.
    ///
    /// Only a cell that remains set after the pops has an incremental check
    /// that can become stale: a cell that is popped (its level is above the
    /// backjump target) and a cell that is already unknown are both checked
    /// when they are set again, and their stale (or initial) position must
    /// not drag the re-check down to the bottom of the stack.
    ///
    /// # Safety
    ///
    /// The cell must be in the same world as `self`.
    /// Otherwise the behavior is undefined.
    unsafe fn note_affected(&self, cell: *const LifeCell, pop_target: u32, recheck: &mut usize) {
        if cell.is_null() {
            return;
        }
        unsafe {
            if (*cell).state().is_none() {
                return;
            }
        }
        let index = unsafe { self.cell_index(cell) };
        let pos = self.cell_pos[index] as usize;
        if self.trail_meta[pos].level > pop_target {
            return;
        }
        if pos < *recheck {
            *recheck = pos;
        }
    }

    /// Analyze a local conflict and resume the search.
    ///
    /// This is the CA analogue of CDCL conflict analysis. The conflicting
    /// literal set is resolved backwards through the antecedents of the
    /// deductions (see [`Antecedent`](crate::cell::Antecedent)), until exactly
    /// one literal remains at the current decision level: the first unique
    /// implication point (1-UIP).
    ///
    /// The resumption policy depends on [`Config::backjump`](crate::Config::backjump):
    ///
    /// - With backjumping, the search pops the trail down to the highest level
    ///   of the remaining literals and re-sets the 1-UIP cell to the opposite
    ///   state, justified by the learned clause.
    /// - Without backjumping (chronological nogood learning), the analyzed
    ///   nogood is learned into the persistent database and the search resumes
    ///   with the ordinary [`backtrack`](World::backtrack).
    ///
    /// A literal with no antecedent (a guess, or the flip of a guess by
    /// [`backtrack`](World::backtrack)) is resolved by simply removing it, like
    /// a decision in SAT.
    ///
    /// If the conflict cannot be analyzed (no 1-UIP is found), the search
    /// backtracks chronologically.
    fn analyze(&mut self, confl: Confl) -> Status {
        debug_assert!(self.config.analysis_enabled());

        // The previous backtracks may have left garbage in the clause-reason
        // arena; compact it before this analysis adds more reasons.
        self.maybe_compact_reason_arena();

        let current = self.current_level;

        // A conflict before the first guess can never be resolved by
        // backjumping, so the search backtracks chronologically.
        if current == 0 {
            return self.backtrack();
        }

        // Bump the analysis stamp. A stamp of zero means "not seen".
        self.analysis_stamp = self.analysis_stamp.wrapping_add(1);
        if self.analysis_stamp == 0 {
            self.seen_stamp.fill(0);
            self.analysis_stamp = 1;
        }

        let mut clause: Vec<*const LifeCell> = Vec::new();
        let mut literals: Vec<*const LifeCell> = Vec::new();

        let mut max_level = 0;
        let mut seen_count = 0;

        // Note a literal of the clause being built. A literal at the current
        // level is marked for resolution, unless it was already marked; a
        // literal below the current level is kept in the learned clause.
        //
        // This accesses raw memory, so it must be called in an [`unsafe`] block.
        macro_rules! note_lit {
            ($lit:expr) => {{
                let lit = $lit;
                if (*lit).state().is_some() {
                    let index = self.cell_index(lit);
                    let level = self.cell_level[index];
                    if level == current {
                        if self.seen_stamp[index] != self.analysis_stamp {
                            self.seen_stamp[index] = self.analysis_stamp;
                            seen_count += 1;
                        }
                    } else if level != 0 && self.seen_stamp[index] != self.analysis_stamp {
                        self.seen_stamp[index] = self.analysis_stamp;
                        clause.push(lit);
                        max_level = max_level.max(level);
                    }
                }
            }};
        }

        // The seed: the literals that directly participate in the conflict.
        match confl {
            Confl::Rule(source) => unsafe {
                self.descriptor_literals(&*source, std::ptr::null(), usize::MAX, &mut literals);
                self.search_stats.analysis_scanned += (*source).neighborhood_len as u64 + 2;
            },
            Confl::RulePair(first, second) => unsafe {
                self.pair_descriptor_literals(
                    first,
                    second,
                    std::ptr::null(),
                    usize::MAX,
                    &mut literals,
                );
                self.search_stats.analysis_scanned +=
                    (*first).neighborhood_len as u64 + (*second).neighborhood_len as u64 + 4;
            },
            Confl::Symmetry(cell, symmetry) => {
                literals.push(cell);
                literals.push(symmetry);
                self.search_stats.analysis_scanned += 1;
            }
            Confl::Nogood(id) => unsafe {
                // Every cell of the nogood holds its recorded state; those
                // assignments are exactly what makes the assignment doomed.
                for &(i, state) in self.nogood_db.entry_literals(id) {
                    let cell = self.cell_by_index(i);
                    debug_assert_eq!((*cell).state(), Some(state));
                    literals.push(cell);
                }
            },
            Confl::Global => unreachable!(),
        }
        unsafe {
            for &lit in &literals {
                note_lit!(lit);
            }
        }

        if seen_count == 0 {
            // No literal at the current level is involved: the conflict is
            // independent of the current decision, so just backtrack.
            return self.backtrack();
        }

        // Resolution: walk the trail downwards (read-only), and resolve the
        // marked literals at the current level, until only one remains.
        let mut i = self.stack.len();
        while seen_count > 1 {
            if i == 0 {
                // Defensive: the trail is exhausted without a 1-UIP.
                return self.backtrack();
            }
            i -= 1;

            let lit = self.stack[i].0;
            if self.trail_meta[i].level != current {
                continue;
            }

            let index = unsafe { self.cell_index(lit) };
            if self.seen_stamp[index] != self.analysis_stamp {
                continue;
            }

            // A reasonless literal at the current level can only be the
            // decision carrier of this level (the invariant of the trail),
            // which is the 1-UIP; stop the resolution here.
            if self.trail_meta[i].antecedent.is_none() {
                break;
            }

            // Resolve this literal: unmark it, and replace it by its antecedent.
            self.seen_stamp[index] = 0;
            seen_count -= 1;

            let antecedent = self.trail_meta[i].antecedent.clone();
            let ok = unsafe { self.reason_literals(lit, antecedent, i, &mut literals) };
            if !ok {
                // The reason of the literal is stale (a learned clause whose
                // cells have been set again since), so the resolution cannot
                // be trusted. Just backtrack chronologically.
                return self.backtrack();
            }
            unsafe {
                for &lit in &literals {
                    note_lit!(lit);
                }
            }
        }

        // Find the 1-UIP: the last remaining marked literal at the current level.
        let uip = loop {
            if i == 0 {
                // Defensive: the trail is exhausted without a 1-UIP.
                return self.backtrack();
            }
            i -= 1;
            let lit = self.stack[i].0;
            if self.trail_meta[i].level != current {
                continue;
            }
            let index = unsafe { self.cell_index(lit) };
            if self.seen_stamp[index] == self.analysis_stamp {
                break lit;
            }
        };

        // The state of the 1-UIP cell before it is popped.
        let state = unsafe { (*uip).state() }.unwrap();

        // Chronological nogood learning: learn the analyzed conflict into the
        // persistent database, then resume with the ordinary chronological
        // backtracking. The clause reason of the non-chronological path below
        // is not created, and the flip-carrier protocol of the enumeration
        // guard is not needed: `backtrack` applies the flip protocol itself.
        //
        // The 1-UIP cell still holds its rejected state, so the new database
        // entry starts fully matched; the backtracking that follows unsets the
        // cell and brings the matched counter back in sync.
        if !self.config.backjump {
            self.learn_analysis_nogood(uip, state, &clause);
            self.bump_learned(uip, &clause);
            return self.backtrack();
        }

        // The enumeration protocol guard.
        //
        // A flip carrier ([`TrailMeta::flip`](crate::world::TrailMeta::flip)) is the
        // chronological flip of [`backtrack`](World::backtrack): its first
        // branch has been exhausted by the search — possibly after reporting
        // solutions — while its current branch is still being explored. The
        // conflict analysis must preserve this:
        //
        // - if the 1-UIP *is* the flip carrier, the restoration below would
        //   re-set the flip cell to its exhausted first-branch value,
        //   re-deriving an already reported solution from the rest of the
        //   complete assignment; and
        // - if the backjump target reaches the deepest flip carrier, popping
        //   it would discard the flip and let the search re-guess the flip
        //   cell into its exhausted first branch.
        //
        // In both cases (which coincide: the deepest flip carrier is at the
        // current level exactly when the target below would reach it), the
        // learned clause proves the whole flip branch contradictory — every
        // literal of the clause is still on the trail. The branch can
        // therefore be skipped soundly: fall back to chronological
        // backtracking, which abandons the flip branch and retries the
        // previous decision, exactly as the enumeration protocol requires.
        let pop_target = max_level.max(self.deepest_flip_level());
        if pop_target >= current {
            self.learn_analysis_nogood(uip, state, &clause);
            self.bump_learned(uip, &clause);
            return self.backtrack();
        }

        // Truncate the trail down to the backjump target: the highest level
        // of the learned clause, but never at or below the deepest flip
        // carrier (see the enumeration protocol guard above).
        //
        // This pops the 1-UIP cell as well, since it is at a higher level.
        //
        // The search chain (the `next` pointers) is in a fixed spatial order
        // that differs from the trail order, so the resumption point is the
        // chain-earliest cell among the popped ones: any popped cell before
        // the chosen resumption point would otherwise never be revisited.
        //
        // With activity-based branching the cursor may point at an unknown
        // cell that is not popped, so it is the initial candidate as well.
        let mut resume = self.start;
        let mut resume_rank = if self.start.is_null() {
            u32::MAX
        } else {
            unsafe { self.chain_pos[self.cell_index(self.start)] }
        };
        // The lowest trail position of a remaining cell whose descriptor has
        // been changed by the pops. That cell and the cells above it must be
        // re-checked, since their incremental checks are stale (for example,
        // a symmetry deduction may not have set the mirrored cells).
        let mut recheck = self.stack.len();
        while self.current_level > pop_target {
            let (cell, _) = self.stack.pop().unwrap();
            let rank = unsafe { self.chain_pos[self.cell_index(cell)] };
            if rank < resume_rank {
                resume_rank = rank;
                resume = cell;
            }
            unsafe {
                let popped = &*cell;
                // The popped cell updated the descriptors of its neighbors
                // and its predecessor; re-check from the lowest one. The
                // popped cell itself still counts, since it is set until the
                // `unset_cell` below.
                self.note_affected(cell, pop_target, &mut recheck);
                if let Some(pred) = popped.predecessor.as_ref() {
                    self.note_affected(pred as *const LifeCell, pop_target, &mut recheck);
                }
                for neighbor in &popped.neighborhood[..popped.neighborhood_len] {
                    if let Some(neighbor) = neighbor.as_ref() {
                        self.note_affected(neighbor as *const LifeCell, pop_target, &mut recheck);
                    }
                }
                self.pop_meta();
                self.unset_cell::<false>(&*cell);
            }
        }

        self.stack_index = recheck;
        self.start = resume;

        // Learn the nogood for the persistent database.
        self.learn_analysis_nogood(uip, state, &clause);
        self.bump_learned(uip, &clause);

        // Record the learned clause: each literal with its current stack
        // position. The clause is valid while the cells stay at these
        // positions, i.e. until the cells are set again. The literals are
        // appended to the reason arena, so the reason costs no allocation.
        self.clause_scratch.clear();
        for &cell in &clause {
            let pos = unsafe { self.cell_pos[self.cell_index(cell)] };
            self.clause_scratch.push((cell, pos));
        }
        let antecedent = Self::push_clause_reason(
            &mut self.reason_arena,
            &mut self.reason_arena_live,
            &self.clause_scratch,
        );

        // Re-set the 1-UIP cell to the opposite state, justified by the
        // learned clause.
        unsafe {
            let uip = &*uip;
            self.set_cell::<false>(uip, !state, Reason::Deduced, Some(antecedent), false);
        }

        Status::Running
    }

    /// Bump the activity of the 1-UIP cell and the literals of a learned clause,
    /// and decay the activity.
    ///
    /// This is a no-op when [`Config::activity`](crate::Config::activity) is
    /// disabled. It is called once per analyzed conflict.
    fn bump_learned(&mut self, uip: *const LifeCell, clause: &[*const LifeCell]) {
        if self.activity.is_empty() {
            return;
        }
        // Safety: the cells of a learned clause are in the same world as `self`.
        unsafe { self.bump_activity(uip) };
        for &lit in clause {
            unsafe { self.bump_activity(lit) };
        }
        self.decay_activity();
    }

    /// Learn the nogood of a conflict analysis.
    ///
    /// The nogood consists of the 1-UIP cell with its rejected state, and
    /// the literals of the learned clause with their current states. It is
    /// unconditionally valid within one world; whether it can be reused in
    /// other worlds is not tracked yet, so the database is dropped whenever
    /// the world is rebuilt.
    ///
    /// The clause cells are still set when this is called: the analysis never
    /// pops below the highest level of the clause (or falls back to
    /// chronological backtracking without popping at all). The 1-UIP cell
    /// itself may still hold its rejected state — this happens when the
    /// analysis falls back before popping — in which case the new entry
    /// starts fully matched; the chronological backtracking that follows
    /// unsets the cell and brings the matched counter back in sync.
    ///
    fn learn_analysis_nogood(
        &mut self,
        uip: *const LifeCell,
        state: CellState,
        clause: &[*const LifeCell],
    ) {
        if !self.config.nogood {
            return;
        }

        let mut literals = Vec::with_capacity(clause.len() + 1);
        literals.push((unsafe { self.cell_index(uip) } as u32, state));
        unsafe {
            for &lit in clause.iter() {
                literals.push((self.cell_index(lit) as u32, (*lit).state().unwrap()));
            }
        }

        // Read the cell states through a copy of the cells pointer, so that
        // the callback does not borrow `self` while the database (a field of
        // `self`) is borrowed mutably.
        let cells = self.cells_ptr as *const LifeCell;
        let mut state_of = |i: u32| unsafe { (*cells.add(i as usize)).state() };
        self.nogood_db
            .learn(literals.into_boxed_slice(), &mut state_of);
    }

    /// Collect the known cells in the neighborhood descriptor of a cell.
    ///
    /// This recovers the literals that contribute to a rule-based deduction or
    /// a conflict from the source cell of the descriptor. The `exclude`
    /// argument is the cell that was deduced (which is not part of its own
    /// antecedent), or [`std::ptr::null`] for a conflict seed. The `before`
    /// argument filters the cells to those at earlier stack positions: the
    /// exact antecedent of a deduction consists of the descriptor cells that
    /// were already in the stack when the deduction happened, so a cell set
    /// later (e.g. one that would have changed the deduction) is not part of
    /// it. A conflict seed uses [`usize::MAX`] to include all of them.
    ///
    /// # Safety
    ///
    /// The source cell must be in the same world as `self`.
    /// Otherwise the behavior is undefined.
    unsafe fn descriptor_literals(
        &self,
        source: &LifeCell,
        exclude: *const LifeCell,
        before: usize,
        literals: &mut Vec<*const LifeCell>,
    ) {
        literals.clear();
        unsafe {
            for neighbor in &source.neighborhood[..source.neighborhood_len] {
                // Safety: the neighbors are in the same world as the cell.
                if let Some(neighbor) = neighbor.as_ref()
                    && neighbor.state().is_some()
                    && (self.cell_pos[self.cell_index(neighbor as *const LifeCell)] as usize)
                        < before
                {
                    let neighbor = neighbor as *const LifeCell;
                    if neighbor != exclude {
                        literals.push(neighbor);
                    }
                }
            }

            if let Some(successor) = source.successor.as_ref()
                && successor.state().is_some()
                && (self.cell_pos[self.cell_index(successor as *const LifeCell)] as usize) < before
            {
                let successor = successor as *const LifeCell;
                if successor != exclude {
                    literals.push(successor);
                }
            }

            if source.state().is_some()
                && (self.cell_pos[self.cell_index(source as *const LifeCell)] as usize) < before
            {
                let source = source as *const LifeCell;
                if source != exclude {
                    literals.push(source);
                }
            }
        }
    }

    /// Collect the literals of the antecedent of a cell.
    ///
    /// The antecedent of a rule-based deduction is the exact reason of the
    /// deduction: the part of the descriptor of its source cell that was
    /// known when the deduction happened, excluding the deduced cell itself.
    /// A cell with no antecedent (a guess, or a guess flipped by
    /// [`backtrack`](World::backtrack)) has no reason literals.
    ///
    /// The `position` argument is the stack position of the deduced cell, used
    /// to filter the descriptor to the cells that were known at deduction time.
    ///
    /// Return `false` if the antecedent of a learned clause is stale, i.e. one
    /// of its cells is not at the recorded stack position anymore. In that
    /// case the reason is not valid anymore, and the conflict analysis must
    /// fall back to chronological backtracking.
    ///
    /// # Safety
    ///
    /// The cell and the antecedent must be in the same world as `self`.
    /// Otherwise the behavior is undefined.
    unsafe fn reason_literals(
        &mut self,
        cell: *const LifeCell,
        antecedent: Option<Antecedent>,
        position: usize,
        literals: &mut Vec<*const LifeCell>,
    ) -> bool {
        literals.clear();
        let scanned = match &antecedent {
            Some(Antecedent::Descriptor(source)) => unsafe {
                (*(*source)).neighborhood_len as u64 + 2
            },
            Some(Antecedent::Symmetry(_)) => 1,
            Some(Antecedent::Clause { len, .. }) => u64::from(*len),
            None => 0,
        };
        let result = match antecedent {
            Some(Antecedent::Descriptor(source)) => unsafe {
                self.descriptor_literals(&*source, cell, position, literals);
                true
            },
            Some(Antecedent::Symmetry(source)) => {
                if source != cell {
                    unsafe {
                        if (*source).state().is_some() {
                            literals.push(source);
                        }
                    }
                }
                true
            }
            Some(Antecedent::Clause { start, len }) => {
                let arena = &self.reason_arena[start as usize..(start + len) as usize];
                for &(cell, pos) in arena {
                    unsafe {
                        if (*cell).state().is_none() || self.cell_pos[self.cell_index(cell)] != pos
                        {
                            // The clause is stale.
                            return false;
                        }
                        literals.push(cell);
                    }
                }
                true
            }
            None => true,
        };
        self.search_stats.analysis_scanned += scanned;
        result
    }

    /// When a pattern is found, check that its period is correct.
    ///
    /// For example, when we are searching for a period 4 oscillator,
    /// we need to exclude still lifes and period 2 oscillators.
    fn check_period(&self) -> bool {
        let (w, h, p) = (
            self.config.width as i32,
            self.config.height as i32,
            self.config.period as i32,
        );
        let dx = self.config.dx;
        let dy = self.config.dy;

        // The actual period of the pattern must be a divisor of the period we are searching for.

        'd: for d in 2..=p {
            if p % d == 0 && dx % d == 0 && dy % d == 0 {
                // Check that if the actual period is p / d.
                // If so, return false.

                let p0 = p / d;
                let dx0 = dx / d;
                let dy0 = dy / d;

                // We only need to check the cells in the first generation.
                for x in 0..w {
                    for y in 0..h {
                        let state0 = self.get_cell_state((x, y, 0));
                        let state1 = self.get_cell_state((x - dx0, y - dy0, p0));
                        if state0 != state1 {
                            continue 'd;
                        }
                    }
                }

                return false;
            }
        }

        true
    }

    /// The main loop of the search.
    ///
    /// Search for a solution, or until the maximum number of steps is reached.
    ///
    /// Update and return the search status.
    pub fn search(&mut self, max_steps: impl Into<Option<usize>>) -> Status {
        let mut steps = 0;
        let max_steps = max_steps.into();
        let plain = self.config.is_plain();

        let mut status = match self.status {
            // If the current status is `Solved`, backtrack to find the next solution.
            Status::Solved => {
                if self.config.reduce_max_population {
                    let population = *self.population.iter().min().unwrap();
                    self.max_population = Some(population - 1);
                    self.config.max_population = self.max_population;
                    self.below_max = self
                        .population
                        .iter()
                        .filter(|&&pop| pop < population)
                        .count();

                    // A tighter population bound is a new search problem.
                    // Start a fresh Luby sequence for it.
                    if self.config.restart {
                        self.restart_index = 0;
                        self.next_restart = self
                            .search_stats
                            .conflicts
                            .saturating_add(self.restart_unit());
                    }
                }
                if plain {
                    self.backtrack_impl::<true>()
                } else {
                    self.backtrack()
                }
            }
            Status::NoSolution => Status::NoSolution,
            _ => Status::Running,
        };

        while status == Status::Running && max_steps.is_none_or(|max_steps| steps < max_steps) {
            status = if plain {
                self.step_impl::<true>()
            } else {
                self.step_impl::<false>()
            };

            // If a pattern is found, check that its period is correct,
            // and backtrack if not.
            if status == Status::Solved && !self.check_period() {
                self.search_stats.conflicts += 1;
                status = if plain {
                    self.backtrack_impl::<true>()
                } else {
                    self.backtrack()
                };
            }

            // A restart is only performed while the search is still running,
            // so a reported solution is never discarded by a restart.
            if !plain && status == Status::Running && self.restart_due() {
                status = self.restart();
            }

            steps += 1;
            self.search_stats.steps += 1;
        }

        if status == Status::Solved {
            self.reported_solutions += 1;
        }

        self.status = status;

        status
    }
}
