//! Differential completeness tests against an independent brute-force oracle.
//!
//! The tests in this file do not use the search engine to decide whether an
//! assignment is a solution. Instead, they enumerate the assignments of the
//! free cells of a small world and check the rule transitions, the periodic
//! boundary condition, the symmetry and known-cell constraints, the population
//! bound, and the subperiod filter with a small independent implementation
//! that only relies on `ca-rules2` and `ca-symmetry` (through the public
//! re-exports).
//!
//! For each configuration the engine's solution set is then compared with the
//! oracle:
//!
//! - Every engine solution must be a valid assignment (soundness), and no
//!   solution may be reported twice.
//! - Every equivalence class of valid assignments under spatial translation,
//!   spatial symmetries of the box, and generation rotation must contain at
//!   least one engine solution (completeness up to the intended front
//!   optimization). The trivial all-background pattern is always excluded,
//!   because the non-empty-front optimization always rejects it.
//! - When `Config::disable_front` is enabled, front pruning excludes nothing,
//!   so the engine's solutions must equal the oracle's valid assignments
//!   exactly as a multiset, with no equivalence-class quotient.

use ca_rules2::{Rule as ParsedRule, parse_rule as parse_rule_str};
use factoriosrc_lib::{
    CellState, Config, KnownCell, NewState, SearchOrder, Status, Symmetry, Transformation, World,
};
use std::collections::{HashMap, HashSet};

/// An independent brute-force model of a search configuration.
struct Oracle {
    width: i32,
    height: i32,
    period: i32,
    radius: i32,
    states: u8,
    dx: i32,
    dy: i32,
    transform: Transformation,
    symmetry: Symmetry,
    totalistic: bool,
    birth: Vec<u64>,
    survival: Vec<u64>,
    neighbors: Vec<(i32, i32)>,
    /// Background state of each generation `0..period`.
    background: Vec<u8>,
    /// The state counted as part of the pattern.
    pattern_state: u8,
    /// Fixed states of the box cells, indexed by [`Oracle::index`].
    ///
    /// This includes cells fixed to the background by the diagonal width and
    /// the known cells from the configuration.
    fixed: Vec<Option<u8>>,
    max_population: Option<usize>,
    /// Whether patterns with a smaller fundamental period are skipped.
    skip_subperiod: bool,
    /// Whether patterns with a larger symmetry group are skipped.
    skip_subsymmetry: bool,
}

impl Oracle {
    fn new(config: &Config) -> Self {
        let rule: ParsedRule = parse_rule_str(&config.rule_str).unwrap();
        let width = config.width as i32;
        let height = config.height as i32;
        let period = config.period as i32;
        let states = rule.states as u8;
        let has_b0 = rule.contains_b0();
        let has_s_max = rule.survival.contains(&rule.neighborhood.max_condition());
        let background: Vec<u8> = (0..period)
            .map(|t| {
                if !has_b0 {
                    0
                } else if has_s_max {
                    1
                } else {
                    (t % states as i32) as u8
                }
            })
            .collect();
        let pattern_state = u8::from(!(has_b0 && has_s_max));

        let cell_count = (width * height * period) as usize;
        let mut fixed = vec![None; cell_count];
        if let Some(d) = config.diagonal_width {
            for t in 0..period {
                for y in 0..height {
                    for x in 0..width {
                        if (x - y).abs() >= d as i32 {
                            let i = index(width, period, x, y, t);
                            fixed[i] = Some(background[t as usize]);
                        }
                    }
                }
            }
        }
        for known in &config.known_cells {
            let i = index(
                width,
                period,
                known.x as i32,
                known.y as i32,
                known.t as i32,
            );
            if let Some(existing) = fixed[i] {
                assert_eq!(
                    existing,
                    known.state.number(),
                    "known cell conflicts with the implicit background in {config:?}"
                );
            } else {
                fixed[i] = Some(known.state.number());
            }
        }

        Self {
            width,
            height,
            period,
            radius: rule.radius() as i32,
            states,
            dx: config.dx,
            dy: config.dy,
            transform: config.transformation,
            symmetry: config.symmetry,
            totalistic: rule.is_totalistic(),
            birth: rule.birth.clone(),
            survival: rule.survival.clone(),
            neighbors: rule.neighbor_coords(),
            background,
            pattern_state,
            fixed,
            max_population: config.max_population,
            skip_subperiod: config.skip_subperiod,
            skip_subsymmetry: config.skip_subsymmetry,
        }
    }

    fn index(&self, x: i32, y: i32, t: i32) -> usize {
        index(self.width, self.period, x, y, t)
    }

    /// The state of a cell, assuming it is in generation `0..period`.
    ///
    /// Cells outside the logical box are in the background state. Diagonal
    /// cells and known cells are encoded in the assignment itself.
    fn state_at(&self, assignment: &[u8], x: i32, y: i32, t: i32) -> u8 {
        if (0..self.width).contains(&x) && (0..self.height).contains(&y) {
            assignment[self.index(x, y, t)]
        } else {
            self.background[t as usize]
        }
    }

