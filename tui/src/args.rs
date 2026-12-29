use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum, error::ErrorKind};
use factoriosrc_lib::{CellState, Config, KnownCell, RleImportOptions, parse_known_cells_rle};
use std::path::PathBuf;

const CLI_ABOUT: &str = "Search for oscillators, spaceships, and other patterns in Factorio and related cellular automata.";
const CLI_LONG_ABOUT: &str = "Search for oscillators, spaceships, and other patterns in Factorio and related cellular automata.\n\nUse 'new' to start from a configuration, or 'load' to resume a saved search. In an interactive terminal the TUI starts automatically; otherwise the program falls back to non-TUI output.";
const CLI_AFTER_HELP: &str = "Examples:\n  factoriosrc-tui new 30 10 2 -x 1 -s D2-\n  factoriosrc-tui new 30 8 3 -x 1 -r R2,C0,S4-6,B5-6,N# --save save.json\n  factoriosrc-tui load save.json\n\nRun 'factoriosrc-tui COMMAND --help' for command-specific examples and options.";
const NEW_AFTER_HELP: &str = "Examples:\n  factoriosrc-tui new 30 10 2 -x 1 -s D2-\n  factoriosrc-tui new 30 8 3 -x 1 -r R2,C0,S4-6,B5-6,N# --save save.json\n  factoriosrc-tui new 20 20 1 --known-cell 0,0,0,alive --known-cell 1,0,0,dead\n\nTips:\n  Omit WIDTH or HEIGHT in an interactive terminal to open the configuration screen first.\n  Use --no-tui for scripts or when you only want final output.";
const LOAD_AFTER_HELP: &str = "Examples:\n  factoriosrc-tui load save.json\n  factoriosrc-tui load save.json --step 50000 --no-stop true\n\nTips:\n  If --save is omitted, the loaded path is reused for saving on exit.\n  Use --no-tui to print results directly instead of entering the TUI.";

/// Output format for non-TUI mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub enum OutputFormat {
    /// RLE format (default).
    #[default]
    Rle,
    /// JSON format.
    Json,
    /// Human-readable summary.
    Human,
    /// Cycle apgcode of a complete solution (two-state rules only).
    Apgcode,
}

/// A simple tool to search for patterns in Factorio and other cellular automata.
#[derive(Debug, Parser)]
#[command(
    about = CLI_ABOUT,
    long_about = CLI_LONG_ABOUT,
    after_help = CLI_AFTER_HELP,
    arg_required_else_help = true,
    version
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

/// Either start a new search or load a saved search.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Start a new search.
    New(Box<NewArgs>),

    /// Load a saved search.
    Load(LoadArgs),
}

/// Start a new search.
#[derive(Debug, Args)]
#[command(after_help = NEW_AFTER_HELP)]
pub struct NewArgs {
    #[command(flatten)]
    pub config: Config,

    /// Display/update interval in search steps.
    ///
    /// If the TUI interface is disabled, the program will print the current partial result
    /// every `step` steps. If `step` is not specified, it will only print the final result.
    ///
    /// If the TUI interface is enabled, the program will display the current partial result
    /// every `step` steps. If `step` is not specified, it will default to 100000.
    #[arg(long, help_heading = "Search control")]
    pub step: Option<usize>,

    /// Restart with a slightly larger world after an exhausted search.
    ///
    /// If the diagonal width exists and is smaller than the width, it will be increased by 1.
    /// Otherwise, if the height is greater than the width, the width will increased by 1.
    /// Otherwise, the height will increased by 1.
    ///
    /// If the configuration requires a square world, both the width and the height will be
    /// increased by 1.
    ///
    /// When the world size is increased, the search will be restarted, and the current search
    /// status will be lost.
    #[arg(long, help_heading = "Search control")]
    pub increase_world_size: bool,

    /// Continue searching after the first solution.
    ///
    /// The search will continue until no more solutions exist, or paused by the user.
    #[arg(long, help_heading = "Search control")]
    pub no_stop: bool,

