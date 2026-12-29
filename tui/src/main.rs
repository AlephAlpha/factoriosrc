#![warn(clippy::nursery)]

mod app;
mod args;
mod event;
mod layout;
mod tui;
mod ui;

use crate::{
    app::App,
    args::{Cli, Command, LoadArgs, NewArgs, OutputFormat},
    tui::Tui,
};
use color_eyre::Result;
use crossterm::tty::IsTty;
use factoriosrc_lib::{Status, World};
use std::{io::stdout, time::Instant};

/// Run a search without the TUI interface.
fn run_no_tui(
    world: &mut World,
    step: Option<usize>,
    format: OutputFormat,
    generation: i32,
    no_stop: bool,
) -> Result<()> {
    if format == OutputFormat::Apgcode && world.num_states() > 2 {
        color_eyre::eyre::bail!("apgcode output requires a two-state rule");
    }
    let start = Instant::now();

    loop {
        let status = world.search(step);
        let solved = status == Status::Solved;

        match format {
            OutputFormat::Rle => {
                if solved {
                    println!("{}", world.rle(generation, true));
                }
            }
            OutputFormat::Apgcode => {
                if solved && let Some(apgcode) = world.cycle_apgcode() {
                    println!("{apgcode}");
                }
            }
            OutputFormat::Json => {
                let rle = solved.then(|| world.rle(generation, true));
                let apgcode = solved.then(|| world.cycle_apgcode()).flatten();
                let nogood = world.nogood_stats().map(|stats| {
                    serde_json::json!({
                        "learned": stats.learned,
                        "hits": stats.hits,
                        "fired": stats.fired,
                        "reductions": stats.reductions,
                    })
                });
                let search = world.search_stats();
                let min_population = (0..world.config().period)
                    .map(|t| world.population(t as i32))
                    .min()
                    .unwrap_or(0);
                let output = serde_json::json!({
                    "status": status.to_string(),
                    "generation": generation,
                    "population": world.population(generation),
                    "min_population": min_population,
                    "max_population": world.config().max_population,
                    "elapsed_secs": start.elapsed().as_secs_f64(),
                    "steps": world.search_steps(),
                    "cells_checked": world.cells_checked(),
                    "world_size": world.world_size(),
                    "nogood_capacity": world.nogood_capacity(),
                    "nogood_entries": world.nogood_entries(),
                    "search_stats": {
                        "steps": search.steps,
                        "conflicts": search.conflicts,
                    },
                    "nogood": nogood,
                    "rle": rle,
                    "apgcode": apgcode,
                });
                println!("{output}");
            }
            OutputFormat::Human => {
                let elapsed = start.elapsed();
                let pop = world.population(generation);
                let cells = world.cells_checked();
                let steps = world.search_steps();
                println!(
                    "Status: {:?} | Gen: {generation} | Pop: {pop} | Steps: {steps} | Cells: {cells} | Time: {elapsed:.2?}",
                    status,
                );
                if solved {
                    println!("{}", world.rle(generation, true));
                }
            }
        }

        // Continue after a solution when `no_stop` is set, like the TUI loop;
        // calling `search` again on a solved world resumes the enumeration.
        if status == Status::NoSolution || (solved && !no_stop) {
            break;
        }
    }

    Ok(())
}

/// Run a new search without the TUI interface.
fn run_no_tui_new(args: NewArgs) -> Result<()> {
    let mut world = World::new(args.config)?;
    let step = args.step;
    let format = args.format;
    let generation = args.generation;
    let no_stop = args.no_stop;

    run_no_tui(&mut world, step, format, generation, no_stop)
}

/// Run a loaded search without the TUI interface.
fn run_no_tui_load(args: LoadArgs) -> Result<()> {
    let format = args.format;
    let generation = args.generation;
    let app = App::load(args)?;
    let mut world = app.world;
    let step = Some(app.step);
    let no_stop = app.no_stop;

    run_no_tui(
        &mut world,
        step,
        format,
        generation.unwrap_or(app.generation),
        no_stop,
    )
}

fn main() -> Result<()> {
    let args = Cli::parse_and_validate();
    let use_tui = stdout().is_tty();

    match args.command {
        Command::New(new_args) => {
            if new_args.no_tui || !use_tui {
                run_no_tui_new(*new_args)?;
            } else {
                let mut tui = Tui::new(Command::New(new_args))?;
                tui.run()?;
            }
        }
        Command::Load(load_args) => {
            if load_args.no_tui || !use_tui {
                run_no_tui_load(load_args)?;
            } else {
                let mut tui = Tui::new(Command::Load(load_args))?;
                tui.run()?;
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use factoriosrc_lib::{Config, KnownCell};

    #[test]
    fn run_no_tui_apgcode_checks_rule_states() {
        let block_cfg = Config::new("B3/S23", 3, 3, 1).with_known_cells([
            KnownCell::new(0, 0, 0, factoriosrc_lib::CellState::Alive),
            KnownCell::new(1, 0, 0, factoriosrc_lib::CellState::Alive),
            KnownCell::new(0, 1, 0, factoriosrc_lib::CellState::Alive),
            KnownCell::new(1, 1, 0, factoriosrc_lib::CellState::Alive),
        ]);
        let mut world = World::new(block_cfg).unwrap();
        assert!(run_no_tui(&mut world, None, OutputFormat::Apgcode, 0, false).is_ok());

        let gen_cfg = Config::new("3457/357/5", 3, 3, 1);
        let mut gen_world = World::new(gen_cfg).unwrap();
        assert!(run_no_tui(&mut gen_world, None, OutputFormat::Apgcode, 0, false).is_err());
    }
}
