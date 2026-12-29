use crate::{
    error::ConfigError,
    rule::{CellState, INT_MAX_NEIGHBORHOOD_SIZE, MAX_NEIGHBORHOOD_SIZE},
};
use ca_rules2::{Neighborhood, Rule};
use ca_symmetry::{Symmetry, Transformation, TranslationCondition};
#[cfg(feature = "clap")]
use clap::{Args, ValueEnum};
#[cfg(feature = "documented")]
use documented::{Documented, DocumentedFields};
#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, str::FromStr};
use strum::{Display, EnumIter, EnumString, IntoEnumIterator};

/// Search order.
///
/// This is used to determine how we find the next unknown cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display, EnumIter, EnumString)]
#[cfg_attr(feature = "clap", derive(ValueEnum))]
#[cfg_attr(feature = "documented", derive(Documented, DocumentedFields))]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub enum SearchOrder {
    /// Search in row-major order.
    ///
    /// ```text
    /// 1 2 3
    /// 4 5 6
    /// 7 8 9
    /// ```
    #[cfg_attr(feature = "clap", value(name = "row", alias = "r"))]
    #[cfg_attr(feature = "serde", serde(rename = "row"))]
    #[strum(serialize = "row")]
    RowFirst,

    /// Search in column-major order.
    ///
    /// ```text
    /// 1 4 7
    /// 2 5 8
    /// 3 6 9
    /// ```
    #[cfg_attr(feature = "clap", value(name = "column", alias = "c"))]
    #[cfg_attr(feature = "serde", serde(rename = "column"))]
    #[strum(serialize = "column")]
    ColumnFirst,

    /// Search in diagonal order.
    ///
    /// ```text
    /// 1 3 6
    /// 2 5 8
    /// 4 7 9
    /// ```
    ///
    /// This is useful for finding diagonal spaceships.
    ///
    /// This requires the world to be square.
    #[cfg_attr(feature = "clap", value(name = "diagonal", alias = "d"))]
    #[cfg_attr(feature = "serde", serde(rename = "diagonal"))]
    #[strum(serialize = "diagonal")]
    Diagonal,
}

impl SearchOrder {
    /// An iterator over all possible search orders.
    #[inline]
    pub fn iter() -> impl Iterator<Item = Self> {
        <Self as IntoEnumIterator>::iter()
    }
}

/// How to guess the state of an unknown cell.
///
/// The default is [`Dead`](NewState::Dead).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Display, EnumIter, EnumString)]
#[cfg_attr(feature = "clap", derive(ValueEnum))]
#[cfg_attr(feature = "documented", derive(Documented, DocumentedFields))]
#[cfg_attr(
    feature = "serde",
    derive(Serialize, Deserialize),
    serde(rename_all = "lowercase")
)]
pub enum NewState {
    /// Guess that the cell is in the opposite of the background state.
    ///
    /// For a rule without `B0`, this is always [`Alive`](CellState::Alive).
    ///
    /// For a rule with `B0`, the background state depends on the generation.
    /// This chooses the state opposite to the background in the underlying
    /// two-state rule: [`Dead`](CellState::Dead) when the background state is
    /// [`Alive`](CellState::Alive), and [`Alive`](CellState::Alive) otherwise.
    #[cfg_attr(feature = "clap", value(alias = "a"))]
    Alive,

    /// Guess that the cell is in the background state.
    ///
    /// For a rule without `B0`, this is always [`Dead`](CellState::Dead).
    ///
    /// For a rule with `B0`, the background state depends on the generation:
    /// it alternates for an alternating background, and is
    /// [`Alive`](CellState::Alive) for a permanently alive background.
    #[default]
    #[cfg_attr(feature = "clap", value(alias = "d"))]
    Dead,

    /// Make a random guess.
    ///
    /// The probability of each state is 50% for a rule with 2 states.
    /// For a Generations rule, the probability of each state is `1 / num_states`.
    #[cfg_attr(feature = "clap", value(alias = "r"))]
    Random,
}

impl NewState {
    /// An iterator over all possible [`NewState`]s.
    #[inline]
    pub fn iter() -> impl Iterator<Item = Self> {
        <Self as IntoEnumIterator>::iter()
    }
}

/// A cell whose state is fixed before the search starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct KnownCell {
    /// The horizontal coordinate of the cell.
    pub x: u32,

    /// The vertical coordinate of the cell.
    pub y: u32,

    /// The generation of the cell.
    pub t: u32,

    /// The fixed state of the cell.
    pub state: CellState,
}

impl KnownCell {
    /// Create a known cell at the given coordinates.
    #[inline]
    pub const fn new(x: u32, y: u32, t: u32, state: CellState) -> Self {
        Self { x, y, t, state }
    }
}