    /// Save every found solution to files as compact RLE or apgcode.
    ///
    /// The value is a file-name template. It may contain `{placeholder}`
    /// fields: `rule`, `width`, `height`, `period`, `dx`, `dy`, `symmetry`,
    /// `transformation`, `index`, `generation`, and `population`. Numeric
    /// fields can be zero-padded with a format spec, e.g. `{index:04}`.
    ///
    /// The `rule`, `symmetry`, and `transformation` fields are sanitized so
    /// that the file name does not contain characters that are not allowed in
    /// file names; use the `raw` spec (e.g. `{rule:raw}`) to keep them as-is.
    ///
    /// Parent directories are created if necessary, and the `.rle` extension
    /// is appended if the name does not already end with it. Templates ending
    /// in `.apgcode` write single-generation apgcode (two-state rules only)
    /// with the `.apgcode` extension. If the period is greater than 1 and the
    /// template does not contain `{generation}`, a `_g<generation>` suffix is
    /// added before the extension.
    ///
    /// Leave this empty or omit it to disable result export.
    ///
    /// This only applies in TUI mode; nothing is exported in non-TUI mode.
    #[arg(
        long = "export-results",
        value_name = "TEMPLATE",
        help_heading = "Search control"
    )]
    pub export: Option<String>,

    /// Force non-TUI output.
    ///
    /// If the program is run in a non-interactive environment (e.g. when stdout is not a TTY),
    /// the TUI interface will be automatically disabled, and this flag will be ignored.
    ///
    /// WARNING: the search may take a very long time. It is not possible to pause the search
    /// or save the state of the search in non-TUI mode.
    #[arg(long, help_heading = "Output")]
    pub no_tui: bool,

    /// Save search state to this file on exit.
    ///
    /// If not specified, the state will not be saved.
    ///
    /// The state will be saved when quitting the application.
    /// Only used in TUI mode; ignored with `--no-tui`.
    #[arg(long, help_heading = "Output")]
    pub save: Option<PathBuf>,

    /// Pin a cell to a known state as `x,y,t,state`.
    ///
    /// `state` is either `alive` or `dead`. This option can be repeated.
    ///
    /// Example: --known-cell 0,0,0,alive --known-cell 1,2,0,dead
    #[arg(short = 'k', long = "known-cell", value_name = "X,Y,T,STATE")]
    pub known_cells: Vec<String>,

    /// Read known cells from a file.
    ///
    /// Format: one cell per line `x,y,t,state`.
    #[arg(long, value_name = "PATH")]
    pub known_cells_file: Option<PathBuf>,

    /// Import known cells from an RLE string.
    ///
    /// `?` leaves a cell unknown, `b`/`.` pin dead cells, and `o`/`A`..`Z` pin
    /// alive or Generations states (`p`..`y` prefixes encode higher states).
    /// Blocks separated by `!` map to generations starting at 0. With an
    /// `x = ..., y = ...` header, omitted cells inside the header box are
    /// pinned dead; without both header fields, omitted cells stay unknown.
    /// The header `rule` is ignored and never changes the search rule.
    #[arg(long, value_name = "RLE")]
    pub known_cells_rle: Option<String>,

    /// Import known cells from an RLE file.
    ///
    /// Uses the same syntax as `--known-cells-rle`.
    #[arg(long, value_name = "PATH")]
    pub known_cells_rle_file: Option<PathBuf>,

    /// Output format for non-TUI mode.
    #[arg(
        long,
        value_name = "FORMAT",
        default_value = "rle",
        help_heading = "Output"
    )]
    pub format: OutputFormat,

    /// Generation to print in non-TUI mode.
    #[arg(
        short = 'g',
        long,
        value_name = "GEN",
        default_value_t = 0,
        help_heading = "Output"
    )]
    pub generation: i32,
}

/// Load a saved search.
#[derive(Debug, Args)]
#[command(after_help = LOAD_AFTER_HELP)]
pub struct LoadArgs {
    /// A path to load the state of the search.
    pub load: PathBuf,

    /// Save search state to this file on exit.
    ///
    /// If not specified, it will default to the path of the loaded state.
    ///
    /// The state will be saved when quitting the application.
    /// Only used in TUI mode; ignored with `--no-tui`.
    #[arg(long, help_heading = "Output")]
    pub save: Option<PathBuf>,

