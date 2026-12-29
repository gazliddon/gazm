// The rich diagnostic error kind is large by design; see lib.rs.
#![allow(clippy::result_large_err)]
mod dependencies;
mod scaffold;

use gazm::{
    assembler::Assembler,
    cli::{parse_command_line, styling::get_banner, styling::get_title},
    error::{ErrorCollectorTrait, GazmErrorKind},
    messages::{self, format_count, format_duration, TimingReport},
    opts::{BuildType, Opts},
    status_mess,
};
use serde::Serialize;
use std::io::Write;

fn stage_time(report: &TimingReport, name: &str) -> Option<std::time::Duration> {
    report
        .stages
        .iter()
        .find(|(stage, _)| stage.starts_with(name))
        .map(|(_, duration)| *duration)
}

#[cfg(feature = "frontend-profile")]
fn print_frontend(batches: &[gazm::frontend::profile::Batch]) {
    use gazm::frontend::profile::FileProfile;
    if batches.is_empty() {
        return;
    }
    let files = batches.iter().flat_map(|b| &b.files);
    let count = |get: fn(&FileProfile) -> usize| files.clone().map(get).sum::<usize>();
    eprintln!(
        "         Frontend ({} tokens, {} node adds, {} intern calls)",
        count(|f| f.tokens),
        count(|f| f.node_adds),
        count(|f| f.intern_calls)
    );
    for batch in batches {
        if let Some(last) = batch.files.iter().max_by_key(|f| f.end_ns) {
            let path = std::path::Path::new(&last.file);
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            eprintln!(
                "           {:>3} files  {:>8.3} ms wall  last finished {name} ({:.3} ms)",
                batch.files.len(),
                batch.wall_ns as f64 / 1e6,
                (last.end_ns - last.start_ns) as f64 / 1e6
            );
        }
    }
    eprintln!("         Summed file times (parallel jobs overlap)");
    let show = |label: &str, get: fn(&FileProfile) -> u64| {
        let ns = files.clone().map(get).sum::<u64>();
        eprintln!("           {label:<26} {:>8.3} ms", ns as f64 / 1e6);
    };
    show("Read / byte cache", |f| f.read_ns);
    show("UTF-8 validation", |f| f.utf8_ns);
    show("Source setup + index", |f| f.source_ns);
    show("Lexer + token positions", |f| f.lex_ns);
    show("Streaming lex + parse", |f| f.streaming_ns);
    show("Arena setup + finish", |f| {
        f.arena_setup_ns + f.arena_finish_ns
    });
    show("Parse incl. AST + names", |f| f.parse_ns);
    show("Include scan", |f| f.includes_ns);
}

