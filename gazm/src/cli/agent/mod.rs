mod case;
mod cpu;
mod explain;
mod machine;
pub mod manual;
pub(crate) mod profile;
mod suite;

use super::TomlConfig;
use crate::opts::Opts;
use anyhow::{ensure, Context, Result};
use clap::{Arg, ArgAction, ArgMatches, Command};
use serde_json::json;
use std::path::Path;

fn flag(id: &'static str, about: &'static str) -> Arg {
    Arg::new(id).long(id).action(ArgAction::SetTrue).help(about)
}
fn common(cmd: Command) -> Command {
    cmd.arg(flag("json", "Print one JSON response")).arg(
        Arg::new("target")
            .long("target")
            .help("Named target in gazm.toml"),
    )
}
pub fn explain_command() -> Command {
    common(
        Command::new("explain")
            .about("Look up instructions, diagnostics and project guides offline")
            .arg(Arg::new("topic").conflicts_with_all(["list", "search"]))
            .arg(flag("list", "List available topics"))
            .arg(
                Arg::new("search")
                    .long("search")
                    .conflicts_with("list")
                    .help("Search topic names and text"),
            )
            .arg(
                Arg::new("cpu")
                    .long("cpu")
                    .value_parser(crate::cpukind::CpuKind::ALL.map(crate::cpukind::CpuKind::name))
                    .conflicts_with("target"),
            ),
    )
}
pub fn test_command() -> Command {
    common(machine::options(
        Command::new("test")
            .about("Assemble and run tests/*.test.gazm in isolated CPU memory")
            .arg(Arg::new("filter").help("Case-insensitive substring of the test name"))
            .arg(flag("list", "List matching tests without assembling"))
            .arg(
                flag("profile", "Rank executed instructions by total cycles")
                    .conflicts_with("list"),
            )
            .arg(flag("failed", "Rerun previously failed tests"))
            .arg(flag(
                "trace",
                "Show instruction addresses, source and cycle costs",
            ))
            .arg(
                flag(
                    "machine",
                    "Build and execute the trusted project's tests/play.sh via sh",
                )
                .conflicts_with_all(["filter", "failed", "trace", "profile", "list", "target"]),
            ),
    ))
}

fn project(args: &ArgMatches) -> Result<Opts> {
    ensure!(
        Path::new("gazm.toml").is_file(),
        "Run this command in a directory containing gazm.toml"
    );
    let cfg = TomlConfig::new_from_file("gazm.toml").map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut targets = if cfg.targets.is_empty() {
        vec![cfg.opts]
    } else {
        cfg.targets
    };
    if let Some(name) = args.get_one::<String>("target") {
        targets.retain(|o| o.target_name.as_ref() == Some(name));
        ensure!(!targets.is_empty(), "Unknown target {name}");
    } else if targets
        .iter()
        .any(|o| o.target_name.as_deref() == Some("main"))
    {
        targets.retain(|o| o.target_name.as_deref() == Some("main"));
    }
    ensure!(
        targets.len() == 1,
        "Choose --target from {}",
        targets
            .iter()
            .filter_map(|o| o.target_name.as_deref())
            .collect::<Vec<_>>()
            .join(", ")
    );
    let mut opts = targets.pop().context("Missing target")?;
    opts.launch_dir = Some(std::env::current_dir()?);
    opts.update_vars();
    opts.verbose = crate::messages::Verbosity::Silent;
    opts.update_paths()?;
    Ok(opts)
}

pub fn run(cmd: &str, args: &ArgMatches) -> i32 {
    let result = if cmd == "test" {
        suite::run(args)
    } else {
        explain::run(args)
    };
    match result {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(err) => {
            let message = format!("{err:#}");
            if args.get_flag("json") {
                println!("{}", json!({"ok":false,"error":message}));
            } else {
                eprintln!("error: {message}");
            }
            2
        }
    }
}
