use super::{case, cpu::Execution, *};
use crate::{assembler::Assembler, cpukind::CpuKind, error::GazmErrorKind};
use serde_json::Value;
use std::{collections::BTreeSet, fs, process};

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

// Machine tests are opt-in. Ordinary tests never execute project shell scripts.
fn machine(args: &ArgMatches, json: bool) -> Result<bool> {
    ensure!(
        Path::new("tests/play.sh").is_file(),
        "Missing tests/play.sh"
    );
    let build = process::Command::new(std::env::current_exe()?)
        .arg("build")
        .output()?;
    let output = if build.status.success() {
        let asm = assemble(project(args)?)?;
        let mut symbols = String::new();
        for sym in asm.get_symbols().symbols().values() {
            if let Some(v) = sym.value {
                symbols.push_str(&format!("{}\t{v}\n", sym.scoped_name()));
            }
        }
        fs::create_dir_all("build")?;
        fs::write("build/gazm-test-symbols.tsv", symbols)?;
        process::Command::new("sh")
            .arg("tests/play.sh")
            .env("GAZM_TEST_SYMBOLS", "build/gazm-test-symbols.tsv")
            .output()?
    } else {
        build
    };
    let ok = output.status.success();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if json {
        println!(
            "{}",
            json!({"ok":ok,"stdout":stdout,"stderr":stderr,"rerun":"gazm test --machine"})
        )
    } else {
        print!("{stdout}");
        eprint!("{stderr}");
    }
    Ok(ok)
}

fn quote(name: &str) -> String {
    format!("'{}'", name.replace('\'', "'\"'\"'"))
}

pub fn run(args: &ArgMatches) -> Result<bool> {
    let json = args.get_flag("json");
    if args.get_flag("machine") {
        return machine(args, json);
    }
    let opts = project(args)?;
    ensure!(
        matches!(opts.cpu, CpuKind::Cpu6809 | CpuKind::Cpu6800),
        "Routine tests support the 6809 and 6800"
    );
    let target = opts.target_name.as_deref().unwrap_or("main");
    ensure!(
        target
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c)),
        "Invalid test target name"
    );
    let pattern = if target == "main" {
        "tests/*.test.gazm".into()
    } else {
        format!("tests/{target}/*.test.gazm")
    };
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
    let mut cases = vec![];
    let mut names = BTreeSet::new();
    for file in glob::glob(&pattern)? {
        for test in case::read(&file?)? {
            ensure!(
                names.insert(test.name.clone()),
                "Duplicate test {}",
                test.name
            );
            if test.name.to_lowercase().contains(&filter)
                && (!args.get_flag("failed") || failed.contains(&test.name))
            {
                cases.push(test);
            }
        }
    }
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
    ensure!(
        !asm.asm_out
            .source_map
            .mappings
            .iter()
            .any(|m| m.mem_range != m.physical_mem_range),
        "Routine tests require a flat address space"
    );
    let trace = args.get_flag("trace");
    let mut reports = Vec::new();
    let mut failures = 0;
    for case in &cases {
        let mut exec = Execution::new(&asm.get_binary().data);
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
        if json {
            reports.push(json!({"name":case.name,"location":case.location,"ok":ok,"cycles":exec.cycles,"stack_used":exec.stack_used,"error":error,"rerun":rerun,"writes":writes,"write_count":exec.bus.writes.len(),"trace":steps}));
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