/// The configuration of the world.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "clap", derive(Args))]
#[cfg_attr(feature = "documented", derive(Documented, DocumentedFields))]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct Config {
    /// The rule string of the cellular automaton.
    ///
    /// Currently, the program supports the following rules:
    ///
    /// - [Outer-totalistic Life-like rules](https://conwaylife.com/wiki/Life-like_cellular_automaton).
    ///   Moore, von Neumann, and hexagonal neighborhoods are supported.
    ///
    /// - [Higher-range outer-totalistic Life-like rules](https://conwaylife.com/wiki/Higher-range_outer-totalistic_cellular_automaton).
    ///   Currently, the program only supports Moore, von Neumann, cross, hash, and hexagonal
    ///   neighborhoods.
    ///   The size of the neighborhood must be at most 24.
    ///
    /// - [Isotropic non-totalistic rules](https://conwaylife.com/wiki/Isotropic_non-totalistic_rule).
    ///   Both the range-1 Moore neighborhood and the range-1 hexagonal neighborhood
    ///   (emulated on a square grid) are supported. Hexagonal isotropic non-totalistic
    ///   rules must be written with the class letters `o`, `m`, and `p`, so that they
    ///   are recognized as isotropic non-totalistic rules. Hexagonal rules written
    ///   without class letters are treated as (outer-)totalistic rules.
    ///
    /// - [Generations rules](https://conwaylife.com/wiki/Generations),
    ///   with at most 255 states. All the neighborhoods above are supported.
    ///
    /// Rules whose birth conditions contain `0` (`B0`) are supported, but
    /// the cells outside the search range are then assumed to follow a uniform
    /// periodic background instead of being dead. The period of the pattern
    /// must be a multiple of the background period.
    ///
    /// The default rule is [factorio (R3,C2,S2,B3,N+)](https://conwaylife.com/forums/viewtopic.php?f=11&t=6166).
    #[cfg_attr(feature = "clap", arg(short, long, default_value = "R3,C2,S2,B3,N+"))]
    pub rule_str: String,

    /// Width of the search world in cells.
    #[cfg_attr(feature = "clap", arg(default_value_t = 0))]
    pub width: u32,

    /// Height of the search world in cells.
    #[cfg_attr(feature = "clap", arg(default_value_t = 0))]
    pub height: u32,

    /// Number of generations in the repeating cycle.
    #[cfg_attr(feature = "clap", arg(default_value_t = 1))]
    pub period: u32,

    /// Horizontal translation of the world.
    ///
    /// The pattern is translated by `dx` cells to the left in each period.
    ///
    /// If the period is `p`, then the cell at position `(x, y)` on the `p`-th
    /// generation has the same state as the cell at position `(x + dx, y)`
    /// on the 0-th generation before the transformation is applied. See
    /// [`transformation`](Config::transformation) for the combined formula.
    #[cfg_attr(
        feature = "clap",
        arg(short = 'x', long, allow_negative_numbers = true, default_value_t = 0)
    )]
    #[cfg_attr(feature = "serde", serde(default))]
    pub dx: i32,

    /// Vertical translation of the world.
    ///
    /// The pattern is translated by `dy` cells upwards in each period.
    ///
    /// If the period is `p`, then the cell at position `(x, y)` on the `p`-th
    /// generation has the same state as the cell at position `(x, y + dy)`
    /// on the 0-th generation before the transformation is applied. See
    /// [`transformation`](Config::transformation) for the combined formula.
    #[cfg_attr(
        feature = "clap",
        arg(short = 'y', long, allow_negative_numbers = true, default_value_t = 0)
    )]
    #[cfg_attr(feature = "serde", serde(default))]
    pub dy: i32,

    /// Diagonal width of the world.
    ///
    /// If the diagonal width is `n`, then cells at positions `(x, y)`
    /// where `abs(x - y) >= n` are always in the background state.
    ///
    /// This is useful for finding diagonal spaceships.
    ///
    /// If this is not [`None`], then the world must be square.
    #[cfg_attr(feature = "clap", arg(short, long))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub diagonal_width: Option<u32>,

    /// Symmetry of the pattern.
    ///
    /// There are 10 possible symmetries, corresponding to the 10 subgroups of the
    /// [dihedral group _D_<sub>8</sub>](https://en.wikipedia.org/wiki/Dihedral_group).
    ///
    /// Some symmetries require the world to be square.
    /// Some require the world to have no diagonal width.
    /// Some require the world to have no translation.
    ///
    /// The notation is borrowed from the Oscar Cunningham's
    /// [Logic Life Search](https://github.com/OscarCunningham/logic-life-search).
    #[cfg_attr(feature = "clap", arg(short, long, value_enum, default_value = "C1"))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub symmetry: Symmetry,

    /// Transformation of the pattern.
    ///
    /// There are 8 possible transformations, corresponding to the 8 elements of the
    /// [dihedral group D8](https://en.wikipedia.org/wiki/Dihedral_group).
    ///
    /// At each period boundary, the cell at position `(x, y)` on the `p`-th
    /// generation has the same state as the cell at position
    /// `T(x + dx, y + dy)` on the 0-th generation, where `T` applies the
    /// transformation around the center of the world and `(dx, dy)` is the
    /// translation.
    ///
    /// Some transformations require the world to be square.
    /// Some require the world to have no diagonal width.
    /// Some require the world to have no translation.
    ///
    /// The notation is based on the notation used in group theory.
    #[cfg_attr(feature = "clap", arg(short, long, value_enum, default_value = "R0"))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub transformation: Transformation,

    /// Traversal order for unresolved cells.
    ///
    /// [`None`] means that the search order is chosen automatically.
    #[cfg_attr(feature = "clap", arg(short = 'o', long, value_enum))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub search_order: Option<SearchOrder>,

    /// Whether to reverse the spatial search order.
    ///
    /// Traversal of rows, columns, or diagonals starts from the far side
    /// instead of the near side. The generations of each cell are still
    /// searched in ascending order. The front optimization is independent of
    /// the traversal direction. The default is `false`.
    #[cfg_attr(feature = "clap", arg(long))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub reverse_search_order: bool,

    /// How to guess the state of an unknown cell.
    ///
    /// [`Dead`](NewState::Dead) guesses the background state of the cell's
    /// generation, and [`Alive`](NewState::Alive) guesses the opposite state.
    /// For rules without `B0`, these are always dead and alive respectively.
    ///
    /// The default is [`Dead`](NewState::Dead).
    #[cfg_attr(feature = "clap", arg(short, long, value_enum, default_value = "dead"))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub new_state: NewState,

    /// The percentage (`0` to `100`) chance of guessing non-background in random mode.
    ///
    /// Only applies when [`new_state`](Config::new_state) is [`Random`](NewState::Random).
    /// [`None`] (the default) guesses uniformly over states. Only two-state rules support
    /// setting this option.
    #[cfg_attr(feature = "clap", arg(long, value_name = "PERCENT"))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub random_probability: Option<u32>,

    /// Whether to guess each cell's last assigned state before `new_state`.
    ///
    /// Guesses, deductions, and known cells update the saved phase; lookahead
    /// probes do not. This SAT-inspired polarity heuristic is available for
    /// all supported rules. The default is `false`.
    #[cfg_attr(feature = "clap", arg(long, help_heading = "Experimental"))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub phase_saving: bool,

    /// Whether to probe both states before guessing a two-state cell.
    ///
    /// Each probe propagates a bounded number of assignments and is rolled
    /// back. A conflicting polarity is avoided; otherwise the polarity with
    /// more deductions is tried first. Lookahead changes polarity, not the
    /// branching cell, and is rejected for Generations rules. The default is
    /// `false`.
    #[cfg_attr(feature = "clap", arg(long, help_heading = "Experimental"))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub lookahead: bool,

    /// Whether to resume analyzed local conflicts by non-chronological backjumping.
    ///
    /// The shared 1-UIP-style analysis is also enabled by [`nogood`](Self::nogood),
    /// but this option alone controls backjumping. Learned clauses persist only
    /// when the nogood database is enabled. Only two-state rules are supported.
    /// The default is `false`.
    #[cfg_attr(feature = "clap", arg(long, help_heading = "Experimental"))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub backjump: bool,

    /// Whether to persist and propagate learned forbidden assignments.
    ///
    /// This enables conflict analysis without implying [`backjump`](Self::backjump).
    /// Entries use absolute cell indices and are valid only in the current
    /// world; save/load and world growth discard them. Only two-state rules
    /// are supported. The default is `false`.
    #[cfg_attr(feature = "clap", arg(long, help_heading = "Experimental"))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub nogood: bool,

    /// The maximum number of learned nogoods kept by the database.
    ///
    /// [`None`] chooses `max(2048, 4 * cells)`, including padding cells. At
    /// capacity, the worst half is evicted. Larger databases retain more
    /// patterns but cost more maintenance per assignment. This setting only
    /// applies when [`nogood`](Self::nogood) is enabled.
    #[cfg_attr(feature = "clap", arg(long, help_heading = "Experimental"))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub nogood_capacity: Option<usize>,

    /// Whether to branch on the most conflict-active cell in a small window.
    ///
    /// This VSIDS-inspired heuristic changes only the branching order; ties
    /// preserve the ordinary search chain. It is also available for
    /// Generations rules. The default is `false`.
    #[cfg_attr(feature = "clap", arg(long, help_heading = "Experimental"))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub activity: bool,

    /// Random seed for guessing the state of an unknown cell.
    ///
    /// This is only used when [`new_state`](Config::new_state) is [`Random`](NewState::Random).
    ///
    /// If this is [`None`], then the seed is randomly generated.
    #[cfg_attr(feature = "clap", arg(long))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub seed: Option<u64>,

    /// Cells whose states are fixed before the search starts.
    ///
    /// Coordinates are absolute positions in the search world.
    /// All known cells must lie inside the current world bounds.
    ///
    /// Repeated coordinates with the same state are deduplicated during validation.
    /// Repeated coordinates with different states are rejected.
    #[cfg_attr(feature = "clap", arg(skip))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub known_cells: Vec<KnownCell>,

    /// Whether to skip patterns whose fundamental period is smaller than the given period.
    ///
    /// A pattern with a smaller period is valid, but it is usually an
    /// unwanted duplicate of a pattern searched for with a larger period.
    /// The default is `true`.
    #[cfg_attr(
        feature = "clap",
        arg(long, action = clap::ArgAction::Set, value_name = "BOOL", default_value_t = true)
    )]
    #[cfg_attr(feature = "serde", serde(default = "default_skip_subperiod"))]
    pub skip_subperiod: bool,

    /// Whether to skip patterns whose symmetry group properly contains the configured symmetry.
    ///
    /// For example, with symmetry [`C1`](Symmetry::C1) this skips patterns
    /// that are invariant under a rotation or reflection. The default is
    /// `false`.
    #[cfg_attr(
        feature = "clap",
        arg(long, action = clap::ArgAction::Set, value_name = "BOOL", default_value_t = false)
    )]
    #[cfg_attr(feature = "serde", serde(default))]
    pub skip_subsymmetry: bool,

    /// Whether to disable the non-empty front optimization.
    ///
    /// When `true`, front pruning is disabled so all-background patterns and
    /// translations can be found. Useful for differential testing. The
    /// default is `false`.
    #[cfg_attr(
        feature = "clap",
        arg(long, action = clap::ArgAction::Set, value_name = "BOOL", default_value_t = false)
    )]
    #[cfg_attr(feature = "serde", serde(default))]
    pub disable_front: bool,

    /// Upper bound of the population of the pattern.
    ///
    /// If the period is greater than 1, then this is the upper bound of the minimum population
    /// among all the generations.
    ///
    /// If this is [`None`], then the population is not bounded.
    #[cfg_attr(feature = "clap", arg(short, long))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub max_population: Option<usize>,

    /// Whether to reduce the upper bound of the population when a solution is found.
    ///
    /// If this is `true`, when a solution with population `p` is found, then
    /// [`max_population`](Config::max_population) will be set to `p - 1`.
    ///
    /// This is useful for finding the smallest possible pattern.
    #[cfg_attr(feature = "clap", arg(long))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub reduce_max_population: bool,
}

