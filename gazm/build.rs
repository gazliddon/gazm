#![allow(unused_macros)]

use anyhow::{Context, Result};
use glob::glob;
use makehelp::*;
use std::env;
use std::fs::File;
use std::io::Write;
use std::path::Path;

macro_rules! p {
    ($($tokens: tt)*) => {
        println!("cargo:warning={}", format!($($tokens)*))
    }
}

pub fn main() -> Result<()> {
    use helpentry::*;
    println!("cargo:rerun-if-env-changed=GAZM_REVISION");
    if let Ok(rev) = env::var("GAZM_REVISION") {
        println!("cargo:rustc-env=GAZM_REVISION={rev}");
    } else if let Ok(output) = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
    {
        if output.status.success() {
            println!(
                "cargo:rustc-env=GAZM_REVISION={}",
                String::from_utf8_lossy(&output.stdout).trim()
            );
            println!("cargo:rerun-if-changed=../.git/HEAD");
            if let Ok(head) = std::fs::read_to_string("../.git/HEAD") {
                if let Some(reference) = head.trim().strip_prefix("ref: ") {
                    println!("cargo:rerun-if-changed=../.git/{reference}");
                }
            }
        }
    }
    let out_dir = env::var("OUT_DIR").context("Trying to get OUTDIR var")?;
    println!("cargo:rerun-if-changed=assets/help");
    println!("cargo:rerun-if-changed=assets/examples");
    pack_examples(Path::new(&out_dir))?;
    let dest_path = Path::new(&out_dir).join("helptext.rs");

    let all: Result<Vec<HelpEntry>> = glob("assets/help/**/*.md")?
        .map(|file| HelpEntry::new(file?))
        .collect();
    let text = gencode::generate_rust_code(&all?);

    let mut f = File::create(dest_path)?;
    f.write_all(text.as_bytes())?;

    Ok(())
}

/// A machine is an ordinary buildable project. Pack only its source inputs,
/// so local builds, snapshots and emulator settings never enter the binary.
fn pack_examples(out: &Path) -> Result<()> {
    use std::collections::BTreeMap;
    use std::fs;
    let root = Path::new("assets/examples");
    let mut index = File::create(out.join("examples.rs"))?;
    writeln!(index, "&[")?;
    for (i, config) in glob("assets/examples/*/*/gazm.toml")?.enumerate() {
        let config = config?;
        let dir = config.parent().context("Missing project directory")?;
        let id = dir.strip_prefix(root)?.to_string_lossy().replace('\\', "/");
        let mut files = BTreeMap::new();
        for pattern in [
            "gazm.toml",
            "*.md",
            ".gitignore",
            "src/**/*",
            "docs/**/*",
            "tests/**/*",
        ] {
            for entry in glob(&format!(
                "{}/{pattern}",
                glob::Pattern::escape(&dir.to_string_lossy())
            ))? {
                let path = entry?;
                if path.is_file() {
                    let name = path.strip_prefix(dir)?.to_string_lossy().replace('\\', "/");
                    // Nested example projects may have been built in place.
                    // Their generated ROMs, test state and MAME files are local.
                    if name.starts_with("tests/")
                        && name.split('/').any(|part| {
                            matches!(part, "roms" | "build" | "cfg" | "nvram" | "snap" | "sta")
                        })
                    {
                        continue;
                    }
                    let text =
                        fs::read_to_string(&path).with_context(|| path.display().to_string())?;
                    files.insert(name, text);
                }
            }
        }
        let bytes = miniz_oxide::deflate::compress_to_vec(&serde_json::to_vec(&files)?, 9);
        fs::write(out.join(format!("example-{i}.deflate")), bytes)?;
        writeln!(index, r#"({id:?}, include_bytes!("example-{i}.deflate")),"#)?;
    }
    writeln!(index, "]")?;
    Ok(())
}