    /// The canonical coordinates of the successor of `(x, y, t)`.
    fn successor_coord(&self, x: i32, y: i32, t: i32) -> (i32, i32, i32) {
        if t + 1 < self.period {
            (x, y, t + 1)
        } else {
            let nx = x + self.dx;
            let ny = y + self.dy;
            let (tx, ty) = self
                .transform
                .apply_with_size(nx, ny, self.width, self.height);
            (tx, ty, 0)
        }
    }

    /// The state that the rule assigns to the cell `(x, y, t)`.
    fn expected_next(&self, assignment: &[u8], x: i32, y: i32, t: i32) -> u8 {
        let center = self.state_at(assignment, x, y, t);

        // A dying cell always transitions to the next state.
        if center >= 2 {
            return (center + 1) % self.states;
        }

        let mut alive = 0u64;
        let mut mask = 0u64;
        for (i, &(ox, oy)) in self.neighbors.iter().enumerate() {
            if self.state_at(assignment, x + ox, y + oy, t) == 1 {
                alive += 1;
                mask |= 1 << i;
            }
        }

        let conditions = if center == 0 {
            &self.birth
        } else {
            &self.survival
        };
        let matched = if self.totalistic {
            conditions.contains(&alive)
        } else {
            conditions.contains(&mask)
        };

        if center == 0 {
            u8::from(matched)
        } else if matched {
            1
        } else if self.states > 2 {
            2
        } else {
            0
        }
    }

    fn is_valid(&self, assignment: &[u8]) -> bool {
        // Check the rule transitions for every cell in the padded box: cells
        // outside the logical box are fixed to the background, and their
        // transitions constrain the cells inside the box near the boundary.
        for t in 0..self.period {
            for y in -self.radius..self.height + self.radius {
                for x in -self.radius..self.width + self.radius {
                    let (sx, sy, st) = self.successor_coord(x, y, t);
                    let next = self.state_at(assignment, sx, sy, st);
                    if self.expected_next(assignment, x, y, t) != next {
                        return false;
                    }
                }
            }
        }

        // A cell whose predecessor is outside the padded box is fixed to the
        // background state after the period wrap.
        let r = self.radius;
        for y in 0..self.height {
            for x in 0..self.width {
                let (px, py) =
                    self.transform
                        .inverse()
                        .apply_with_size(x, y, self.width, self.height);
                let (px, py) = (px - self.dx, py - self.dy);
                if (!(-r..self.width + r).contains(&px) || !(-r..self.height + r).contains(&py))
                    && assignment[self.index(x, y, 0)] != self.background[0]
                {
                    return false;
                }
            }
        }

        // The pattern must be invariant under its symmetry.
        for t in 0..self.period {
            for y in 0..self.height {
                for x in 0..self.width {
                    for s in self.symmetry.transformations() {
                        let (x2, y2) = s.apply_with_size(x, y, self.width, self.height);
                        assert!(
                            (0..self.width).contains(&x2) && (0..self.height).contains(&y2),
                            "symmetry maps a box cell outside the box"
                        );
                        if assignment[self.index(x, y, t)] != assignment[self.index(x2, y2, t)] {
                            return false;
                        }
                    }
                }
            }
        }

        // The maximum population bounds the minimum population across the
        // generations.
        if let Some(max_population) = self.max_population {
            let mut at_or_below = false;
            for t in 0..self.period {
                let mut population = 0;
                for y in 0..self.height {
                    for x in 0..self.width {
                        if assignment[self.index(x, y, t)] == self.pattern_state {
                            population += 1;
                        }
                    }
                }
                if population <= max_population {
                    at_or_below = true;
                    break;
                }
            }
            if !at_or_below {
                return false;
            }
        }

        // Patterns with a smaller fundamental period are skipped.
        if self.skip_subperiod {
            for d in 2..=self.period {
                if self.period % d != 0 || self.dx % d != 0 || self.dy % d != 0 {
                    continue;
                }
                let p0 = self.period / d;
                let dx0 = self.dx / d;
                let dy0 = self.dy / d;
                let mut smaller = true;
                'outer: for x in 0..self.width {
                    for y in 0..self.height {
                        let state0 = assignment[self.index(x, y, 0)];
                        let state1 = self.state_at(assignment, x - dx0, y - dy0, p0);
                        if state0 != state1 {
                            smaller = false;
                            break 'outer;
                        }
                    }
                }
                if smaller {
                    return false;
                }
            }
        }