impl Default for Config {
    /// Create the default search configuration used by the apps.
    fn default() -> Self {
        Self::new("R3,C2,S2,B3,N+", 16, 16, 1)
    }
}

impl Config {
    /// Create a new configuration.
    #[inline]
    pub fn new(rule_str: &str, width: u32, height: u32, period: u32) -> Self {
        Self {
            rule_str: rule_str.to_string(),
            width,
            height,
            period,
            dx: 0,
            dy: 0,
            diagonal_width: None,
            symmetry: Symmetry::C1,
            transformation: Transformation::R0,
            search_order: None,
            reverse_search_order: false,
            new_state: NewState::Dead,
            random_probability: None,
            phase_saving: false,
            lookahead: false,
            backjump: false,
            nogood: false,
            nogood_capacity: None,
            activity: false,
            seed: None,
            known_cells: Vec::new(),
            skip_subperiod: true,
            skip_subsymmetry: false,
            disable_front: false,
            max_population: None,
            reduce_max_population: false,
        }
    }

    /// Set horizontal and vertical translations.
    ///
    /// See [`dx`](Config::dx) and [`dy`](Config::dy) for more details.
    #[inline]
    #[must_use]
    pub const fn with_translations(mut self, dx: i32, dy: i32) -> Self {
        self.dx = dx;
        self.dy = dy;
        self
    }

