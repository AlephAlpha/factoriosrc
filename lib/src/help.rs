#[cfg(feature = "documented")]
use crate::Config;
use crate::{NewState, SearchOrder, Status};
#[cfg(feature = "documented")]
use documented::DocumentedFields;

/// Shared help keys for [`Config`] fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConfigHelpField {
    /// The rule string field.
    RuleString,
    /// The width field.
    Width,
    /// The height field.
    Height,
    /// The period field.
    Period,
    /// The horizontal translation field.
    Dx,
    /// The vertical translation field.
    Dy,
    /// The diagonal width field.
    DiagonalWidth,
    /// The symmetry field.
    Symmetry,
    /// The transformation field.
    Transformation,
    /// The search-order field.
    SearchOrder,
    /// The reverse-search-order field.
    ReverseSearchOrder,
    /// The new-state field.
    NewState,
    /// The random-probability field.
    RandomProbability,
    /// The phase-saving field.
    PhaseSaving,
    /// The lookahead field.
    Lookahead,
    /// The backjump field.
    Backjump,
    /// The nogood field.
    Nogood,
    /// The nogood-capacity field.
    NogoodCapacity,
    /// The activity field.
    Activity,
    /// The random-seed field.
    Seed,
    /// The known-cells field.
    KnownCells,
    /// The max-population field.
    MaxPopulation,
    /// The reduce-max-population field.
    ReduceMaxPopulation,
    /// The skip-subperiod field.
    SkipSubperiod,
    /// The skip-subsymmetry field.
    SkipSubsymmetry,
    /// The disable-front field.
    DisableFront,
}

impl ConfigHelpField {
    /// Iterate over all shared config help fields.
    #[inline]
    pub fn iter() -> impl Iterator<Item = Self> {
        [
            Self::RuleString,
            Self::Width,
            Self::Height,
            Self::Period,
            Self::Dx,
            Self::Dy,
            Self::DiagonalWidth,
            Self::Symmetry,
            Self::Transformation,
            Self::SearchOrder,
            Self::ReverseSearchOrder,
            Self::NewState,
            Self::RandomProbability,
            Self::PhaseSaving,
            Self::Lookahead,
            Self::Backjump,
            Self::Nogood,
            Self::NogoodCapacity,
            Self::Activity,
            Self::Seed,
            Self::KnownCells,
            Self::MaxPopulation,
            Self::ReduceMaxPopulation,
            Self::SkipSubperiod,
            Self::SkipSubsymmetry,
            Self::DisableFront,
        ]
        .into_iter()
    }

    /// Whether this field belongs to the experimental group.
    #[inline]
    pub const fn is_experimental(self) -> bool {
        matches!(
            self,
            Self::PhaseSaving
                | Self::Lookahead
                | Self::Backjump
                | Self::Nogood
                | Self::NogoodCapacity
                | Self::Activity
        )
    }