        // Patterns whose symmetry group properly contains the configured
        // symmetry are skipped.
        if self.skip_subsymmetry {
            for transformation in Transformation::iter() {
                if transformation.is_element_of(self.symmetry) {
                    continue;
                }
                if transformation.requires_square() && self.width != self.height {
                    continue;
                }
                let mut invariant = true;
                'check: for t in 0..self.period {
                    for y in 0..self.height {
                        for x in 0..self.width {
                            let (x2, y2) =
                                transformation.apply_with_size(x, y, self.width, self.height);
                            if !(0..self.width).contains(&x2)
                                || !(0..self.height).contains(&y2)
                                || assignment[self.index(x, y, t)]
                                    != assignment[self.index(x2, y2, t)]
                            {
                                invariant = false;
                                break 'check;
                            }
                        }
                    }
                }
                if invariant {
                    return false;
                }
            }
        }

        true
    }

    fn is_background_only(&self, assignment: &[u8]) -> bool {
        assignment.iter().enumerate().all(|(i, &state)| {
            let t = (i as i32) % self.period;
            state == self.background[t as usize]
        })
    }

    /// Enumerate all valid assignments of the free cells.
    fn brute_force(&self) -> Vec<Vec<u8>> {
        let cell_count = self.fixed.len();
        let mut base = vec![0u8; cell_count];
        let mut free = Vec::new();
        for (i, slot) in self.fixed.iter().enumerate() {
            match slot {
                Some(state) => base[i] = *state,
                None => free.push(i),
            }
        }

        assert!(
            free.len() <= 18,
            "brute-force oracle would enumerate {} assignments",
            u64::from(self.states).pow(free.len() as u32)
        );

        let base_states = u64::from(self.states);
        let total = base_states.pow(free.len() as u32);
        let mut result = Vec::new();
        for code in 0..total {
            let mut assignment = base.clone();
            let mut rest = code;
            for &i in &free {
                assignment[i] = (rest % base_states) as u8;
                rest /= base_states;
            }
            if self.is_valid(&assignment) {
                result.push(assignment);
            }
        }
        result
    }
}

fn index(width: i32, period: i32, x: i32, y: i32, t: i32) -> usize {
    ((y * width + x) * period + t) as usize
}

fn engine_solutions(config: &Config) -> Vec<Vec<u8>> {
    let width = config.width as i32;
    let height = config.height as i32;
    let period = config.period as i32;
    let mut world = World::new(config.clone()).unwrap();
    let mut solutions = Vec::new();
    while world.search(None) == Status::Solved {
        let mut assignment = vec![0u8; (width * height * period) as usize];
        for t in 0..period {
            for y in 0..height {
                for x in 0..width {
                    let state = world.get_cell_state((x, y, t)).unwrap();
                    assignment[index(width, period, x, y, t)] = state.number();
                }
            }
        }
        solutions.push(assignment);
    }
    solutions
}

struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(len: usize) -> Self {
        Self {
            parent: (0..len).collect(),
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let a = self.find(a);
        let b = self.find(b);
        if a != b {
            self.parent[b] = a;
        }
    }
}

