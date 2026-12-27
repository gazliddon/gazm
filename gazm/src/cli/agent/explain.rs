use super::*;
use crate::{cpukind::CpuKind, help};
use std::collections::BTreeMap;

pub fn run(args: &ArgMatches) -> Result<bool> {
    let cpu = match args.get_one::<String>("cpu").map(String::as_str) {
        Some("6800") => CpuKind::Cpu6800,
        Some(_) => CpuKind::Cpu6809,
        None if Path::new("gazm.toml").exists() || args.contains_id("target") => project(args)?.cpu,
        None => CpuKind::Cpu6809,
    };
    let family = match cpu {
        CpuKind::Cpu6809 => "6809".to_owned(),
        CpuKind::Cpu6800 => "6800".to_owned(),
        _ => format!("{cpu:?}"),
    };
    let mut pages = BTreeMap::new();
    for &(id, code) in help::ERRORS {
        pages.insert(id.to_owned(), code.help().to_owned());
    }
    for &(id, name) in help::OPCODES {
        if id == family {
            if let Some(page) = help::opcode_help(cpu, name) {
                pages.insert(name.into(), page);
            }
        }
    }
    pages.insert(
        "syntax".into(),
        include_str!("../../../assets/guides/syntax.md").into(),
    );
    pages.insert(
        "testing".into(),
        include_str!("../../../assets/guides/testing.md").into(),
    );
    if matches!(cpu, CpuKind::Cpu6809 | CpuKind::Cpu6800) {
        pages.insert(
            "indexed".into(),
            include_str!("../../../assets/guides/indexed.md").into(),
        );
    }
    if Path::new("gazm.toml").exists() {
        for path in glob::glob("docs/*.md")? {
            let path = path?;
            if let Some(stem) = path.file_stem().and_then(|n| n.to_str()) {
                let name = stem.to_ascii_lowercase();
                let id = if pages.contains_key(&name) {
                    format!("project/{name}")
                } else {
                    name
                };
                pages.insert(id, std::fs::read_to_string(path)?);
            }
        }
    }
    let requested = args
        .get_one::<String>("topic")
        .map(|t| t.to_ascii_lowercase());
    if Path::new("gazm.toml").is_file() && requested.as_ref().is_none_or(|t| !pages.contains_key(t))
    {
        // A broken project must not hide the built-in diagnostic guides.
        if let Ok(asm) = project(args).and_then(super::suite::assemble) {
            if let Some(lookup) = &asm.asm_out.lookup {
                for (name, pos) in lookup.definitions() {
                    let doc = help::definition_doc(&asm, &pos);
                    let key = name.to_ascii_lowercase();
                    if doc.is_none() && requested.as_ref() != Some(&key) {
                        continue;
                    }
                    let value = asm
                        .get_symbols()
                        .get_symbol_info_from_name(&format!("::{name}"))
                        .ok()
                        .and_then(|s| s.value);
                    let title = value
                        .map(|v| format!("{name} = {v} (${v:04X})"))
                        .unwrap_or(name);
                    pages
                        .entry(key)
                        .or_insert_with(|| format!("## {title}\n\n{}", doc.unwrap_or_default()));
                }
            }
        }
    }
    let json = args.get_flag("json");
    if let Some(topic) = args.get_one::<String>("topic") {
        let mut id = topic.to_ascii_lowercase();
        if !pages.contains_key(&id) {
            id = id.replace('_', "-");
        }
        if id == "hardware" && !pages.contains_key(&id) {
            id = "machine".into();
        }
        let page = pages.get(&id).with_context(|| {
            format!("Unknown topic '{topic}' for {family}. Try gazm explain --search {topic}")
        })?;
        if json {
            println!(
                "{}",
                json!({"ok":true,"cpu":family,"topic":id,"markdown":page})
            );
        } else {
            println!("{}", page.trim());
        }
    } else {
        let query = args
            .get_one::<String>("search")
            .map(|s| s.to_lowercase())
            .unwrap_or_default();
        let names: Vec<_> = pages
            .iter()
            .filter(|(name, page)| name.contains(&query) || page.to_lowercase().contains(&query))
            .map(|(n, _)| n)
            .collect();
        ensure!(!names.is_empty(), "No matching topics");
        if json {
            println!("{}", json!({"ok":true,"cpu":family,"topics":names}));
        } else {
            for name in names {
                println!("{name}");
            }
        }
    }
    Ok(true)
}