    /// A UI-friendly field label.
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::RuleString => "Rule",
            Self::Width => "Width",
            Self::Height => "Height",
            Self::Period => "Period",
            Self::Dx => "DX",
            Self::Dy => "DY",
            Self::DiagonalWidth => "Diagonal width",
            Self::Symmetry => "Symmetry",
            Self::Transformation => "Transformation",
            Self::SearchOrder => "Search order",
            Self::ReverseSearchOrder => "Reverse search order",
            Self::NewState => "New state",
            Self::RandomProbability => "Random probability",
            Self::PhaseSaving => "Phase saving",
            Self::Lookahead => "Lookahead",
            Self::Backjump => "Backjump",
            Self::Nogood => "Nogood",
            Self::NogoodCapacity => "Nogood capacity",
            Self::Activity => "Activity",
            Self::Seed => "Seed",
            Self::KnownCells => "Known cells",
            Self::MaxPopulation => "Max population",
            Self::ReduceMaxPopulation => "Reduce max population",
            Self::SkipSubperiod => "Skip subperiod",
            Self::SkipSubsymmetry => "Skip subsymmetry",
            Self::DisableFront => "Disable front",
        }
    }

    /// A tooltip-safe short help string.
    #[inline]
    pub const fn short_help(self) -> &'static str {
        match self {
            Self::RuleString => {
                "Rule string: Life-like, isotropic or MAP, higher-range, or Generations."
            }
            Self::Width => "Width of the search world in cells.",
            Self::Height => "Height of the search world in cells.",
            Self::Period => "Number of generations in the repeating cycle.",
            Self::Dx => "Horizontal translation applied over one full period.",
            Self::Dy => "Vertical translation applied over one full period.",
            Self::DiagonalWidth => {
                "Optional diagonal band that constrains cells outside it to be in the background state."
            }
            Self::Symmetry => "Required symmetry of the searched pattern.",
            Self::Transformation => "Transformation applied before translation each period.",
            Self::SearchOrder => {
                "Traversal order for unresolved cells. Auto chooses from the world geometry."
            }
            Self::ReverseSearchOrder => "Start the search from the far end of the chosen order.",
            Self::NewState => "How unknown cells are guessed during search.",
            Self::RandomProbability => {
                "Chance (0-100%) of guessing non-background when New state is random (two-state rules)."
            }
            Self::PhaseSaving => {
                "Experimental: try each cell's last assigned state first. Not a general speedup over plain search."
            }
            Self::Lookahead => {
                "Experimental: probe both states before guessing. Two-state rules only; not a general speedup over plain search."
            }
            Self::Backjump => {
                "Experimental: non-chronological backtracking via conflict analysis. Two-state rules only; not a general speedup over plain search."
            }
            Self::Nogood => {
                "Experimental: learn forbidden assignments; resumes chronologically unless Backjump is on. Two-state rules only; not a general speedup over plain search."
            }
            Self::NogoodCapacity => {
                "Experimental: maximum stored learned nogoods; empty scales with world size (4 per cell). Requires Nogood."
            }
            Self::Activity => {
                "Experimental: branch on recently conflict-active cells. Not a general speedup over plain search."
            }
            Self::Seed => "Random seed used only when New state is random.",
            Self::KnownCells => "Pinned alive/dead cells that must hold before the search starts.",
            Self::MaxPopulation => "Optional upper bound on the population.",
            Self::ReduceMaxPopulation => {
                "Tighten the population bound whenever a smaller solution is found."
            }
            Self::SkipSubperiod => {
                "Skip patterns whose fundamental period is smaller than the configured period."
            }
            Self::SkipSubsymmetry => {
                "Skip patterns whose symmetry group properly contains the configured symmetry."
            }
            Self::DisableFront => {
                "Disable non-empty front pruning, allowing all-background patterns."
            }
        }
    }

    #[cfg(feature = "documented")]
    const fn field_name(self) -> &'static str {
        match self {
            Self::RuleString => "rule_str",
            Self::Width => "width",
            Self::Height => "height",
            Self::Period => "period",
            Self::Dx => "dx",
            Self::Dy => "dy",
            Self::DiagonalWidth => "diagonal_width",
            Self::Symmetry => "symmetry",
            Self::Transformation => "transformation",
            Self::SearchOrder => "search_order",
            Self::ReverseSearchOrder => "reverse_search_order",
            Self::NewState => "new_state",
            Self::RandomProbability => "random_probability",
            Self::PhaseSaving => "phase_saving",
            Self::Lookahead => "lookahead",
            Self::Backjump => "backjump",
            Self::Nogood => "nogood",
            Self::NogoodCapacity => "nogood_capacity",
            Self::Activity => "activity",
            Self::Seed => "seed",
            Self::KnownCells => "known_cells",
            Self::MaxPopulation => "max_population",
            Self::ReduceMaxPopulation => "reduce_max_population",
            Self::SkipSubperiod => "skip_subperiod",
            Self::SkipSubsymmetry => "skip_subsymmetry",
            Self::DisableFront => "disable_front",
        }
    }

    /// The long help sourced from the documented field docs.
    #[cfg(feature = "documented")]
    #[inline]
    pub fn long_help(self) -> &'static str {
        Config::get_field_docs(self.field_name()).expect("missing Config field docs")
    }
}

impl Status {
    /// A tooltip-safe short help string.
    #[inline]
    pub const fn short_help(self) -> &'static str {
        match self {
            Self::NotStarted => "Not started yet.",
            Self::Running => "Searching...",
            Self::Solved => "A solution was found.",
            Self::NoSolution => "No more solutions.",
        }
    }
}

/// Shared help keys for search-app runtime controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchControlHelpField {
    /// The world-growth toggle.
    IncreaseWorldSize,
    /// The continue-after-solution toggle.
    NoStop,
    /// The result-export template field.
    ExportResults,
    /// The step-size field.
    Step,
}