    /// Set the diagonal width.
    ///
    /// See [`diagonal_width`](Config::diagonal_width) for more details.
    #[inline]
    #[must_use]
    pub const fn with_diagonal_width(mut self, diagonal_width: u32) -> Self {
        self.diagonal_width = Some(diagonal_width);
        self
    }

    /// Set the symmetry.
    ///
    /// See [`symmetry`](Config::symmetry) for more details.
    #[inline]
    #[must_use]
    pub const fn with_symmetry(mut self, symmetry: Symmetry) -> Self {
        self.symmetry = symmetry;
        self
    }

    /// Set the transformation.
    ///
    /// See [`transformation`](Config::transformation) for more details.
    #[inline]
    #[must_use]
    pub const fn with_transformation(mut self, transformation: Transformation) -> Self {
        self.transformation = transformation;
        self
    }

    /// Set the search order.
    ///
    /// See [`search_order`](Config::search_order) for more details.
    #[inline]
    #[must_use]
    pub const fn with_search_order(mut self, search_order: SearchOrder) -> Self {
        self.search_order = Some(search_order);
        self
    }

    /// Set whether to reverse the search order.
    ///
    /// See [`reverse_search_order`](Config::reverse_search_order) for more details.
    #[inline]
    #[must_use]
    pub const fn with_reverse_search_order(mut self) -> Self {
        self.reverse_search_order = true;
        self
    }

    /// Set how to guess the state of an unknown cell.
    ///
    /// See [`new_state`](Config::new_state) for more details.
    #[inline]
    #[must_use]
    pub const fn with_new_state(mut self, new_state: NewState) -> Self {
        self.new_state = new_state;
        self
    }

    /// Set the percentage chance of guessing the non-background state in random mode.
    ///
    /// See [`random_probability`](Config::random_probability) for more details.
    #[inline]
    #[must_use]
    pub const fn with_random_probability(mut self, percent: u32) -> Self {
        self.random_probability = Some(percent);
        self
    }

    /// Enable remembering the last state of each cell and guessing it first.
    ///
    /// See [`phase_saving`](Config::phase_saving) for more details.
    #[inline]
    #[must_use]
    pub const fn with_phase_saving(mut self) -> Self {
        self.phase_saving = true;
        self
    }

    /// Enable probing the states of an unknown cell before guessing it.
    ///
    /// See [`lookahead`](Config::lookahead) for more details.
    #[inline]
    #[must_use]
    pub const fn with_lookahead(mut self) -> Self {
        self.lookahead = true;
        self
    }

    /// Enable the CDCL-style conflict analysis with non-chronological
    /// backtracking.
    ///
    /// See [`backjump`](Config::backjump) for more details.
    #[inline]
    #[must_use]
    pub const fn with_backjump(mut self) -> Self {
        self.backjump = true;
        self
    }

    /// Enable the persistent nogood database.
    ///
    /// The search resumes chronologically unless
    /// [`backjump`](Config::backjump) is enabled as well.
    ///
    /// See [`nogood`](Config::nogood) for more details.
    #[inline]
    #[must_use]
    pub const fn with_nogood(mut self) -> Self {
        self.nogood = true;
        self
    }

    /// Set the capacity of the nogood database explicitly.
    ///
    /// See [`nogood_capacity`](Config::nogood_capacity) for more details.
    #[inline]
    #[must_use]
    pub const fn with_nogood_capacity(mut self, capacity: usize) -> Self {
        self.nogood_capacity = Some(capacity);
        self
    }

    /// Enable choosing the next cell to guess by its conflict activity.
    ///
    /// See [`activity`](Config::activity) for more details.
    #[inline]
    #[must_use]
    pub const fn with_activity(mut self) -> Self {
        self.activity = true;
        self
    }

    /// Set the random seed for guessing the state of an unknown cell.
    ///
    /// See [`seed`](Config::seed) for more details.
    #[inline]
    #[must_use]
    pub const fn with_seed(mut self, seed: u64) -> Self {
        self.seed = Some(seed);
        self
    }

    /// Add a known cell to the configuration.
    #[inline]
    #[must_use]
    pub fn with_known_cell(mut self, known_cell: KnownCell) -> Self {
        self.known_cells.push(known_cell);
        self
    }

    /// Add multiple known cells to the configuration.
    #[inline]
    #[must_use]
    pub fn with_known_cells<I>(mut self, known_cells: I) -> Self
    where
        I: IntoIterator<Item = KnownCell>,
    {
        self.known_cells.extend(known_cells);
        self
    }

    /// Set whether to skip patterns with a smaller fundamental period.
    ///
    /// See [`skip_subperiod`](Config::skip_subperiod) for more details.
    #[inline]
    #[must_use]
    pub const fn with_skip_subperiod(mut self, skip_subperiod: bool) -> Self {
        self.skip_subperiod = skip_subperiod;
        self
    }

    /// Set whether to skip patterns with a larger symmetry group than the configured symmetry.
    ///
    /// See [`skip_subsymmetry`](Config::skip_subsymmetry) for more details.
    #[inline]
    #[must_use]
    pub const fn with_skip_subsymmetry(mut self, skip_subsymmetry: bool) -> Self {
        self.skip_subsymmetry = skip_subsymmetry;
        self
    }

    /// Set whether to disable the non-empty front optimization.
    ///
    /// See [`disable_front`](Config::disable_front) for more details.
    #[inline]
    #[must_use]
    pub const fn with_disable_front(mut self, disable_front: bool) -> Self {
        self.disable_front = disable_front;
        self
    }

    /// Set the upper bound of the population of the pattern.
    ///
    /// See [`max_population`](Config::max_population) for more details.
    #[inline]
    #[must_use]
    pub const fn with_max_population(mut self, max_population: usize) -> Self {
        self.max_population = Some(max_population);
        self
    }