    /// Override the display/update interval for the loaded search.
    #[arg(long, help_heading = "Search control")]
    pub step: Option<usize>,

    /// Override whether to continue searching after finding a solution.
    #[arg(long, help_heading = "Search control")]
    pub no_stop: Option<bool>,

    /// Override whether to enlarge the world after an exhausted search.
    #[arg(long, help_heading = "Search control")]
    pub increase_world_size: Option<bool>,

    /// Override the export template for saving found solutions to files.
    ///
    /// See the `--export-results` option of `new` for the template syntax.
    #[arg(long = "export-results", help_heading = "Search control")]
    pub export: Option<String>,

    /// Force non-TUI output.
    ///
    /// If the program is run in a non-interactive environment (e.g. when stdout is not a TTY),
    /// the TUI interface will be automatically disabled, and this flag will be ignored.
    ///
    /// WARNING: the search may take a very long time. It is not possible to pause the search
    /// or save the state of the search in non-TUI mode.
    #[arg(long, help_heading = "Output")]
    pub no_tui: bool,

    /// Output format for non-TUI mode.
    #[arg(
        long,
        value_name = "FORMAT",
        default_value = "rle",
        help_heading = "Output"
    )]
    pub format: OutputFormat,

    /// Generation to print in non-TUI mode.
    #[arg(short = 'g', long, value_name = "GEN", help_heading = "Output")]
    pub generation: Option<i32>,
}