impl SearchControlHelpField {
    /// A UI-friendly field label.
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::IncreaseWorldSize => "Increase size",
            Self::NoStop => "No stop",
            Self::ExportResults => "Export results",
            Self::Step => "Step",
        }
    }

    /// A tooltip-safe short help string.
    #[inline]
    pub const fn short_help(self) -> &'static str {
        match self {
            Self::IncreaseWorldSize => {
                "Restart with a slightly larger world after an exhausted search."
            }
            Self::NoStop => "Keep searching after the first solution instead of pausing.",
            Self::ExportResults => {
                "Save every found solution as compact RLE files using a filename template."
            }
            Self::Step => "Display and update interval in search steps.",
        }
    }
}

impl SearchOrder {
    /// A tooltip-safe short help string.
    #[inline]
    pub const fn short_help(self) -> &'static str {
        match self {
            Self::RowFirst => "Search unresolved cells row by row.",
            Self::ColumnFirst => "Search unresolved cells column by column.",
            Self::Diagonal => {
                "Search unresolved cells in diagonal order. Useful for diagonal spaceships."
            }
        }
    }

    /// The long help sourced from the documented variant docs.
    #[cfg(feature = "documented")]
    #[inline]
    pub const fn long_help(self) -> &'static str {
        match self {
            Self::RowFirst => Self::FIELD_DOCS[0],
            Self::ColumnFirst => Self::FIELD_DOCS[1],
            Self::Diagonal => Self::FIELD_DOCS[2],
        }
    }
}

impl NewState {
    /// A tooltip-safe short help string.
    #[inline]
    pub const fn short_help(self) -> &'static str {
        match self {
            Self::Alive => "Guess the state opposite to the background.",
            Self::Dead => "Guess the background state of the cell's generation.",
            Self::Random => "Guess unknown cells randomly.",
        }
    }

    /// The long help sourced from the documented variant docs.
    #[cfg(feature = "documented")]
    #[inline]
    pub const fn long_help(self) -> &'static str {
        match self {
            Self::Alive => Self::FIELD_DOCS[0],
            Self::Dead => Self::FIELD_DOCS[1],
            Self::Random => Self::FIELD_DOCS[2],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_short_help_is_concise() {
        assert_eq!(
            ConfigHelpField::KnownCells.short_help(),
            "Pinned alive/dead cells that must hold before the search starts."
        );
    }

    #[test]
    fn search_order_short_help_covers_diagonal() {
        assert!(SearchOrder::Diagonal.short_help().contains("diagonal"));
    }

    #[test]
    fn config_field_iteration_covers_core_fields() {
        let fields: Vec<_> = ConfigHelpField::iter().collect();
        assert!(fields.contains(&ConfigHelpField::RuleString));
        assert!(fields.contains(&ConfigHelpField::KnownCells));
        assert!(fields.contains(&ConfigHelpField::DisableFront));
        assert!(fields.contains(&ConfigHelpField::RandomProbability));
        assert_eq!(fields.len(), 26);
    }

    #[test]
    fn experimental_group_covers_sat_heuristics() {
        let experimental: Vec<_> = ConfigHelpField::iter()
            .filter(|field| field.is_experimental())
            .collect();
        assert_eq!(
            experimental,
            vec![
                ConfigHelpField::PhaseSaving,
                ConfigHelpField::Lookahead,
                ConfigHelpField::Backjump,
                ConfigHelpField::Nogood,
                ConfigHelpField::NogoodCapacity,
                ConfigHelpField::Activity,
            ]
        );
    }

    #[test]
    fn experimental_short_help_keeps_speed_warning() {
        for field in [
            ConfigHelpField::PhaseSaving,
            ConfigHelpField::Lookahead,
            ConfigHelpField::Backjump,
            ConfigHelpField::Nogood,
            ConfigHelpField::Activity,
        ] {
            let help = field.short_help();
            assert!(help.starts_with("Experimental:"));
            assert!(
                help.to_lowercase()
                    .contains("not a general speedup over plain search"),
                "missing speed warning for {field:?}"
            );
        }
    }

    #[cfg(feature = "documented")]
    #[test]
    fn long_help_uses_documented_docs() {
        assert!(
            ConfigHelpField::RuleString
                .long_help()
                .contains("Currently, the program supports")
        );
        assert!(
            SearchOrder::Diagonal
                .long_help()
                .contains("This is useful for finding diagonal spaceships.")
        );
        assert!(
            ConfigHelpField::DisableFront
                .long_help()
                .contains("non-empty front optimization")
        );
    }
}