fn print_timing_report(rows: &[(Opts, TimingReport)]) {
    // The timing table is the `-v` output; without `-v` the build is
    // silent apart from the final "All done" line.
    let verbose = rows
        .first()
        .is_some_and(|(opts, _)| opts.verbose as u8 >= messages::Verbosity::Normal as u8);
    if !verbose || rows.is_empty() || rows.iter().all(|(_, report)| report.stages.is_empty()) {
        return;
    }
    eprintln!(" INFO Timing");
    eprintln!(
        "       {:<12} {:>5} {:>10} {:>10} {:>10} {:>10} {:>10} {:>10} {:>10} {:>10}",
        "Target",
        "Files",
        "Lines",
        "Cache",
        "Rate",
        "Lexing",
        "Semantic",
        "Compile",
        "Writing",
        "Total"
    );
    for (opts, report) in rows {
        let target = opts.target_name.as_deref().unwrap_or("target");
        let lexing = stage_time(report, "Lexing");
        let semantic = stage_time(report, "Semantic analysis");
        let compile = stage_time(report, "Compiling");
        let writing = stage_time(report, "Writing files");
        let total: std::time::Duration = report.stages.iter().map(|(_, time)| *time).sum();
        let rate = lexing
            .filter(|time| time.as_secs_f64() > 0.0)
            .map(|time| {
                format!(
                    "{:.1}k/s",
                    report.source_lines as f64 / time.as_secs_f64() / 1_000.0
                )
            })
            .unwrap_or_else(|| "-".into());
        eprintln!(
            "       {:<12} {:>5} {:>10} {:>10} {:>10} {:>10} {:>10} {:>10} {:>10} {:>10}",
            target,
            format_count(report.source_files),
            format_count(report.source_lines),
            format!("{}/{}", report.token_cache_hits, report.token_cache_misses),
            rate,
            lexing.map(format_duration).unwrap_or_else(|| "-".into()),
            semantic.map(format_duration).unwrap_or_else(|| "-".into()),
            compile.map(format_duration).unwrap_or_else(|| "-".into()),
            writing.map(format_duration).unwrap_or_else(|| "-".into()),
            format_duration(total)
        );
        eprintln!("       {target} ({} plan entries)", report.plan_entries);
        if opts.ir_cache {
            eprintln!(
                "         Disk IR hits: {}/{}",
                report.ir_cache_hits, report.token_cache_misses
            );
        }
        if opts.ast_cache {
            eprintln!(
                "         Disk AST hits: {}/{}",
                report.ast_cache_hits, report.token_cache_misses
            );
        }
        for (name, time) in &report.stages {
            if matches!(name.as_str(), "Clone root" | "AST conversion" | "Lookup") {
                eprintln!("         {name:<28} {}", format_duration(*time));
            }
        }
        #[cfg(feature = "frontend-profile")]
        print_frontend(&report.frontend);
        for (name, time) in &report.phases {
            eprintln!("         {name:<28} {}", format_duration(*time));
        }
    }
}

#[derive(Serialize)]
struct TimingRecord<'a> {
    timestamp_unix_ms: u128,
    target: &'a str,
    source_files: usize,
    source_lines: usize,
    ast_cache_hits: usize,
    ir_cache_hits: usize,
    token_cache_hits: usize,
    token_cache_misses: usize,
    lexing_ms: Option<f64>,
    semantic_ms: Option<f64>,
    compile_ms: Option<f64>,
    writing_ms: Option<f64>,
    plan_entries: usize,
    #[cfg(feature = "frontend-profile")]
    frontend: &'a [gazm::frontend::profile::Batch],
    phases_ms: std::collections::BTreeMap<&'static str, f64>,
    total_ms: f64,
}

fn append_timing_history(
    path: &std::path::Path,
    rows: &[(Opts, TimingReport)],
) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    for (opts, report) in rows {
        if report.stages.is_empty() {
            continue;
        }
        let duration_ms =
            |name: &str| stage_time(report, name).map(|duration| duration.as_secs_f64() * 1_000.0);
        let total_ms = report
            .stages
            .iter()
            .map(|(_, duration)| duration.as_secs_f64())
            .sum::<f64>()
            * 1_000.0;
        let record = TimingRecord {
            timestamp_unix_ms: timestamp,
            target: opts.target_name.as_deref().unwrap_or("target"),
            source_files: report.source_files,
            source_lines: report.source_lines,
            ast_cache_hits: report.ast_cache_hits,
            ir_cache_hits: report.ir_cache_hits,
            token_cache_hits: report.token_cache_hits,
            token_cache_misses: report.token_cache_misses,
            lexing_ms: duration_ms("Lexing"),
            semantic_ms: duration_ms("Semantic analysis"),
            compile_ms: duration_ms("Compiling"),
            writing_ms: duration_ms("Writing files"),
            plan_entries: report.plan_entries,
            #[cfg(feature = "frontend-profile")]
            frontend: &report.frontend,
            phases_ms: report
                .phases
                .iter()
                .map(|(&name, time)| (name, time.as_secs_f64() * 1000.0))
                .chain(
                    [
                        ("clone_root", "Clone root"),
                        ("ast_conversion", "AST conversion"),
                        ("lookup", "Lookup"),
                    ]
                    .into_iter()
                    .filter_map(|(key, stage)| duration_ms(stage).map(|ms| (key, ms))),
                )
                .collect(),
            total_ms,
        };
        serde_json::to_writer(&mut file, &record).map_err(std::io::Error::other)?;
        file.write_all(b"\n")?;
    }
    Ok(())
}