    /// Enable reducing the upper bound of the population when a solution is found.
    ///
    /// See [`reduce_max_population`](Config::reduce_max_population) for more details.
    #[inline]
    #[must_use]
    pub const fn with_reduce_max_population(mut self) -> Self {
        self.reduce_max_population = true;
        self
    }

    /// Whether the configuration requires the world to be square.
    #[inline]
    pub const fn requires_square(&self) -> bool {
        self.symmetry.requires_square()
            || self.transformation.requires_square()
            || self.diagonal_width.is_some()
            || matches!(self.search_order, Some(SearchOrder::Diagonal))
    }

    /// Whether the symmetry or the transformation requires the world to have no diagonal width.
    #[inline]
    pub const fn requires_no_diagonal_width(&self) -> bool {
        self.symmetry.requires_no_diagonal_width()
            || self.transformation.requires_no_diagonal_width()
    }

    /// The condition that a translation must satisfy to be compatible with the symmetry and
    /// transformation.
    ///
    /// For example, a reflection symmetry may require zero horizontal translation while a glide
    /// transformation may require equal horizontal and vertical translations. The combined
    /// condition satisfies both.
    #[inline]
    pub const fn translation_condition(&self) -> TranslationCondition {
        self.symmetry
            .translation_condition()
            .and(self.transformation.translation_condition())
    }

    /// Whether the translation is compatible with the symmetry and transformation.
    #[inline]
    pub const fn translation_is_valid(&self) -> bool {
        self.translation_condition().is_valid(self.dx, self.dy)
    }

    /// Whether the conflict analysis machinery is enabled.
    ///
    /// The machinery is used by [`backjump`](Config::backjump) for the
    /// non-chronological resumption and by [`nogood`](Config::nogood) for
    /// the exact-position learning. The two options are independent: with
    /// only `nogood`, the analyzed conflicts are learned into the database
    /// and the search resumes chronologically.
    #[inline]
    pub(crate) const fn analysis_enabled(&self) -> bool {
        self.backjump || self.nogood
    }

    /// Whether every experimental search option is disabled.
    ///
    /// The search uses this to instantiate a propagation and backtracking path
    /// without heuristic hooks. Capacity settings do not enable their
    /// respective features by themselves.
    #[inline]
    pub(crate) const fn is_plain(&self) -> bool {
        !(self.phase_saving || self.lookahead || self.backjump || self.nogood || self.activity)
    }

    /// Try to parse the rule string, and check whether the rule is supported.
    ///
    /// Currently, the program supports the following rules:
    /// - [Outer-totalistic Life-like rules](https://conwaylife.com/wiki/Life-like_cellular_automaton).
    ///   Moore, von Neumann, and hexagonal neighborhoods are supported.
    /// - [Higher-range outer-totalistic Life-like rules](https://conwaylife.com/wiki/Higher-range_outer-totalistic_cellular_automaton).
    ///   Currently, the program only supports Moore, von Neumann, cross, hash, and hexagonal
    ///   neighborhoods.
    ///   The size of the neighborhood must be at most 24.
    /// - [Isotropic non-totalistic rules](https://conwaylife.com/wiki/Isotropic_non-totalistic_rule).
    ///   Both the range-1 Moore neighborhood and the range-1 hexagonal neighborhood
    ///   (emulated on a square grid) are supported.
    /// - [Non-isotropic rules](https://conwaylife.com/wiki/Non-isotropic_rule),
    ///   in the form of [MAP strings](https://conwaylife.com/wiki/MAP_string).
    ///   The range-1 Moore, von Neumann, and hexagonal neighborhoods are supported.
    /// - [Generations rules](https://conwaylife.com/wiki/Generations),
    ///   with at most 255 states. All the neighborhoods above are supported.
    ///
    /// Rules whose birth conditions contain `0` (`B0`) are supported, but
    /// the cells outside the search range are then assumed to follow a uniform
    /// periodic background instead of being dead. The period of the pattern
    /// must be a multiple of the background period.
    #[inline]
    pub fn parse_rule(&self) -> Result<Rule, ConfigError> {
        let rule = Rule::from_str(&self.rule_str).map_err(|_| ConfigError::InvalidRule)?;

        if rule.states > 255 {
            return Err(ConfigError::UnsupportedRule);
        }

        match &rule.neighborhood {
            Neighborhood::Totalistic(_, _) if rule.neighborhood_size() <= MAX_NEIGHBORHOOD_SIZE => {
            }
            Neighborhood::Nontotalistic(_, _)
                if rule.neighborhood_size() <= INT_MAX_NEIGHBORHOOD_SIZE => {}
            _ => return Err(ConfigError::UnsupportedRule),
        }

        Ok(rule)
    }