/// Check soundness and completeness of the engine's search for `config`.
fn assert_complete(config: &Config) {
    let mut config = config.clone();
    config.check().unwrap();

    let oracle = Oracle::new(&config);
    let expected = oracle.brute_force();
    let expected_set: HashSet<&Vec<u8>> = expected.iter().collect();

    let solutions = engine_solutions(&config);
    let mut seen = HashSet::new();
    for solution in &solutions {
        assert!(
            expected_set.contains(solution),
            "engine returned an invalid solution for {config:?}: {solution:?}"
        );
        assert!(
            seen.insert(solution.clone()),
            "engine returned a duplicate solution for {config:?}: {solution:?}"
        );
    }

    // With front pruning disabled, every valid assignment must be enumerated
    // exactly once, without any equivalence-class quotient.
    if config.disable_front && !config.reduce_max_population {
        let mut sorted_expected = expected.clone();
        let mut sorted_solutions = solutions.clone();
        sorted_expected.sort_unstable();
        sorted_solutions.sort_unstable();
        assert_eq!(
            sorted_solutions, sorted_expected,
            "with disable_front, engine must enumerate exactly the oracle's valid assignments for {config:?}"
        );
        return;
    }

    // Only the trivial all-background pattern may be excluded by the
    // non-empty-front optimization before applying the equivalence classes.
    let nontrivial: Vec<Vec<u8>> = expected
        .into_iter()
        .filter(|assignment| !oracle.is_background_only(assignment))
        .collect();
    let index_of: HashMap<Vec<u8>, usize> = nontrivial
        .iter()
        .enumerate()
        .map(|(i, assignment)| (assignment.clone(), i))
        .collect();

    let width = oracle.width;
    let height = oracle.height;
    let period = oracle.period;

    // Spatial symmetries of the box that keep the box invariant.
    let mut geometric: Vec<HashMap<(i32, i32), (i32, i32)>> = Vec::new();
    for t in Transformation::iter() {
        let mut inverse = HashMap::new();
        let mut valid = true;
        for y in 0..height {
            for x in 0..width {
                let (x2, y2) = t.apply_with_size(x, y, width, height);
                if !(0..width).contains(&x2) || !(0..height).contains(&y2) {
                    valid = false;
                    break;
                }
                inverse.insert((x2, y2), (x, y));
            }
            if !valid {
                break;
            }
        }
        if valid {
            geometric.push(inverse);
        }
    }

    let mut uf = UnionFind::new(nontrivial.len());
    let mut action = vec![0u8; (width * height * period) as usize];

    for (i, assignment) in nontrivial.iter().enumerate() {
        // Spatial translations that do not clip any non-background cell.
        for sx in -(width - 1)..=(width - 1) {
            for sy in -(height - 1)..=(height - 1) {
                if sx == 0 && sy == 0 {
                    continue;
                }
                let mut unclipped = true;
                'clip: for y in 0..height {
                    for x in 0..width {
                        let in_image =
                            (0..width).contains(&(x - sx)) && (0..height).contains(&(y - sy));
                        if !in_image {
                            for t in 0..period {
                                if assignment[index(width, period, x, y, t)]
                                    != oracle.background[t as usize]
                                {
                                    unclipped = false;
                                    break 'clip;
                                }
                            }
                        }
                    }
                }
                if !unclipped {
                    continue;
                }
                for t in 0..period {
                    for y in 0..height {
                        for x in 0..width {
                            let value = oracle.state_at(assignment, x + sx, y + sy, t);
                            action[index(width, period, x, y, t)] = value;
                        }
                    }
                }
                if let Some(&j) = index_of.get(&action) {
                    uf.union(i, j);
                }
            }
        }

        // Spatial symmetries and generation rotations, and their combinations.
        let time_rotations = 0..period;
        for inverse_map in &geometric {
            for k in time_rotations.clone() {
                for t in 0..period {
                    for y in 0..height {
                        for x in 0..width {
                            let (ox, oy) = inverse_map[&(x, y)];
                            let ot = (t + k) % period;
                            action[index(width, period, x, y, t)] =
                                assignment[index(width, period, ox, oy, ot)];
                        }
                    }
                }
                if let Some(&j) = index_of.get(&action) {
                    uf.union(i, j);
                }
            }
        }
    }

    let mut covered: HashSet<usize> = HashSet::new();
    for solution in &solutions {
        if let Some(&i) = index_of.get(solution) {
            covered.insert(uf.find(i));
        }
    }
    for (i, assignment) in nontrivial.iter().enumerate() {
        let root = uf.find(i);
        if !covered.contains(&root) {
            let mut class_members = Vec::new();
            for (j, other) in nontrivial.iter().enumerate() {
                if uf.find(j) == root {
                    class_members.push(other.clone());
                }
            }
            panic!(
                "unsolved equivalence class for {config:?}:\nclass size {}, member: {assignment:?}\nall class members: {class_members:?}",
                class_members.len()
            );
        }
    }
}

#[test]
fn test_oracle_smoke() {
    assert_complete(&Config::new("B3/S23", 2, 2, 1));
    assert_complete(&Config::new("B3/S23", 3, 2, 1));
    assert_complete(&Config::new("B3/S23", 2, 2, 2));
}

#[test]
fn test_oracle_all_search_orders() {
    for order in [
        SearchOrder::RowFirst,
        SearchOrder::ColumnFirst,
        SearchOrder::Diagonal,
    ] {
        assert_complete(&Config::new("B3/S23", 2, 2, 1).with_search_order(order));
        assert_complete(&Config::new("B3/S23", 3, 3, 1).with_search_order(order));
    }
    for order in [SearchOrder::RowFirst, SearchOrder::ColumnFirst] {
        assert_complete(&Config::new("B3/S23", 2, 3, 1).with_search_order(order));
    }
}