/// A one-shot build can release syntax while the output writer uses the
/// binary, source files and symbols. Library callers retain their full AST.
fn write_batch_outputs(mut asm: Assembler) -> Result<(), GazmErrorKind> {
    if asm.opts.ast_file.is_some() || asm.opts.no_async || rayon::current_num_threads() == 1 {
        return asm.write_outputs();
    }

    // The token cache and assembly AST share file trees. Release both on
    // one worker, keeping diagnostics and timing on the target thread.
    // The scope joins the cleanup job even when a write fails.
    let tokens = std::mem::take(&mut asm.token_store.tokens);
    let ast = asm.asm_out.ast.take();
    rayon::in_place_scope(|scope| {
        scope.spawn(move |_| drop((tokens, ast)));
        asm.write_outputs()
    })
}

fn do_build(opts: &Opts) -> Result<(), GazmErrorKind> {
    match opts.build_type {
        BuildType::Format => {
            let project_path = if let Some(dir) = &opts.assemble_dir {
                dir.join(&opts.project_file)
            } else {
                opts.project_file.clone()
            };
            status_mess!("Formatting {}", project_path.to_string_lossy());
            if opts.format_project {
                gazm::fmt::format_project(&project_path, opts)?;
            } else {
                gazm::fmt::format_file(&project_path, opts)?;
            }
        }

        BuildType::Lsp => {
            unreachable!("LSP is dispatched once for all configured targets")
        }

        // Build of check to see if build is okay
        BuildType::Build | BuildType::Check => {
            let target_name = opts.target_name.as_deref().unwrap_or_else(|| {
                opts.project_file
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .unwrap_or("target")
            });
            let target_span = tracing::info_span!("target", name = target_name, cpu = ?opts.cpu);
            let _target_guard = target_span.enter();

            // LSP and explain use the library default and retain the index.
            let mut batch = opts.clone();
            batch.configure_batch();
            let asm = Assembler::assemble_once(batch)?;

            if opts.build_type == BuildType::Build {
                write_batch_outputs(asm)?;
            }
        }
    };

    Ok(())
}

type TargetResult = (Opts, Result<(), GazmErrorKind>, String, TimingReport);

fn run_target(opts: Opts) -> TargetResult {
    let (ret, output, timing) = messages::capture(|| do_build(&opts));
    (opts, ret, output, timing)
}

// A scheduling hint only. The assembler resolves paths and reports errors.
fn root_size(opts: &Opts) -> u64 {
    let Ok(file) = opts.expand_path(&opts.project_file) else {
        return 0;
    };
    let path = match &opts.assemble_dir {
        Some(dir) => dir.join(file),
        None => file,
    };
    path.metadata().map_or(0, |meta| meta.len())
}

