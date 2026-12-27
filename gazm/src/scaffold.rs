use anyhow::{bail, Context, Result};
use clap::ArgMatches;
use std::{
    collections::BTreeMap,
    fs,
    path::{Component, Path, PathBuf},
};

static EXAMPLES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/examples.rs"));

pub fn run(args: &ArgMatches) -> Result<()> {
    if args.get_flag("list") {
        for (id, _) in EXAMPLES {
            println!("{id}");
        }
        return Ok(());
    }
    let dest = args
        .get_one::<PathBuf>("project")
        .context("Missing project")?;
    let system = args.get_one::<String>("system").context("Missing system")?;
    let Some((_, packed)) = EXAMPLES.iter().find(|(id, _)| *id == system) else {
        let choices: Vec<_> = EXAMPLES
            .iter()
            .map(|(id, _)| *id)
            .filter(|id| id.split('/').next() == Some(system))
            .collect();
        if !choices.is_empty() {
            bail!("Choose a {system} machine from {}", choices.join(", "));
        }
        bail!("Unknown system '{system}'. Run gazm new --list to see available systems.");
    };
    create(dest, packed)?;
    println!(
        "Created {system} project in {}\nRun gazm build {:?} to assemble it.",
        dest.display(),
        dest.join("gazm.toml")
    );
    Ok(())
}

fn create(dest: &Path, packed: &[u8]) -> Result<()> {
    let name = dest
        .file_name()
        .and_then(|s| s.to_str())
        .context("Expected a project directory name")?;
    let bytes = miniz_oxide::inflate::decompress_to_vec(packed)
        .map_err(|_| anyhow::anyhow!("Invalid embedded project"))?;
    let mut files: BTreeMap<String, String> = serde_json::from_slice(&bytes)?;
    let config = files.get_mut("gazm.toml").context("Missing gazm.toml")?;
    let mut table: toml::Table = toml::from_str(config)?;
    if let Some(project) = table.get_mut("project").and_then(toml::Value::as_table_mut) {
        project.insert("name".into(), toml::Value::String(name.into()));
        *config = toml::to_string_pretty(&table)?;
    }
    // Claim a new directory exclusively. Never merge into an existing project.
    fs::create_dir(dest)
        .with_context(|| format!("Cannot create project directory {}", dest.display()))?;
    for (relative, text) in files {
        let path = Path::new(&relative);
        if !path.components().all(|c| matches!(c, Component::Normal(_))) {
            bail!("Invalid template path {relative}");
        }
        let file = dest.join(path);
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(&file, text).with_context(|| format!("Cannot write {}", file.display()))?;
    }
    Ok(())
}
