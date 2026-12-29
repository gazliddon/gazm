use super::{case, cpu::Execution, *};
use crate::{assembler::Assembler, cpukind::CpuKind, error::GazmErrorKind};
use serde_json::Value;
use std::{collections::BTreeSet, fs};

pub(super) fn assemble(opts: Opts) -> Result<Assembler> {
    let mut asm = Assembler::new(opts).map_err(anyhow::Error::msg)?;
    if let Err(e) = asm.assemble() {
        let diagnostics = match e {
            GazmErrorKind::Diagnostics(bag) => bag.into_vec(),
            GazmErrorKind::Diagnostic(d) => vec![d],
            _ => return Err(anyhow::anyhow!("{e}")),
        };
        anyhow::bail!(
            "{}",
            diagnostics
                .iter()
                .map(|d| format!(
                    "{}:{}:{} {}",
                    d.file.display(),
                    d.position.line() + 1,
                    d.position.col() + 1,
                    d.message
                ))
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
    Ok(asm)
}

fn source(asm: &Assembler, pc: u16) -> Option<String> {
    let m = asm.asm_out.source_map.get_mapping(usize::from(pc))?;
    let file = asm.sources().get_source_file_from_id(m.file_id).ok()?;
    let path = file.file.strip_prefix(&asm.cwd).unwrap_or(&file.file);
    Some(format!(
        "{}:{} {}",
        path.display(),
        m.line + 1,
        file.get_line(m.line)?.trim()
    ))
}

pub(super) fn quote(name: &str) -> String {
    format!("'{}'", name.replace('\'', "'\"'\"'"))
}

pub(super) fn test_pattern(target: &str) -> Result<String> {
    ensure!(
        !matches!(target, "." | ".." | "")
            && target
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c)),
        "Invalid test target name"
    );
    let pattern = if target == "main" {
        "tests/*.test.gazm".into()
    } else {
        format!("tests/{target}/*.test.gazm")
    };
    Ok(pattern)
}

pub(super) fn load_cases(pattern: &str) -> Result<(Vec<case::Case>, BTreeSet<String>)> {
    let mut cases = vec![];
    let mut names = BTreeSet::new();
    for file in glob::glob(pattern)? {
        for test in case::read(&file?)? {
            ensure!(
                names.insert(test.name.clone()),
                "Duplicate test {}",
                test.name
            );
            cases.push(test);
        }
    }
    Ok((cases, names))
}

pub(super) fn check_flat(asm: &Assembler) -> Result<()> {
    ensure!(
        !asm.asm_out
            .source_map
            .mappings
            .iter()
            .any(|m| m.mem_range != m.physical_mem_range),
        "Routine tests require a flat address space"
    );
    Ok(())
}

