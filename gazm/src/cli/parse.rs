use super::*;
use crate::{messages::Verbosity, opts::*};
use clap::{builder::PathBufValueParser, value_parser, Arg, ArgAction, ArgMatches, Command};
use std::path::PathBuf;

////////////////////////////////////////////////////////////////////////////////

fn load_config(m: &ArgMatches) -> ConfigError<TomlConfig> {
    // Get the config file or use the default gazm.toml
    let mut path: PathBuf = m
        .try_get_one::<PathBuf>("config-file")
        .ok()
        .flatten()
        .cloned()
        .or_else(|| {
            m.try_get_one::<String>("config-file")
                .ok()
                .flatten()
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| PathBuf::from("gazm.toml"));

    // If the file is a directory then add gazm.toml to the file
    if path.is_dir() {
        path.push("gazm.toml")
    }

    if !path.is_file() {
        return Err(ConfigErrorType::MissingConfigFile(path));
    }

    TomlConfig::new_from_file(path)
}

fn load_opts_with_build_type(m: &ArgMatches, build_type: BuildType) -> ConfigError<Vec<Opts>> {
    let mut conf = load_config(m)?;
    conf.opts.build_type = build_type.clone();
    let mut opts = if conf.targets.is_empty() {
        vec![conf.opts.clone()]
    } else {
        conf.targets
    };
    for target in &mut opts {
        target.build_type = build_type.clone();
        let batch = matches!(build_type, BuildType::Check | BuildType::Build);
        target.ast_cache = batch && m.get_flag("ast-cache");
        target.file_ir = batch && m.get_flag("file-ir");
        target.ir_cache = batch
            && (m.get_flag("ir-cache")
                || (!m.get_flag("no-cache")
                    && !target.ast_cache
                    && !target.file_ir
                    && target.ast_file.is_none()
                    && crate::assembler::supports_file_ir(target.cpu)));
        target.update_vars();
    }
    Ok(opts)
}

////////////////////////////////////////////////////////////////////////////////

impl Opts {
    pub fn from_arg_matches(orig_matches: ArgMatches) -> ConfigError<Vec<Opts>> {
        let mut opts = match orig_matches.subcommand() {
            Some(("build", m)) => load_opts_with_build_type(m, BuildType::Build)?,
            Some(("check", m)) => load_opts_with_build_type(m, BuildType::Check)?,
            Some(("lsp", m)) => load_opts_with_build_type(m, BuildType::Lsp)?,

            Some(("fmt", m)) => {
                let mut opts = if let Some(project) = m.get_one::<PathBuf>("project-config") {
                    let config = TomlConfig::new_from_file(project)?;
                    if config.targets.is_empty() {
                        vec![config.opts]
                    } else {
                        config.targets
                    }
                } else {
                    load_opts_with_build_type(m, BuildType::Format)?
                };
                for target in &mut opts {
                    target.build_type = BuildType::Format;
                    target.format_project = m.get_one::<PathBuf>("project-config").is_some();
                    if !target.format_project {
                        target.project_file = m.get_one::<PathBuf>("fmt-file").cloned().unwrap();
                    }
                }
                opts
            }

            Some(("asm", m)) => {
                let mut opts = Opts {
                    deps_file: m.get_one::<PathBuf>("deps").cloned(),
                    ignore_relative_offset_errors: m.contains_id("ignore-relative-offset-errors"),
                    project_file: m.get_one::<PathBuf>("project-file").unwrap().clone(),
                    ast_file: m.get_one::<PathBuf>("ast-file").cloned(),
                    ..Default::default()
                };

                if let Some(&size) = m.get_one::<usize>("mem-size") {
                    opts.mem_size = size;
                }
                if let Some(&limit) = m.get_one::<usize>("max-errors") {
                    opts.max_errors = limit;
                }

                if let Some(vals) = m.get_occurrences("set") {
                    let vals: Vec<Vec<&String>> = vals.map(Iterator::collect).collect();
                    for x in vals {
                        opts.vars
                            .set_var(x.first().unwrap().as_str(), x.get(1).unwrap().as_str())
                    }
                }
                vec![opts]
            }
            _ => {
                panic!()
            }
        };

        // Global opts
        let verbose = match orig_matches.get_count("verbose") {
            0 => Verbosity::Silent,
            1 => Verbosity::Normal,
            2 => Verbosity::Info,
            3 => Verbosity::Interesting,
            _ => Verbosity::Debug,
        };
        let verbose_errors = orig_matches.get_flag("verbose-errors");
        let no_async = *orig_matches.get_one("no-async").unwrap();

        for opts in &mut opts {
            opts.verbose = verbose;
            opts.verbose_errors = verbose_errors;
            opts.no_async = no_async;
            opts.update_vars();
            let _ = opts.update_paths();
        }

        Ok(opts)
    }
}

fn no_cache_arg() -> Arg {
    Arg::new("no-cache")
        .long("no-cache")
        .visible_alias("no-ir-cache")
        .action(ArgAction::SetTrue)
        .conflicts_with_all(["ast-cache", "ir-cache"])
        .help("Skip reading and writing the persistent frontend cache")
}

fn ir_cache_arg() -> Arg {
    Arg::new("ir-cache")
        .long("ir-cache")
        .action(ArgAction::SetTrue)
        .conflicts_with("ast-cache")
        .help("Require file IR mode with caching (automatic on supported targets)")
}

fn file_ir_arg() -> Arg {
    Arg::new("file-ir")
        .long("file-ir")
        .action(ArgAction::SetTrue)
        .conflicts_with("ast-cache")
        .help("Lower files in memory without the default disk cache")
}

fn ast_cache_arg() -> Arg {
    Arg::new("ast-cache")
        .long("ast-cache")
        .action(ArgAction::SetTrue)
        .help("Cache parsed 6502/6800/6809/Z80/68000/JRISC files in .gazm (trusted projects only)")
}

fn make_config_file_arg() -> Arg {
    Arg::new("config-file")
        .help("load config file")
        // .multiple_values(false)
        .index(1)
        .required(false)
        .default_value("gazm.toml")
}

////////////////////////////////////////////////////////////////////////////////

// The test command uses --trace for CPU steps rather than a trace file.
fn trace_arg() -> Arg {
    Arg::new("trace-file")
        .long("trace")
        .value_parser(PathBufValueParser::new())
        .help("Write a Perfetto/Chrome trace (requires --features chrome-trace)")
}

pub fn parse_command_line() -> ArgMatches {
    command().get_matches()
}
pub(super) fn command() -> Command {
    use super::styling::{get_banner, get_styles};

    Command::new(clap::crate_name!())
        .styles(get_styles())
        .about(get_banner())
        .author(clap::crate_authors!(" : "))
        .version(clap::crate_version!())
        .arg(
            Arg::new("verbose-errors")
                .long("verbose-errors")
                .alias("verbose_errors")
                .help("Show extended explanations and examples for errors")
                .short('e')
                .global(true)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("verbose")
                .long("verbose")
                .help("Verbose mode")
                .global(true)
                .action(ArgAction::Count)
                .short('v'),
        )
        .arg(
            Arg::new("no-async")
                .action(ArgAction::SetTrue)
                .global(true)
                .long("no-async")
                .help("Lex and parse source files serially"),
        )
        .arg(trace_arg())
        .arg(
            Arg::new("timings-file")
                .long("timings")
                .global(true)
                .value_parser(PathBufValueParser::new())
                .help("Append per-target timing records as JSONL"),
        )
        .subcommand_required(true)
        .subcommand(agent::explain_command())
        .subcommand(agent::test_command())
        .subcommand(
            Command::new("new")
                .about("Create a project from a built-in machine example")
                .arg(
                    Arg::new("list")
                        .long("list")
                        .action(ArgAction::SetTrue)
                        .conflicts_with_all(["project", "system"])
                        .help("List available systems"),
                )
                .arg(
                    Arg::new("project")
                        .value_name("PROJECT")
                        .required_unless_present("list")
                        .value_parser(PathBufValueParser::new())
                        .help("New project directory"),
                )
                .arg(
                    Arg::new("system")
                        .value_name("SYSTEM")
                        .required_unless_present("list")
                        .help("Machine identifier, e.g. wms/stargate"),
                ),
        )
        .subcommand(
            Command::new("build")
                .arg(ast_cache_arg())
                .arg(file_ir_arg())
                .arg(ir_cache_arg())
                .arg(no_cache_arg())
                .arg(trace_arg())
                .about("build using the config file")
                .arg(make_config_file_arg()),
        )
        .subcommand(
            Command::new("check")
                .arg(ast_cache_arg())
                .arg(file_ir_arg())
                .arg(ir_cache_arg())
                .arg(no_cache_arg())
                .arg(trace_arg())
                .about("Check syntax using the config file")
                .arg(make_config_file_arg()),
        )
        .subcommand(
            Command::new("lsp")
                .arg(trace_arg())
                .about("Launch LSP using config file")
                .arg(make_config_file_arg()),
        )
        .subcommand(
            Command::new("fmt")
                .arg(trace_arg())
                .about("Format a Gazm source file or project in place")
                .arg(
                    Arg::new("fmt-file")
                        .value_parser(PathBufValueParser::new())
                        .help("source file to format")
                        .required_unless_present("project-config")
                        .index(1),
                )
                .arg(
                    Arg::new("project-config")
                        .long("project")
                        .value_parser(PathBufValueParser::new())
                        .help("format the project sources declared by this config file")
                        .conflicts_with("fmt-file"),
                )
                .arg(
                    Arg::new("config-file")
                        .long("config")
                        .value_parser(PathBufValueParser::new())
                        .default_value("gazm.toml")
                        .help("Gazm configuration file"),
                ),
        )
        .subcommand(
            Command::new("asm")
                .arg(trace_arg())
                .about("Assemble using command line switches")
                .arg(
                    Arg::new("project-file")
                        .value_parser(PathBufValueParser::new())
                        .required(true),
                )
                .arg(
                    Arg::new("ignore-relative-offset-errors")
                        .long("ignore-relative-offset-errors")
                        .help("ignore relative offset errors"),
                )
                .arg(
                    Arg::new("deps")
                        .value_parser(PathBufValueParser::new())
                        .long("deps")
                        .help("Write a Makefile compatible deps file")
                        .num_args(1),
                )
                .arg(
                    Arg::new("set")
                        .long("set")
                        .value_names(["var", "value"])
                        .help("Set a value"),
                )
                .arg(
                    Arg::new("max-errors")
                        .default_value("5")
                        .help("Maxium amount of non fatal errors allowed before failing")
                        .long("max-errors")
                        .num_args(1)
                        .value_parser(value_parser!(usize))
                        .short('m'),
                )
                .arg(
                    Arg::new("ast-file")
                        .value_parser(PathBufValueParser::new())
                        .help("Output AST")
                        .long("ast-file")
                        .num_args(1),
                )
                .arg(
                    Arg::new("lst-file")
                        .value_parser(PathBufValueParser::new())
                        .help("Output list file")
                        .long("lst-file")
                        .short('l')
                        .num_args(1),
                )
                .arg(
                    Arg::new("mem-size")
                        .value_parser(value_parser!(usize))
                        .default_value("65536")
                        .help("Size of output binary")
                        .long("mem-size")
                        .num_args(1),
                ),
        )
        .subcommand(agent::manual::command())
}