#[test]
fn test_oracle_symmetries_and_transformations() {
    // Symmetries of a 3x3 or 2x2 box.
    for symmetry in [
        Symmetry::C1,
        Symmetry::C2,
        Symmetry::C4,
        Symmetry::D2H,
        Symmetry::D2V,
        Symmetry::D2D,
        Symmetry::D2A,
        Symmetry::D4O,
        Symmetry::D4X,
        Symmetry::D8,
    ] {
        assert_complete(&Config::new("B3/S23", 3, 3, 1).with_symmetry(symmetry));
        assert_complete(&Config::new("B3/S23", 2, 2, 2).with_symmetry(symmetry));
    }

    // Non-trivial transformations and translations.
    assert_complete(&Config::new("B3/S23", 3, 3, 2).with_transformation(Transformation::R1));
    assert_complete(&Config::new("B3/S23", 3, 3, 2).with_transformation(Transformation::R2));
    assert_complete(&Config::new("B3/S23", 3, 3, 2).with_transformation(Transformation::R3));
    assert_complete(
        &Config::new("B3/S23", 3, 3, 2)
            .with_transformation(Transformation::R2)
            .with_symmetry(Symmetry::C2),
    );
    // Glide reflections.
    assert_complete(
        &Config::new("B3/S23", 3, 3, 2)
            .with_transformation(Transformation::S0)
            .with_translations(1, 0),
    );
    assert_complete(
        &Config::new("B3/S23", 3, 3, 2)
            .with_transformation(Transformation::S2)
            .with_translations(0, 1),
    );
    assert_complete(
        &Config::new("B3/S23", 3, 3, 2)
            .with_transformation(Transformation::S1)
            .with_translations(1, 1),
    );
    assert_complete(
        &Config::new("B3/S23", 3, 3, 2)
            .with_transformation(Transformation::S3)
            .with_translations(1, -1),
    );
    // Spaceship translations.
    assert_complete(&Config::new("B3/S23", 3, 2, 2).with_translations(1, 0));
    assert_complete(&Config::new("B3/S23", 3, 2, 2).with_translations(0, 1));
    assert_complete(&Config::new("B3/S23", 2, 2, 2).with_translations(-1, 0));
}

#[test]
fn test_oracle_diagonal_width_and_known_cells() {
    assert_complete(
        &Config::new("B3/S23", 4, 4, 1)
            .with_diagonal_width(2)
            .with_transformation(Transformation::S1),
    );
    assert_complete(&Config::new("B3/S23", 3, 3, 1).with_diagonal_width(2));
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1)
            .with_diagonal_width(2)
            .with_search_order(SearchOrder::RowFirst),
    );
    assert_complete(
        &Config::new("B3/S23", 2, 2, 1).with_known_cell(KnownCell::new(0, 0, 0, CellState::Dead)),
    );
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1).with_known_cell(KnownCell::new(1, 1, 0, CellState::Alive)),
    );
    assert_complete(
        &Config::new("B3/S23", 2, 2, 2).with_known_cell(KnownCell::new(1, 1, 1, CellState::Alive)),
    );
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1)
            .with_known_cells([
                KnownCell::new(0, 0, 0, CellState::Alive),
                KnownCell::new(2, 2, 0, CellState::Dead),
            ])
            .with_symmetry(Symmetry::C2),
    );
}

#[test]
fn test_oracle_rules_and_population() {
    assert_complete(&Config::new("B2a/S12", 3, 3, 1));
    assert_complete(&Config::new("B2a/S12", 2, 2, 2));
    assert_complete(&Config::new("B2/S34H", 2, 2, 1));
    assert_complete(&Config::new("B2/S34H", 3, 2, 1));
    assert_complete(&Config::new("B026/S1", 2, 2, 2));
    assert_complete(&Config::new("B03/S23", 3, 3, 2));
    assert_complete(&Config::new("B0/S8", 2, 2, 1));
    assert_complete(&Config::new("B0/S8", 2, 2, 2));
    assert_complete(&Config::new("3457/357/5", 2, 2, 1));
    assert_complete(&Config::new("B0/S23/3", 1, 2, 3));
    assert_complete(&Config::new("3457/357/5", 1, 2, 2));
    assert_complete(&Config::new("B3/S23", 2, 2, 2).with_max_population(1));
    assert_complete(&Config::new("B3/S23", 3, 3, 1).with_max_population(4));
    assert_complete(&Config::new("B0/S8", 2, 2, 1).with_max_population(1));
}

#[test]
fn test_oracle_new_state_and_experimental_options() {
    for new_state in [NewState::Dead, NewState::Alive, NewState::Random] {
        assert_complete(
            &Config::new("B3/S23", 3, 3, 1)
                .with_new_state(new_state)
                .with_seed(7),
        );
    }
    assert_complete(&Config::new("B3/S23", 3, 3, 1).with_phase_saving());
    assert_complete(&Config::new("B3/S23", 3, 3, 1).with_activity());
    assert_complete(&Config::new("B3/S23", 3, 3, 1).with_lookahead());
    assert_complete(&Config::new("B3/S23", 3, 3, 1).with_nogood());
    assert_complete(&Config::new("B3/S23", 3, 3, 1).with_backjump());
    assert_complete(&Config::new("B3/S23", 3, 3, 1).with_nogood().with_backjump());
}

#[test]
fn test_oracle_random_probability() {
    for pct in [0, 25, 50, 75, 100] {
        assert_complete(
            &Config::new("B3/S23", 3, 3, 1)
                .with_new_state(NewState::Random)
                .with_random_probability(pct)
                .with_seed(7),
        );
    }
    for (rule, w, h, p, pct) in [
        ("B3/S23", 2, 2, 2, 20),
        ("B3/S23", 2, 2, 2, 80),
        ("B03/S23", 2, 2, 2, 0),
        ("B03/S23", 2, 2, 2, 30),
        ("B03/S23", 2, 2, 2, 100),
    ] {
        assert_complete(
            &Config::new(rule, w, h, p)
                .with_new_state(NewState::Random)
                .with_random_probability(pct)
                .with_seed(11),
        );
    }
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1)
            .with_new_state(NewState::Random)
            .with_random_probability(40)
            .with_disable_front(true)
            .with_seed(3),
    );
    // Ignored when new_state is not Random; solution set is unchanged.
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1)
            .with_new_state(NewState::Dead)
            .with_random_probability(90),
    );
}