pub fn run(args: &ArgMatches) -> Result<bool> {
    let json = args.get_flag("json");
    if args.get_flag("machine") {
        return machine::run(args, json);
    }
    let opts = project(args)?;
    ensure!(
        matches!(opts.cpu, CpuKind::Cpu6809 | CpuKind::Cpu6800),
        "Routine tests support the 6809 and 6800"
    );
    let target = opts.target_name.as_deref().unwrap_or("main");
    let pattern = test_pattern(target)?;
    let state = format!("build/gazm-failed-{target}.json");
    let mut failed: BTreeSet<String> = if Path::new(&state).exists() {
        serde_json::from_slice(&fs::read(&state)?)?
    } else {
        BTreeSet::new()
    };
    let filter = args
        .get_one::<String>("filter")
        .map(|s| s.to_lowercase())
        .unwrap_or_default();
    let (cases, names) = load_cases(&pattern)?;
    let cases = cases
        .into_iter()
        .filter(|test| {
            test.name.to_lowercase().contains(&filter)
                && (!args.get_flag("failed") || failed.contains(&test.name))
        })
        .collect::<Vec<_>>();
    ensure!(!cases.is_empty(), "No tests matched in {pattern}");
    if args.get_flag("list") {
        let names: Vec<_> = cases.iter().map(|c| &c.name).collect();
        if json {
            println!("{}", json!({"ok":true,"tests":names}))
        } else {
            for n in names {
                println!("{n}")
            }
        }
        return Ok(true);
    }
    failed.retain(|name| names.contains(name));
    let asm = assemble(opts)?;
    check_flat(&asm)?;
    let profile = args.get_flag("profile");
    let trace = args.get_flag("trace");
    let mut reports = Vec::new();
    let mut failures = 0;
    for case in &cases {
        let mut exec = Execution::new(&asm.get_binary().data);
        if profile {
            exec.profile = Some(Default::default());
        }
        let result = case.execute(&asm, &mut exec, trace);
        let ok = result.is_ok();
        let error = result.err().map(|e| format!("{}: {e:#}", case.location));
        let mut rerun = format!("gazm test {} --trace", quote(&case.name));
        if let Some(t) = args.get_one::<String>("target") {
            rerun.push_str(&format!(" --target {}", quote(t)));
        }
        if ok {
            failed.remove(&case.name);
        } else {
            failures += 1;
            failed.insert(case.name.clone());
        }
        let writes:Vec<_>=exec.bus.writes.iter().take(64).map(|(&addr,&pc)|json!({"address":addr,"pc":pc,"value":exec.bus.bytes[addr as usize]})).collect();
        let steps: Vec<Value> = exec
            .trace
            .iter()
            .map(|&(pc, cycles)| json!({"pc":pc,"cycles":cycles,"source":source(&asm,pc)}))
            .collect();
        let hotspots = super::profile::rows(&asm, &exec);
        if json {
            let mut report = json!({"name":case.name,"location":case.location,"ok":ok,"cycles":exec.cycles,"stack_used":exec.stack_used,"error":error,"rerun":rerun,"writes":writes,"write_count":exec.bus.writes.len(),"trace":steps});
            if profile {
                report["profile"] = json!(hotspots);
            }
            reports.push(report);
        } else {
            println!(
                "{} {} ({} cycles, {} stack bytes)",
                if ok { "PASS" } else { "FAIL" },
                case.name,
                exec.cycles,
                exec.stack_used
            );
            for ((pc, cycles), step) in exec.trace.iter().zip(&steps) {
                println!(
                    "  ${pc:04X} +{cycles}  {}",
                    step["source"].as_str().unwrap_or("")
                );
            }
            for row in hotspots.iter().take(12) {
                println!(
                    "  ${:04X} {:>7} cycles {:>6} hits  {}:{}  {}",
                    row.pc,
                    row.cycles,
                    row.hits,
                    row.file
                        .as_ref()
                        .map(|f| f.strip_prefix(&asm.cwd).unwrap_or(f).display().to_string())
                        .unwrap_or_default(),
                    row.line.unwrap_or_default(),
                    row.source.as_deref().unwrap_or_default()
                );
                if let Some(hint) = &row.suggestion {
                    println!("    {hint}");
                }
            }
            if let Some(message) = error {
                println!("  {message}");
                for (&addr, &pc) in exec.bus.writes.iter().take(8) {
                    println!(
                        "  ${addr:04X} = ${:02X}  {}",
                        exec.bus.bytes[addr as usize],
                        source(&asm, pc).unwrap_or_default()
                    );
                }
                println!("  Rerun with {rerun}");
            }
        }
    }
    if !failed.is_empty() || Path::new(&state).exists() {
        fs::create_dir_all("build")?;
        fs::write(state, serde_json::to_vec(&failed)?)?;
    }
    if json {
        println!(
            "{}",
            json!({"ok":failures==0,"passed":cases.len()-failures,"failed":failures,"tests":reports})
        );
    } else {
        println!("{} passed, {failures} failed", cases.len() - failures);
    }
    Ok(failures == 0)
}
