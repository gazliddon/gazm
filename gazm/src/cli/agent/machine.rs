use super::{
    suite::{assemble, quote},
    *,
};
use std::{fs, process};

pub(super) fn options(cmd: Command) -> Command {
    cmd.arg(
        Arg::new("frames")
            .long("frames")
            .requires("machine")
            .value_parser(clap::value_parser!(u32).range(1..))
            .help("Run a custom machine scenario for N game frames"),
    )
    .arg(event(
        "input",
        "CONTROL@START..END",
        "Hold a control after START until END",
    ))
    .arg(event(
        "expect",
        "SYMBOL=BYTE@FRAME",
        "Check a byte of machine memory",
    ))
    .arg(event("snapshot", "FRAME", "Save a PNG at this game frame"))
}

fn event(id: &'static str, syntax: &'static str, help: &'static str) -> Arg {
    Arg::new(id)
        .long(id)
        .value_name(syntax)
        .help(help)
        .requires("frames")
        .action(ArgAction::Append)
}

// Keep the runner protocol line-oriented so embedded Lua needs no JSON library.
fn scenario(args: &ArgMatches, frames: u32) -> Result<(String, String)> {
    let mut script = format!("frames {frames}\n");
    let mut rerun = format!("gazm test --machine --frames {frames}");
    let frame = |s: &str| -> Result<u32> {
        let n = s.parse::<u32>().context("Expected a frame number")?;
        ensure!((1..=frames).contains(&n), "Frame {n} outside 1..={frames}");
        Ok(n)
    };
    let name = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    for key in ["input", "expect", "snapshot"] {
        for value in args.get_many::<String>(key).into_iter().flatten() {
            rerun.push_str(&format!(" --{key} {}", quote(value)));
            match key {
                "input" => {
                    let (control, span) = value.split_once('@').context("Use --input up@10..15")?;
                    let (start, end) = span.split_once("..").context("Use START..END")?;
                    let (start, end) = (frame(start)?, frame(end)?);
                    ensure!(name(control) && start < end, "Invalid input {value}");
                    script.push_str(&format!("input {control} {start} {end}\n"));
                }
                "expect" => {
                    let (test, at) = value.split_once('@').context("Use --expect score=1@122")?;
                    let (symbol, byte) = test.split_once('=').context("Use SYMBOL=BYTE")?;
                    ensure!(name(symbol), "Invalid symbol {symbol}");
                    let byte = byte
                        .parse::<u8>()
                        .context("Expected a decimal byte (0..255)")?;
                    script.push_str(&format!("expect {symbol} {byte} {}\n", frame(at)?));
                }
                _ => script.push_str(&format!("snapshot {}\n", frame(value)?)),
            }
        }
    }
    Ok((script, rerun))
}

pub(super) fn run(args: &ArgMatches, json: bool) -> Result<bool> {
    ensure!(
        Path::new("tests/play.sh").is_file(),
        "Missing tests/play.sh"
    );
    let frames = args.get_one::<u32>("frames").copied();
    let (script, rerun) = match frames {
        Some(n) => scenario(args, n)?,
        None => (String::new(), "gazm test --machine".to_owned()),
    };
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
        let mut runner = process::Command::new("sh");
        runner.env_remove("GAZM_TEST_SCENARIO");
        if frames.is_some() {
            let path = "build/gazm-test-scenario.txt";
            fs::write(path, script)?;
            runner.env("GAZM_TEST_SCENARIO", path);
        }
        runner
            .arg("tests/play.sh")
            .env("GAZM_TEST_SYMBOLS", "build/gazm-test-symbols.tsv")
            .output()?
    } else {
        build
    };
    let mut ok = output.status.success();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if let Some(n) = frames {
        let marker = format!("PASS frames={n}");
        if ok && !stdout.lines().any(|line| line == marker) {
            ok = false;
            stderr.push_str("tests/play.sh did not confirm the requested scenario. Check runner support for GAZM_TEST_SCENARIO.\n");
        }
    }
    let snapshots: Vec<_> = stdout
        .lines()
        .filter_map(|l| l.strip_prefix("SNAP "))
        .collect();
    if json {
        println!(
            "{}",
            json!({"ok":ok,"stdout":stdout,"stderr":stderr,"rerun":rerun,"frames":frames,"snapshots":snapshots})
        )
    } else {
        print!("{stdout}");
        eprint!("{stderr}");
    }
    Ok(ok)
}