#[test]
fn test_oracle_reverse_search_order() {
    for order in [
        SearchOrder::RowFirst,
        SearchOrder::ColumnFirst,
        SearchOrder::Diagonal,
    ] {
        assert_complete(
            &Config::new("B3/S23", 3, 3, 1)
                .with_search_order(order)
                .with_reverse_search_order(),
        );
        assert_complete(
            &Config::new("B3/S23", 3, 3, 2)
                .with_search_order(order)
                .with_reverse_search_order(),
        );
    }
    assert_complete(&Config::new("B3/S23", 2, 3, 1).with_reverse_search_order());
    assert_complete(
        &Config::new("B3/S23", 3, 3, 2)
            .with_symmetry(Symmetry::D2H)
            .with_reverse_search_order(),
    );
    assert_complete(
        &Config::new("B3/S23", 3, 3, 2)
            .with_transformation(Transformation::S1)
            .with_translations(1, 1)
            .with_reverse_search_order(),
    );
    assert_complete(
        &Config::new("B3/S23", 4, 4, 1)
            .with_diagonal_width(2)
            .with_transformation(Transformation::S1)
            .with_reverse_search_order(),
    );
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1)
            .with_known_cell(KnownCell::new(1, 1, 0, CellState::Alive))
            .with_reverse_search_order(),
    );
    assert_complete(&Config::new("B0/S8", 2, 2, 2).with_reverse_search_order());
    assert_complete(&Config::new("3457/357/5", 2, 2, 1).with_reverse_search_order());
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1)
            .with_reverse_search_order()
            .with_activity(),
    );
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1)
            .with_reverse_search_order()
            .with_nogood(),
    );
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1)
            .with_reverse_search_order()
            .with_nogood()
            .with_backjump(),
    );
}

#[test]
fn test_oracle_disable_front() {
    // With the front disabled, even all-background patterns and every
    // translation/symmetric variant must be enumerated exactly once.
    assert_complete(&Config::new("B3/S23", 3, 3, 1).with_disable_front(true));
    assert_complete(
        &Config::new("B3/S23", 2, 2, 2)
            .with_disable_front(true)
            .with_skip_subperiod(false),
    );
    assert_complete(
        &Config::new("B3/S23", 3, 2, 1)
            .with_disable_front(true)
            .with_search_order(SearchOrder::RowFirst),
    );
    assert_complete(
        &Config::new("B3/S23", 2, 3, 1)
            .with_disable_front(true)
            .with_search_order(SearchOrder::ColumnFirst)
            .with_reverse_search_order(),
    );
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1)
            .with_disable_front(true)
            .with_search_order(SearchOrder::Diagonal),
    );

    // Symmetries, transformations, and translations still apply and do not
    // cause duplicate enumeration of symmetric solutions.
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1)
            .with_disable_front(true)
            .with_symmetry(Symmetry::D8),
    );
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1)
            .with_disable_front(true)
            .with_symmetry(Symmetry::D2H),
    );
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1)
            .with_disable_front(true)
            .with_transformation(Transformation::S1),
    );
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1)
            .with_disable_front(true)
            .with_transformation(Transformation::R2)
            .with_symmetry(Symmetry::C2),
    );
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1)
            .with_disable_front(true)
            .with_translations(-1, 1),
    );

    // Known cells, diagonal width, population bounds, and skip options.
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1)
            .with_disable_front(true)
            .with_known_cells([
                KnownCell::new(0, 0, 0, CellState::Dead),
                KnownCell::new(1, 1, 0, CellState::Alive),
            ]),
    );
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1)
            .with_disable_front(true)
            .with_diagonal_width(1),
    );
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1)
            .with_disable_front(true)
            .with_max_population(2),
    );
    assert_complete(
        &Config::new("B3/S23", 2, 2, 2)
            .with_disable_front(true)
            .with_skip_subsymmetry(true),
    );

    // Experimental search modes must also enumerate the exact same multiset.
    for config in [
        Config::new("B3/S23", 3, 3, 1).with_disable_front(true),
        Config::new("B2a/S12", 2, 2, 1).with_disable_front(true),
        Config::new("MAPHmlphg", 2, 2, 1).with_disable_front(true),
        Config::new("B03/S23", 2, 2, 2).with_disable_front(true),
        Config::new("B0/S8", 2, 2, 1).with_disable_front(true),
        Config::new("B2/S/3", 2, 2, 1).with_disable_front(true),
        Config::new("3457/357/5", 2, 2, 1).with_disable_front(true),
    ] {
        assert_complete(&config);
        assert_complete(&config.clone().with_phase_saving());
        assert_complete(&config.clone().with_activity());
    }
    for config in [
        Config::new("B3/S23", 3, 3, 1).with_disable_front(true),
        Config::new("B03/S23", 2, 2, 2).with_disable_front(true),
    ] {
        assert_complete(&config.clone().with_lookahead());
        assert_complete(&config.clone().with_nogood());
        assert_complete(&config.clone().with_backjump());
        assert_complete(&config.clone().with_nogood().with_backjump());
    }

    // Pinning every cell to the background yields the trivial solution iff
    // front pruning is disabled.
    let mut pinned = Config::new("B3/S23", 2, 2, 1);
    for y in 0..2 {
        for x in 0..2 {
            pinned
                .known_cells
                .push(KnownCell::new(x, y, 0, CellState::Dead));
        }
    }
    assert_eq!(engine_solutions(&pinned).len(), 0);
    assert_eq!(
        engine_solutions(&pinned.clone().with_disable_front(true)).len(),
        1
    );
}