impl Cli {
    /// Parse and validate the command line arguments.
    pub fn parse_and_validate() -> Self {
        let mut args = Self::parse();

        match &mut args.command {
            Command::New(args) => {
                if args.step == Some(0) {
                    Self::command()
                        .error(
                            ErrorKind::ValueValidation,
                            "invalid --step value: expected a positive integer greater than 0",
                        )
                        .exit();
                }

                // Parse --known-cell arguments.
                for s in &args.known_cells {
                    let parts: Vec<&str> = s.split(',').collect();
                    if parts.len() != 4 {
                        Self::command()
                            .error(
                                ErrorKind::ValueValidation,
                                format!(
                                    "invalid --known-cell value '{s}': expected \
                                     'x,y,t,state' where state is 'alive'/'dead' or a \
                                     state number"
                                ),
                            )
                            .exit();
                    }
                    let (Ok(x), Ok(y), Ok(t)) = (
                        parts[0].parse::<u32>(),
                        parts[1].parse::<u32>(),
                        parts[2].parse::<u32>(),
                    ) else {
                        Self::command()
                            .error(
                                ErrorKind::ValueValidation,
                                format!(
                                    "invalid coordinates in '--known-cell {s}': expected x, y, \
                                     and t to be non-negative integers"
                                ),
                            )
                            .exit();
                    };
                    let state = match parts[3] {
                        "dead" | "0" => CellState::Dead,
                        "alive" | "1" => CellState::Alive,
                        _ => parts[3].parse::<u8>().map_or_else(
                            |_| {
                                Self::command()
                                    .error(
                                        ErrorKind::ValueValidation,
                                        format!(
                                            "invalid state '{}' in '--known-cell {s}': expected \
                                             'alive'/'dead' or a state number",
                                            parts[3]
                                        ),
                                    )
                                    .exit();
                            },
                            CellState::from_number,
                        ),
                    };
                    args.config.known_cells.push(KnownCell { x, y, t, state });
                }

                // Parse --known-cells-file.
                if let Some(path) = &args.known_cells_file {
                    let content = match std::fs::read_to_string(path) {
                        Ok(c) => c,
                        Err(e) => {
                            Self::command()
                                .error(
                                    ErrorKind::ValueValidation,
                                    format!("failed to read '{}': {e}", path.display()),
                                )
                                .exit();
                        }
                    };
                    for (line_num, line) in content.lines().enumerate() {
                        let line = line.trim();
                        if line.is_empty() || line.starts_with('#') {
                            continue;
                        }
                        let parts: Vec<&str> = line.split(',').collect();
                        if parts.len() != 4 {
                            Self::command()
                                .error(
                                    ErrorKind::ValueValidation,
                                    format!(
                                        "invalid known-cells file entry in '{}' line {}: '{line}'. \
                                         Expected 'x,y,t,state' where state is 'alive'/'dead' \
                                         or a state number",
                                        path.display(),
                                        line_num + 1
                                    ),
                                )
                                .exit();
                        }
                        let (Ok(x), Ok(y), Ok(t)) = (
                            parts[0].parse::<u32>(),
                            parts[1].parse::<u32>(),
                            parts[2].parse::<u32>(),
                        ) else {
                            Self::command()
                                .error(
                                    ErrorKind::ValueValidation,
                                    format!(
                                        "invalid coordinates in '{}' line {}: expected x, y, and \
                                         t to be non-negative integers",
                                        path.display(),
                                        line_num + 1
                                    ),
                                )
                                .exit();
                        };
                        let state = match parts[3] {
                            "dead" | "0" => CellState::Dead,
                            "alive" | "1" => CellState::Alive,
                            _ => parts[3].parse::<u8>().map_or_else(
                                |_| {
                                    Self::command()
                                        .error(
                                            ErrorKind::ValueValidation,
                                            format!(
                                                "invalid state '{}' in '{}' line {}: expected \
                                                 'alive'/'dead' or a state number",
                                                parts[3],
                                                path.display(),
                                                line_num + 1
                                            ),
                                        )
                                        .exit();
                                },
                                CellState::from_number,
                            ),
                        };
                        args.config.known_cells.push(KnownCell { x, y, t, state });
                    }
                }

                // Parse RLE known-cell sources (from `(0, 0)` and generation 0).
                let mut rle_sources: Vec<(String, String)> = Vec::new();
                if let Some(rle) = &args.known_cells_rle {
                    rle_sources.push(("--known-cells-rle".to_string(), rle.clone()));
                }
                if let Some(path) = &args.known_cells_rle_file {
                    match std::fs::read_to_string(path) {
                        Ok(content) => rle_sources.push((path.display().to_string(), content)),
                        Err(e) => Self::command()
                            .error(
                                ErrorKind::ValueValidation,
                                format!("failed to read '{}': {e}", path.display()),
                            )
                            .exit(),
                    }
                }
                if !rle_sources.is_empty()
                    && let Err(message) = append_rle_known_cells(&mut args.config, &rle_sources)
                {
                    Self::command()
                        .error(ErrorKind::ValueValidation, message)
                        .exit();
                }

                if args.generation < 0 {
                    Self::command()
                        .error(
                            ErrorKind::ValueValidation,
                            "invalid --generation value: expected a non-negative integer",
                        )
                        .exit();
                }

                // Only run full config validation in non-TUI mode or when width/height are
                // explicitly provided. In TUI mode without dimensions the config form handles it.
                let use_tui = !args.no_tui;
                let has_dimensions = args.config.width > 0 && args.config.height > 0;
                if (!use_tui || has_dimensions)
                    && let Err(e) = args.config.check()
                {
                    Self::command().error(ErrorKind::ValueValidation, e).exit();
                }
            }
            Command::Load(args) => {
                args.save.get_or_insert_with(|| args.load.clone());
            }
        }

        args
    }
}

