#![allow(unused_macros)]

use anyhow::{Context, Result};
use glob::glob;
use makehelp::*;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::{env, path::PathBuf};

macro_rules! p {
    ($($tokens: tt)*) => {
        println!("cargo:warning={}", format!($($tokens)*))
    }
}

pub fn main() -> Result<()> {
    use helpentry::*;
    let out_dir = env::var("OUT_DIR").context("Trying to get OUTDIR var")?;
    println!("cargo:rerun-if-changed=assets/help");
    println!("cargo:rerun-if-changed=assets/examples");
    pack_examples(Path::new(&out_dir))?;
    let dest_path = Path::new(&out_dir).join("helptext.rs");

    let path = PathBuf::from("assets/help/*.md");

    let mut paths = vec![];

    for p in glob(&path.to_string_lossy())
        .expect("trying to glob")
        .flatten()
    {
        paths.push(p)
    }

    let all: Result<Vec<HelpEntry>> = paths.iter().map(HelpEntry::new).collect();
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