fn run_targets(opts: Vec<Opts>) -> Vec<TargetResult> {
    use rayon::prelude::*;

    if opts.len() < 2 || !matches!(opts[0].build_type, BuildType::Build | BuildType::Check) {
        return opts.into_iter().map(run_target).collect();
    }

    // Targets, included files and metadata jobs share the same worker budget.
    let workers = rayon::current_num_threads();
    if workers == 1 || opts.len() <= workers {
        return opts.into_par_iter().map(run_target).collect();
    }

    // When some targets must wait, give large roots a head start. Restore
    // configuration order before printing diagnostics and writing timings.
    let mut jobs: Vec<_> = opts.into_iter().enumerate().collect();
    jobs.sort_by_cached_key(|(_, opts)| std::cmp::Reverse(root_size(opts)));
    let mut results: Vec<_> = jobs
        .into_par_iter()
        .map(|(index, opts)| (index, run_target(opts)))
        .collect();
    results.sort_unstable_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let matches = parse_command_line();
    if let Some((command @ ("explain" | "test"), args)) = matches.subcommand() {
        let status = gazm::cli::agent::run(command, args);
        if status != 0 {
            std::process::exit(status);
        }
        return Ok(());
    }
    if let Some(args) = matches.subcommand_matches("docs") {
        gazm::cli::agent::manual::build(args)?;
        return Ok(());
    }
    if let Some(args) = matches.subcommand_matches("new") {
        scaffold::run(args)?;
        return Ok(());
    }
    let trace_file = matches
        .get_one::<std::path::PathBuf>("trace-file")
        .or_else(|| {
            matches
                .subcommand()?
                .1
                .get_one::<std::path::PathBuf>("trace-file")
        })
        .cloned();
    let timings_file = matches
        .get_one::<std::path::PathBuf>("timings-file")
        .cloned();

    let launch_dir = std::env::current_dir()?;
    let mut opts = Opts::from_arg_matches(matches)?;
    for target in &mut opts {
        target.launch_dir = Some(launch_dir.clone());
    }

    let is_lsp = opts.first().is_some_and(|o| o.build_type == BuildType::Lsp);
    let mut _trace_guard = None;
    if let Some(first) = opts.first() {
        if !is_lsp {
            _trace_guard = messages::init(first, trace_file.as_deref());
        }
    }

    if is_lsp {
        gazm::lsp::do_lsp(&opts)?;
        return Ok(());
    }

    if let Some(first) = opts
        .first()
        .filter(|o| matches!(o.build_type, BuildType::Build | BuildType::Check))
    {
        if first.verbose as u8 >= messages::Verbosity::Normal as u8 {
            eprintln!("{}", get_banner());
        } else {
            eprintln!("{}", get_title());
        }
    }

    let started = std::time::Instant::now();
    let results = if matches!(
        opts.first().map(|o| &o.build_type),
        Some(BuildType::Build | BuildType::Check)
    ) && opts.iter().any(|o| !o.depends_on.is_empty())
    {
        dependencies::run(opts)?
    } else {
        run_targets(opts)
    };

    let mut failed = false;
    let mut timing_rows = Vec::new();
    for (opts, ret, output, timing) in results {
        eprint!("{output}");
        match ret {
            Err(GazmErrorKind::Diagnostics(diagnostics)) => {
                failed = true;
                for diagnostic in diagnostics.as_slice() {
                    diagnostic.print_pretty(opts.verbose_errors)
                }
            }

            Err(GazmErrorKind::UserErrors(user_errors)) => {
                failed = true;
                for e in user_errors.to_vec() {
                    e.as_ref().print_pretty(opts.verbose_errors)
                }
            }

            Err(GazmErrorKind::Diagnostic(diagnostic)) => {
                failed = true;
                diagnostic.print_pretty(opts.verbose_errors);
            }

            Err(e) => {
                failed = true;
                println!("{e}");
            }

            Ok(..) => {}
        }
        timing_rows.push((opts, timing));
    }

    print_timing_report(&timing_rows);
    if let Some(path) = timings_file {
        if let Err(error) = append_timing_history(&path, &timing_rows) {
            eprintln!(" WARN Unable to write timing history {:?}: {error}", path);
        }
    }

    if failed {
        return Err("one or more targets failed".into());
    }

    use colored::Colorize;
    eprintln!(
        "{} All done in {}",
        "✔".green(),
        format_duration(started.elapsed())
    );

    Ok(())
}

#[cfg(test)]
#[allow(dead_code)]
mod test {
    // use crate::Assembler;
    use std::path::PathBuf;

    use super::*;

    fn make_opts(file_name: &str) -> Opts {
        Opts {
            project_file: PathBuf::from(file_name),
            build_type: BuildType::Check,
            ..Default::default()
        }
    }

    #[test]
    fn circular_include_is_diagnosed() {
        let mut opts = make_opts("assets/test_src/circular_inc.gazm");
        opts.assemble_dir = Some(PathBuf::from("assets/test_src"));
        let mut asm = Assembler::new(opts).unwrap();
        let error = asm.assemble().unwrap_err();
        assert!(error.to_string().contains("Circular include"), "{error:?}");
    }
}