/// Append RLE known cells from `(label, text)` sources to `config.known_cells`.
fn append_rle_known_cells(config: &mut Config, sources: &[(String, String)]) -> Result<(), String> {
    let world = if config.width > 0 && config.height > 0 && config.period > 0 {
        Some((config.width, config.height, config.period))
    } else {
        None
    };
    let opts = RleImportOptions {
        world,
        reject_out_of_bounds: world.is_some(),
        rule_states: config.parse_rule().ok().map(|r| r.states),
        ..RleImportOptions::default()
    };
    for (label, text) in sources {
        let (cells, _) = parse_known_cells_rle(text, &opts)
            .map_err(|e| format!("invalid RLE known cells in '{label}': {e}"))?;
        config.known_cells.extend(cells);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Collects a map from long-flag name to its help heading.
    fn help_headings(cmd: &clap::Command) -> HashMap<String, Option<String>> {
        cmd.get_arguments()
            .filter_map(|arg| {
                arg.get_long()
                    .map(|long| (long.to_owned(), arg.get_help_heading().map(str::to_owned)))
            })
            .collect()
    }

    fn heading<'a>(map: &'a HashMap<String, Option<String>>, flag: &str) -> Option<&'a str> {
        map.get(flag)
            .unwrap_or_else(|| panic!("flag --{flag} should exist"))
            .as_deref()
    }

    #[test]
    fn cli_declares_version() {
        assert_eq!(
            Cli::command().get_version(),
            Some(env!("CARGO_PKG_VERSION"))
        );
    }

    #[test]
    fn cli_parses_disable_front_bool_option() {
        let default_args = Cli::try_parse_from(["factoriosrc-tui", "new", "3", "3", "1"]).unwrap();
        match default_args.command {
            Command::New(new_args) => assert!(!new_args.config.disable_front),
            Command::Load(_) => panic!("expected new subcommand"),
        }

        for value in ["true", "false"] {
            let args = Cli::try_parse_from([
                "factoriosrc-tui",
                "new",
                "3",
                "3",
                "1",
                "--disable-front",
                value,
            ])
            .unwrap();
            match args.command {
                Command::New(new_args) => {
                    assert_eq!(new_args.config.disable_front, value == "true");
                }
                Command::Load(_) => panic!("expected new subcommand"),
            }
        }
    }

    #[test]
    fn cli_parses_random_probability() {
        let default_args = Cli::try_parse_from(["factoriosrc-tui", "new", "3", "3", "1"]).unwrap();
        match default_args.command {
            Command::New(new_args) => assert_eq!(new_args.config.random_probability, None),
            Command::Load(_) => panic!("expected new subcommand"),
        }

        let args = Cli::try_parse_from([
            "factoriosrc-tui",
            "new",
            "3",
            "3",
            "1",
            "--new-state",
            "random",
            "--random-probability",
            "20",
        ])
        .unwrap();
        match args.command {
            Command::New(mut new_args) => {
                assert_eq!(new_args.config.random_probability, Some(20));
                assert!(new_args.config.check().is_ok());
            }
            Command::Load(_) => panic!("expected new subcommand"),
        }

        let invalid = Cli::try_parse_from([
            "factoriosrc-tui",
            "new",
            "3",
            "3",
            "1",
            "--random-probability",
            "abc",
        ]);
        assert!(invalid.is_err());
    }

    #[test]
    fn cli_parses_rle_flags_and_imports_cells() {
        let args = Cli::try_parse_from([
            "factoriosrc-tui",
            "new",
            "5",
            "4",
            "2",
            "-r",
            "B3/S23",
            "--known-cells-rle",
            "x = 3, y = 1\n?o!",
            "--known-cells-rle-file",
            "dummy.rle",
        ])
        .unwrap();
        let Command::New(new_args) = args.command else {
            panic!("expected new subcommand");
        };
        assert_eq!(
            new_args.known_cells_rle.as_deref(),
            Some("x = 3, y = 1\n?o!")
        );
        assert_eq!(
            new_args.known_cells_rle_file.as_deref(),
            Some(std::path::Path::new("dummy.rle"))
        );

        let mut config = new_args.config;
        let sources = [("cli".to_string(), "x = 3, y = 1\n?o!".to_string())];
        assert!(append_rle_known_cells(&mut config, &sources).is_ok());
        assert!(
            config
                .known_cells
                .contains(&KnownCell::new(1, 0, 0, CellState::Alive))
        );
        assert!(
            config
                .known_cells
                .contains(&KnownCell::new(2, 0, 0, CellState::Dead))
        );
        assert!(!config.known_cells.iter().any(|c| c.x == 0));
        assert_eq!(config.known_cells.len(), 2);
        assert!(config.check().is_ok());

        // Multi-generation `!` separation and conflict against existing cells.
        let mut multi = Config::new("B3/S23", 5, 4, 2);
        append_rle_known_cells(&mut multi, &[("s".to_string(), "o!b".to_string())]).unwrap();
        assert!(
            multi
                .known_cells
                .contains(&KnownCell::new(0, 0, 0, CellState::Alive))
        );
        assert!(
            multi
                .known_cells
                .contains(&KnownCell::new(0, 0, 1, CellState::Dead))
        );
        assert!(multi.check().is_ok());

        // Two sources assigning conflicting states to the same cell are
        // caught by Config::check(), just like repeated -k flags.
        let mut cross = Config::new("B3/S23", 5, 4, 2);
        let sources = [
            ("a".to_string(), "o".to_string()),
            ("b".to_string(), "b".to_string()),
        ];
        assert!(append_rle_known_cells(&mut cross, &sources).is_ok());
        assert!(matches!(
            cross.check(),
            Err(factoriosrc_lib::ConfigError::ConflictingKnownCells)
        ));
    }

    #[test]
    fn rle_sources_validate_bounds_and_rule_states() {
        let mut config = Config::new("B3/S23", 3, 3, 1);
        let err = append_rle_known_cells(&mut config, &[("test".to_string(), "4o".to_string())])
            .unwrap_err();
        assert!(err.contains("outside the world bounds"), "{err}");
        assert!(config.known_cells.is_empty());

        let err = append_rle_known_cells(&mut config, &[("test".to_string(), "B".to_string())])
            .unwrap_err();
        assert!(err.contains("rule with 2 states"), "{err}");

        // Without positive dimensions, bounds checks defer to `Config::check`.
        let mut unset = Config::new("B3/S23", 0, 0, 1);
        assert!(
            append_rle_known_cells(&mut unset, &[("test".to_string(), "o!".to_string())],).is_ok()
        );
        assert_eq!(unset.known_cells.len(), 1);
    }

    #[test]
    fn cli_parses_apgcode_format() {
        let new_args = Cli::try_parse_from([
            "factoriosrc-tui",
            "new",
            "3",
            "3",
            "1",
            "--format",
            "apgcode",
        ])
        .unwrap();
        match new_args.command {
            Command::New(new_args) => assert_eq!(new_args.format, OutputFormat::Apgcode),
            Command::Load(_) => panic!("expected new subcommand"),
        }

        let load_args = Cli::try_parse_from([
            "factoriosrc-tui",
            "load",
            "save.json",
            "--format",
            "apgcode",
        ])
        .unwrap();
        match load_args.command {
            Command::Load(load_args) => assert_eq!(load_args.format, OutputFormat::Apgcode),
            Command::New(_) => panic!("expected load subcommand"),
        }
    }

    #[test]
    fn cli_help_groups() {
        let command = Cli::command();
        let new = command
            .find_subcommand("new")
            .expect("new subcommand should exist");
        let map = help_headings(new);

        for flag in [
            "phase-saving",
            "lookahead",
            "backjump",
            "nogood",
            "nogood-capacity",
            "activity",
        ] {
            assert_eq!(
                heading(&map, flag),
                Some("Experimental"),
                "unexpected heading for --{flag}"
            );
        }
        for flag in ["step", "increase-world-size", "no-stop", "export-results"] {
            assert_eq!(
                heading(&map, flag),
                Some("Search control"),
                "unexpected heading for --{flag}"
            );
        }
        for flag in ["save", "no-tui", "format", "generation"] {
            assert_eq!(
                heading(&map, flag),
                Some("Output"),
                "unexpected heading for --{flag}"
            );
        }
        // Ungrouped config and known-cell options stay in the default section.
        for flag in [
            "rule-str",
            "diagonal-width",
            "symmetry",
            "transformation",
            "search-order",
            "new-state",
            "random-probability",
            "seed",
            "max-population",
            "reduce-max-population",
            "disable-front",
            "known-cell",
            "known-cells-file",
            "known-cells-rle",
            "known-cells-rle-file",
        ] {
            assert_eq!(heading(&map, flag), None, "unexpected heading for --{flag}");
        }

        let load_command = Cli::command();
        let load = load_command
            .find_subcommand("load")
            .expect("load subcommand should exist");
        let load_map = help_headings(load);
        for flag in ["step", "no-stop", "increase-world-size", "export-results"] {
            assert_eq!(
                heading(&load_map, flag),
                Some("Search control"),
                "unexpected heading for --{flag}"
            );
        }
        for flag in ["save", "no-tui", "format", "generation"] {
            assert_eq!(
                heading(&load_map, flag),
                Some("Output"),
                "unexpected heading for --{flag}"
            );
        }
    }
}