    /// Check whether the configuration is valid,
    /// find a search order if it is not specified,
    /// and remove duplicate known cells.
    pub fn check(&mut self) -> Result<(), ConfigError> {
        let rule = self.parse_rule()?;
        check_rule_symmetry(&rule, self.symmetry, self.transformation)?;

        // The nogood database builds on the conflict analysis machinery, so
        // it is restricted to the same rules. It does not enable backjumping:
        // the non-chronological resumption is selected by `backjump` alone.
        if self.nogood && rule.states > 2 {
            return Err(ConfigError::NogoodUnsupported);
        }

        if self.nogood_capacity == Some(0) {
            return Err(ConfigError::InvalidNogoodCapacity);
        }

        // Backjumping only applies to rules with 2 states: the Generations
        // rules branch over the dying states, and the implication graph of a
        // deduction is asymmetric there (see `check_generations_implied`).
        if self.backjump && rule.states > 2 {
            return Err(ConfigError::BackjumpUnsupported);
        }

        // Lookahead only applies to rules with 2 states: it probes the two
        // possible states of a cell, which has no analogue for the dying
        // states of a Generations rule.
        if self.lookahead && rule.states > 2 {
            return Err(ConfigError::LookaheadUnsupported);
        }

        if self.random_probability.is_some_and(|p| p > 100) {
            return Err(ConfigError::InvalidRandomProbability);
        }

        // Random probability biases between background and non-background,
        // which has no direct analogue for the dying states of a Generations rule.
        if self.random_probability.is_some() && rule.states > 2 {
            return Err(ConfigError::RandomProbabilityUnsupported);
        }

        // For a B0 rule, the cells outside the search range are assumed to
        // follow a uniform background of period `background_period`. The
        // period of the searched pattern must be a multiple of it, otherwise
        // the pattern cannot be embedded in an infinite periodic universe.
        let background_period =
            if rule.contains_b0() && !rule.survival.contains(&rule.neighborhood.max_condition()) {
                rule.states as u32
            } else {
                1
            };
        if !self.period.is_multiple_of(background_period) {
            return Err(ConfigError::InvalidPeriod(background_period));
        }

        if self.width == 0
            || self.height == 0
            || self.period == 0
            || self.diagonal_width.is_some_and(|d| d == 0)
        {
            return Err(ConfigError::InvalidSize);
        }

        if self.max_population.is_some_and(|p| p == 0) {
            return Err(ConfigError::InvalidMaxPopulation);
        }

        let mut known_cells = BTreeMap::new();
        for known_cell in &self.known_cells {
            if known_cell.x >= self.width
                || known_cell.y >= self.height
                || known_cell.t >= self.period
                || known_cell.state.number() as u64 >= rule.states
            {
                return Err(ConfigError::InvalidKnownCell);
            }

            match known_cells.insert((known_cell.x, known_cell.y, known_cell.t), known_cell.state) {
                Some(state) if state != known_cell.state => {
                    return Err(ConfigError::ConflictingKnownCells);
                }
                _ => {}
            }
        }

        self.known_cells = known_cells
            .into_iter()
            .map(|((x, y, t), state)| KnownCell::new(x, y, t, state))
            .collect();

        if self.width != self.height && self.requires_square() {
            return Err(ConfigError::NotSquare);
        }

        if self.diagonal_width.is_some() && self.requires_no_diagonal_width() {
            return Err(ConfigError::HasDiagonalWidth);
        }

        if !self.translation_is_valid() {
            return Err(ConfigError::InvalidTranslation);
        }

        // If the search order is not specified, determine it automatically.
        if self.search_order.is_none() {
            // If the world is symmetric with respect to horizontal reflection,
            // we only need to search the left half of the world.
            let width = if self.transformation == Transformation::S2
                || Transformation::S2.is_element_of(self.symmetry)
            {
                self.width.div_ceil(2)
            } else {
                self.width
            };

            // If the world is symmetric with respect to vertical reflection,
            // we only need to search the upper half of the world.
            let height = if self.transformation == Transformation::S0
                || Transformation::S0.is_element_of(self.symmetry)
            {
                self.height.div_ceil(2)
            } else {
                self.height
            };

            // If the world is symmetric with respect to diagonal reflection,
            // we only need to search the lower triangle of the world.
            let diagonal_width = if self.transformation == Transformation::S1
                || Transformation::S1.is_element_of(self.symmetry)
            {
                self.diagonal_width.or(Some(self.width))
            } else {
                self.diagonal_width.map(|d| 2 * d + 1)
            };

            // The shortest edge should be searched first.
            let search_order = if diagonal_width.is_some_and(|d| d <= width && d <= height) {
                SearchOrder::Diagonal
            } else if width < height {
                SearchOrder::RowFirst
            } else if width > height {
                SearchOrder::ColumnFirst
            } else {
                // If the world is square, check the translations.
                if self.dx.abs() < self.dy.abs() {
                    SearchOrder::RowFirst
                } else {
                    SearchOrder::ColumnFirst
                }
            };

            self.search_order = Some(search_order);
        }

        Ok(())
    }
}

/// Default value of [`Config::skip_subperiod`] for old save files.
#[cfg(feature = "serde")]
const fn default_skip_subperiod() -> bool {
    true
}