#[test]
fn test_oracle_skip_options() {
    assert_complete(&Config::new("B3/S23", 3, 3, 2).with_skip_subperiod(false));
    assert_complete(&Config::new("B3/S23", 2, 2, 2).with_skip_subperiod(false));
    assert_complete(&Config::new("B3/S23", 3, 3, 1).with_skip_subsymmetry(true));
    assert_complete(&Config::new("B3/S23", 2, 2, 2).with_skip_subsymmetry(true));
    assert_complete(
        &Config::new("B3/S23", 3, 3, 1)
            .with_symmetry(Symmetry::D2H)
            .with_skip_subsymmetry(true),
    );
    assert_complete(
        &Config::new("B3/S23", 4, 3, 1)
            .with_symmetry(Symmetry::C1)
            .with_skip_subsymmetry(true),
    );
    assert_complete(
        &Config::new("B3/S23", 3, 3, 2)
            .with_skip_subsymmetry(true)
            .with_phase_saving()
            .with_activity(),
    );
}

#[test]
fn test_oracle_reduce_max_population() {
    for base in [
        Config::new("B3/S23", 3, 3, 1),
        Config::new("B3/S23", 2, 2, 2),
        Config::new("B2/S34H", 2, 2, 1),
        Config::new("B03/S23", 2, 2, 2),
    ] {
        let mut config = base.clone();
        config.check().unwrap();
        let oracle = Oracle::new(&config);
        let expected_min = oracle
            .brute_force()
            .iter()
            .filter(|assignment| !oracle.is_background_only(assignment))
            .map(|assignment| {
                (0..oracle.period)
                    .map(|t| {
                        (0..oracle.height)
                            .flat_map(|y| (0..oracle.width).map(move |x| (x, y)))
                            .filter(|&(x, y)| {
                                assignment[oracle.index(x, y, t)] == oracle.pattern_state
                            })
                            .count()
                    })
                    .min()
                    .unwrap()
            })
            .min();
        let Some(expected_min) = expected_min else {
            continue;
        };

        let reduce = base.clone().with_reduce_max_population();
        let mut world = World::new(reduce).unwrap();
        let mut found_min = usize::MAX;
        while world.search(None) == Status::Solved {
            let min_pop = (0..world.config().period as i32)
                .map(|t| world.population(t))
                .min()
                .unwrap();
            found_min = found_min.min(min_pop);
        }
        assert_eq!(world.status(), Status::NoSolution);
        assert_eq!(
            found_min, expected_min,
            "reduce_max_population did not reach the minimum population for {base:?}"
        );
    }
}

/// A tiny deterministic xorshift generator for the randomized tests.
struct SmallRng(u64);

impl SmallRng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: u32) -> u32 {
        (self.next() % u64::from(n)) as u32
    }
}

fn free_cell_count(config: &Config) -> usize {
    let w = config.width as i32;
    let h = config.height as i32;
    let p = config.period as i32;
    let mut fixed = HashSet::new();
    if let Some(d) = config.diagonal_width {
        for t in 0..p {
            for y in 0..h {
                for x in 0..w {
                    if (x - y).abs() >= d as i32 {
                        fixed.insert((x, y, t));
                    }
                }
            }
        }
    }
    for known in &config.known_cells {
        fixed.insert((known.x as i32, known.y as i32, known.t as i32));
    }
    (w * h * p) as usize - fixed.len()
}