/// Check that the symmetry and the transformation are compatible with the rule.
///
/// The symmetry and the transformation must be subgroups (elements) of the symmetry
/// group of the rule. Otherwise, the search may find patterns that do not actually
/// satisfy the rule.
fn check_rule_symmetry(
    rule: &Rule,
    symmetry: Symmetry,
    transformation: Transformation,
) -> Result<(), ConfigError> {
    let rule_symmetry = rule.symmetry_elements();

    if !rule_symmetry.contains(&transformation) {
        return Err(ConfigError::TransformationIncompatibleWithRule);
    }

    if !symmetry
        .transformations()
        .all(|t| rule_symmetry.contains(&t))
    {
        return Err(ConfigError::SymmetryIncompatibleWithRule);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ca_rules2::NeighborhoodType;

    #[test]
    fn test_parse_rule_accepts_supported_rules() {
        assert!(Config::new("B3/S23", 3, 3, 1).parse_rule().is_ok());
        assert!(Config::new("R3,C2,S2,B3,N+", 5, 5, 1).parse_rule().is_ok());
        assert!(Config::new("B2a/S12", 3, 3, 1).parse_rule().is_ok());
        assert!(Config::new("B2o/S12oH", 3, 3, 1).parse_rule().is_ok());
        assert!(Config::new("B2/S34H", 3, 2, 2).parse_rule().is_ok());
        assert!(Config::new("B245/S3H", 3, 3, 1).parse_rule().is_ok());
        assert!(Config::new("MAPHmlphg", 3, 3, 1).parse_rule().is_ok());
        assert!(
            Config::new("MAPFgFoF2gXgH5oF4B+gH4A6A", 3, 3, 1)
                .parse_rule()
                .is_ok()
        );
        assert!(Config::new("MAPARYXfhZofugWaH7oaIDogBZofuhogOiAaIDogIAAgAAWaH7oaIDogGiA6ICAAIAAaIDogIAAgACAAIAAAAAAAA", 3, 3, 1).parse_rule().is_ok());
        assert!(Config::new("3457/357/5", 3, 3, 1).parse_rule().is_ok());
        assert!(Config::new("B2a/S12/3", 3, 3, 1).parse_rule().is_ok());
        assert!(Config::new("B2/S/3", 3, 3, 1).parse_rule().is_ok());
        assert!(Config::new("B03/S23", 3, 3, 1).parse_rule().is_ok());
        assert!(Config::new("B0/S8", 3, 3, 1).parse_rule().is_ok());
        assert!(Config::new("B0/S23/3", 3, 3, 1).parse_rule().is_ok());
        assert!(Config::new("MAP/////w==", 3, 3, 1).parse_rule().is_ok());
    }

    #[test]
    fn test_parse_rule_rejects_invalid_rule_strings() {
        assert!(matches!(
            Config::new("not a rule", 3, 3, 1).parse_rule(),
            Err(ConfigError::InvalidRule)
        ));
    }

    #[test]
    fn test_parse_rule_rejects_unsupported_rules() {
        for rule in ["B2/S/300", "R3,C2,S2,B3", "B2a/S12/256"] {
            assert!(matches!(
                Config::new(rule, 3, 3, 1).parse_rule(),
                Err(ConfigError::UnsupportedRule)
            ));
        }
    }

    #[test]
    fn test_check_rejects_invalid_period_for_b0_rules() {
        // The period of a B0 rule must be a multiple of the background period:
        // 2 for a 2-state rule, and the number of states for a Generations rule.
        assert!(matches!(
            Config::new("B026/S1", 3, 3, 3).check(),
            Err(ConfigError::InvalidPeriod(2))
        ));
        assert!(matches!(
            Config::new("B0/S23/3", 3, 3, 4).check(),
            Err(ConfigError::InvalidPeriod(3))
        ));
        assert!(matches!(
            Config::new("B026/S1", 3, 3, 1).check(),
            Err(ConfigError::InvalidPeriod(2))
        ));

        // Even periods and periods divisible by the number of states are fine.
        assert!(Config::new("B026/S1", 3, 3, 4).check().is_ok());
        assert!(Config::new("B0/S23/3", 3, 3, 3).check().is_ok());

        // A B0S8 rule has a background of period 1, so any period is fine.
        assert!(Config::new("B0/S8", 3, 3, 3).check().is_ok());
        assert!(Config::new("B3678/S34678", 3, 3, 5).check().is_ok());
    }

    #[test]
    fn test_check_rejects_known_cell_states_out_of_range() {
        assert!(matches!(
            Config::new("B3/S23", 3, 3, 1)
                .with_known_cell(KnownCell::new(0, 0, 0, CellState::Dying(2)))
                .check(),
            Err(ConfigError::InvalidKnownCell)
        ));

        assert!(matches!(
            Config::new("3457/357/5", 3, 3, 1)
                .with_known_cell(KnownCell::new(0, 0, 0, CellState::Dying(5)))
                .check(),
            Err(ConfigError::InvalidKnownCell)
        ));

        assert!(
            Config::new("3457/357/5", 3, 3, 1)
                .with_known_cell(KnownCell::new(0, 0, 0, CellState::Dying(4)))
                .check()
                .is_ok()
        );
    }

    #[test]
    fn test_check_rule_symmetry() {
        // A rule that is invariant under all 8 transformations.
        let life = Rule {
            states: 2,
            neighborhood: Neighborhood::Totalistic(NeighborhoodType::Moore, 1),
            birth: vec![3],
            survival: vec![2, 3],
        };
        assert!(check_rule_symmetry(&life, Symmetry::D8, Transformation::R1).is_ok());
        assert!(check_rule_symmetry(&life, Symmetry::C1, Transformation::R0).is_ok());

        // A rule that is invariant only under the identity and the diagonal reflection.
        let only_nw = Rule {
            states: 2,
            neighborhood: Neighborhood::Nontotalistic(NeighborhoodType::Moore, 1),
            birth: vec![1],
            survival: Vec::new(),
        };
        assert!(check_rule_symmetry(&only_nw, Symmetry::D2D, Transformation::S1).is_ok());
        assert!(matches!(
            check_rule_symmetry(&only_nw, Symmetry::D2H, Transformation::R0),
            Err(ConfigError::SymmetryIncompatibleWithRule)
        ));
        assert!(matches!(
            check_rule_symmetry(&only_nw, Symmetry::C1, Transformation::S0),
            Err(ConfigError::TransformationIncompatibleWithRule)
        ));
    }

    #[test]
    fn test_nogood_does_not_enable_backjump() {
        let mut config = Config::new("B3/S23", 3, 3, 1).with_nogood();
        config.check().unwrap();
        assert!(config.nogood);
        assert!(!config.backjump);

        // Backjumping remains an independent option.
        let mut config = Config::new("B3/S23", 3, 3, 1).with_nogood().with_backjump();
        config.check().unwrap();
        assert!(config.backjump);
    }

    #[test]
    fn test_check_validates_random_probability() {
        for pct in [0, 50, 100] {
            let mut config = Config::new("B3/S23", 3, 3, 1)
                .with_new_state(NewState::Random)
                .with_random_probability(pct);
            assert!(config.check().is_ok());
            assert_eq!(config.random_probability, Some(pct));
        }

        let mut unset = Config::new("B3/S23", 3, 3, 1).with_new_state(NewState::Random);
        assert!(unset.check().is_ok());
        assert_eq!(unset.random_probability, None);

        // The range is checked even when new_state is not Random, since setting
        // random_probability always requires a two-state rule.
        for pct in [101, 1000] {
            let mut config = Config::new("B3/S23", 3, 3, 1).with_random_probability(pct);
            assert!(matches!(
                config.check(),
                Err(ConfigError::InvalidRandomProbability)
            ));
        }

        // Generations rules accept None (uniform random) but reject Some(_).
        let mut generations_unset =
            Config::new("3457/357/5", 3, 3, 1).with_new_state(NewState::Random);
        assert!(generations_unset.check().is_ok());
        let mut generations_set = Config::new("3457/357/5", 3, 3, 1)
            .with_new_state(NewState::Random)
            .with_random_probability(50);
        assert!(matches!(
            generations_set.check(),
            Err(ConfigError::RandomProbabilityUnsupported)
        ));
    }

    #[test]
    fn test_check_rejects_invalid_configurations() {
        assert!(matches!(
            Config::new("B3/S23", 0, 3, 1).check(),
            Err(ConfigError::InvalidSize)
        ));

        assert!(matches!(
            Config::new("B3/S23", 3, 3, 1)
                .with_max_population(0)
                .check(),
            Err(ConfigError::InvalidMaxPopulation)
        ));

        assert!(matches!(
            Config::new("B3/S23", 3, 3, 1)
                .with_nogood()
                .with_nogood_capacity(0)
                .check(),
            Err(ConfigError::InvalidNogoodCapacity)
        ));

        assert!(matches!(
            Config::new("B3/S23", 3, 4, 1)
                .with_search_order(SearchOrder::Diagonal)
                .check(),
            Err(ConfigError::NotSquare)
        ));

        assert!(matches!(
            Config::new("B3/S23", 4, 4, 1)
                .with_diagonal_width(2)
                .with_symmetry(Symmetry::D2H)
                .check(),
            Err(ConfigError::HasDiagonalWidth)
        ));

        assert!(matches!(
            Config::new("B3/S23", 4, 4, 1)
                .with_translations(1, 0)
                .with_symmetry(Symmetry::D2H)
                .check(),
            Err(ConfigError::InvalidTranslation)
        ));

        assert!(matches!(
            Config::new("B3/S23", 4, 4, 1)
                .with_known_cell(KnownCell::new(4, 0, 0, CellState::Alive))
                .check(),
            Err(ConfigError::InvalidKnownCell)
        ));

        assert!(matches!(
            Config::new("B3/S23", 4, 4, 1)
                .with_known_cells([
                    KnownCell::new(1, 1, 0, CellState::Alive),
                    KnownCell::new(1, 1, 0, CellState::Dead),
                ])
                .check(),
            Err(ConfigError::ConflictingKnownCells)
        ));
    }

    #[test]
    fn test_check_validates_translation_for_transformation() {
        // Rotations require zero translation.
        for transformation in [Transformation::R1, Transformation::R2, Transformation::R3] {
            assert!(matches!(
                Config::new("B3/S23", 4, 4, 1)
                    .with_transformation(transformation)
                    .with_translations(1, 0)
                    .check(),
                Err(ConfigError::InvalidTranslation)
            ));
            assert!(matches!(
                Config::new("B3/S23", 4, 4, 1)
                    .with_transformation(transformation)
                    .with_translations(0, 0)
                    .check(),
                Ok(())
            ));
        }

        // Reflections allow translation along the mirror axis (glide reflection).
        for (transformation, dx, dy) in [
            (Transformation::S0, 2, 0),
            (Transformation::S1, 2, 2),
            (Transformation::S2, 0, 2),
            (Transformation::S3, 2, -2),
        ] {
            assert!(matches!(
                Config::new("B3/S23", 4, 4, 1)
                    .with_transformation(transformation)
                    .with_translations(dx, dy)
                    .check(),
                Ok(())
            ));
        }

        // Translation perpendicular to the mirror axis is rejected.
        for (transformation, dx, dy) in [
            (Transformation::S0, 0, 1),
            (Transformation::S1, 1, 0),
            (Transformation::S2, 1, 0),
            (Transformation::S3, 1, 1),
        ] {
            assert!(matches!(
                Config::new("B3/S23", 4, 4, 1)
                    .with_transformation(transformation)
                    .with_translations(dx, dy)
                    .check(),
                Err(ConfigError::InvalidTranslation)
            ));
        }

        // The combined condition must satisfy both symmetry and transformation.
        assert!(matches!(
            Config::new("B3/S23", 4, 4, 1)
                .with_symmetry(Symmetry::D2H)
                .with_transformation(Transformation::S0)
                .with_translations(0, 1)
                .check(),
            Err(ConfigError::InvalidTranslation)
        ));
        assert!(matches!(
            Config::new("B3/S23", 4, 4, 1)
                .with_symmetry(Symmetry::D2H)
                .with_transformation(Transformation::S0)
                .with_translations(1, 0)
                .check(),
            Err(ConfigError::InvalidTranslation)
        ));
        assert!(matches!(
            Config::new("B3/S23", 4, 4, 1)
                .with_symmetry(Symmetry::D2H)
                .with_transformation(Transformation::S0)
                .with_translations(0, 0)
                .check(),
            Ok(())
        ));
    }

    #[test]
    fn test_check_chooses_automatic_search_order() {
        let mut row_first = Config::new("B3/S23", 2, 5, 1);
        row_first.check().unwrap();
        assert_eq!(row_first.search_order, Some(SearchOrder::RowFirst));

        let mut column_first = Config::new("B3/S23", 5, 2, 1);
        column_first.check().unwrap();
        assert_eq!(column_first.search_order, Some(SearchOrder::ColumnFirst));

        let mut diagonal = Config::new("B3/S23", 5, 5, 1)
            .with_diagonal_width(3)
            .with_transformation(Transformation::S1);
        diagonal.check().unwrap();
        assert_eq!(diagonal.search_order, Some(SearchOrder::Diagonal));
    }

    #[test]
    fn test_check_preserves_explicit_search_order() {
        let mut config = Config::new("B3/S23", 2, 5, 1).with_search_order(SearchOrder::ColumnFirst);
        config.check().unwrap();
        assert_eq!(config.search_order, Some(SearchOrder::ColumnFirst));
    }

    #[test]
    fn test_check_deduplicates_identical_known_cells() {
        let mut config = Config::new("B3/S23", 3, 3, 1).with_known_cells([
            KnownCell::new(1, 1, 0, CellState::Alive),
            KnownCell::new(1, 1, 0, CellState::Alive),
        ]);

        config.check().unwrap();

        assert_eq!(
            config.known_cells,
            vec![KnownCell::new(1, 1, 0, CellState::Alive)]
        );
    }
}