/// Generate a random small configuration for `rule_str`, or return `None`
/// when the generated configuration is invalid, conflicts with the implicit
/// background, or is too large for brute-force enumeration.
fn random_config(rng: &mut SmallRng, rule_str: &str, max_free: usize) -> Option<Config> {
    let rule = parse_rule_str(rule_str).ok()?;
    let states = rule.states as u32;
    let width = 1 + rng.below(3);
    let height = 1 + rng.below(3);
    let period = 1 + rng.below(2);

    let mut config = Config::new(rule_str, width, height, period);

    // Symmetry, transformation, and translation.
    config.symmetry = [
        Symmetry::C1,
        Symmetry::C2,
        Symmetry::C4,
        Symmetry::D2H,
        Symmetry::D2V,
        Symmetry::D2D,
        Symmetry::D2A,
        Symmetry::D4O,
        Symmetry::D4X,
        Symmetry::D8,
    ][rng.below(10) as usize];
    config.transformation = [
        Transformation::R0,
        Transformation::R1,
        Transformation::R2,
        Transformation::R3,
        Transformation::S0,
        Transformation::S1,
        Transformation::S2,
        Transformation::S3,
    ][rng.below(8) as usize];
    config.dx = rng.below(3) as i32 - 1;
    config.dy = rng.below(3) as i32 - 1;

    if rng.below(4) == 0 {
        config.diagonal_width = Some(1 + rng.below(width.max(height)));
    }

    // Known cells.
    if rng.below(2) == 0 {
        let count = rng.below(3);
        for _ in 0..count {
            let x = rng.below(width);
            let y = rng.below(height);
            let t = rng.below(period);
            let state = CellState::from_number(rng.below(states) as u8);
            config.known_cells.push(KnownCell::new(x, y, t, state));
        }
    }

    // Search order, new state, and experimental options.
    config.search_order = match rng.below(3) {
        0 => Some(SearchOrder::RowFirst),
        1 => Some(SearchOrder::ColumnFirst),
        2 => Some(SearchOrder::Diagonal),
        _ => None,
    };
    config.new_state = match rng.below(3) {
        0 => NewState::Dead,
        1 => NewState::Alive,
        _ => NewState::Random,
    };
    config.seed = Some(rng.next());
    config.random_probability = if rng.below(4) == 0 {
        Some([0, 20, 50, 80, 100][rng.below(5) as usize])
    } else {
        None
    };

    if rng.below(3) == 0 {
        config.phase_saving = rng.below(2) == 0;
        config.lookahead = rng.below(2) == 0;
        config.backjump = rng.below(2) == 0;
        config.nogood = rng.below(2) == 0;
        config.activity = rng.below(2) == 0;
    }
    if rng.below(4) == 0 {
        config.max_population = Some(1 + rng.below(width * height * period) as usize);
    }
    config.skip_subperiod = rng.below(3) != 0;
    config.skip_subsymmetry = rng.below(3) == 0;
    config.reverse_search_order = rng.below(4) == 0;
    config.disable_front = rng.below(4) == 0;

    if config.check().is_err() {
        return None;
    }
    if free_cell_count(&config) > max_free {
        return None;
    }
    // Skip configurations whose known cells conflict with the implicit
    // background or symmetry.
    if World::new(config.clone()).is_err() {
        return None;
    }
    Some(config)
}

fn random_oracle_test(rule_str: &str, max_free: usize, count: u32) {
    let mut rng = SmallRng(0x9e37_79b9_7f4a_7c15 ^ rule_str.len() as u64);
    let mut tested = 0;
    let mut attempts = 0;
    while tested < count && attempts < count * 200 {
        attempts += 1;
        if let Some(config) = random_config(&mut rng, rule_str, max_free) {
            assert_complete(&config);
            tested += 1;
        }
    }
    assert_eq!(
        tested, count,
        "too few valid configs generated for {rule_str}"
    );
}

#[test]
fn test_oracle_random_life() {
    random_oracle_test("B3/S23", 12, 25);
}

#[test]
fn test_oracle_random_int_and_hex() {
    random_oracle_test("B2a/S12", 12, 20);
    random_oracle_test("B2/S34H", 12, 20);
}

#[test]
fn test_oracle_random_b0() {
    random_oracle_test("B03/S23", 12, 20);
    random_oracle_test("B0/S8", 12, 20);
}

#[test]
fn test_oracle_random_generations() {
    random_oracle_test("B2/S/3", 7, 15);
    random_oracle_test("3457/357/5", 5, 12);
}

#[test]
#[ignore = "enumerates up to 2^16 assignments per configuration"]
fn test_oracle_large() {
    assert_complete(&Config::new("B3/S23", 4, 4, 1));
    assert_complete(&Config::new("B3/S23", 3, 3, 2));
    assert_complete(&Config::new("B3/S23", 2, 4, 2));
    assert_complete(&Config::new("B3/S23", 4, 3, 1).with_symmetry(Symmetry::D2H));
    assert_complete(&Config::new("B2/S34H", 4, 3, 1));
    assert_complete(&Config::new("B03/S23", 3, 3, 2));
}
