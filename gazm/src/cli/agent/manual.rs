//! Export only the built-in catalogue. Never scan a project's docs or symbols.
use super::*;
use crate::{cpukind::CpuKind, help};
use std::fs;

pub fn command() -> Command {
    Command::new("docs")
        .about("Export the offline Gazm reference")
        .subcommand_required(true)
        .subcommand(
            Command::new("build").arg(
                Arg::new("out")
                    .long("out")
                    .default_value("gazm-manual")
                    .value_parser(clap::value_parser!(std::path::PathBuf)),
            ),
        )
}

pub fn build(args: &ArgMatches) -> Result<()> {
    let root = args
        .subcommand_matches("build")
        .and_then(|a| a.get_one::<std::path::PathBuf>("out"))
        .context("Expected docs build")?;
    fs::create_dir_all(root)?;
    let mut topics = Vec::new();
    let mut markdown = String::new();
    let version = env!("CARGO_PKG_VERSION");
    let revision = option_env!("GAZM_REVISION").unwrap_or("unknown");
    let mut index = format!("# Gazm {version}\n\nSource revision `{revision}`\n\n");
    for cpu in CpuKind::ALL {
        let family = cpu.name();
        index.push_str(&format!("## {family}\n\n"));
        markdown.push_str(&format!("\n# {family}\n\n"));
        for (id, body) in super::explain::catalogue(cpu) {
            let key = format!("{family}/{id}");
            let kind = if help::ERRORS.iter().any(|(name, _)| *name == id) {
                "diagnostic"
            } else if help::OPCODES.contains(&(family, id.as_str())) {
                "opcode"
            } else {
                "guide"
            };
            let related: &[&str] = match id.as_str() {
                "functions" => &["syntax", "filesize"],
                "filesize" => &["functions", "depends-on"],
                "depends-on" => &["filesize"],
                _ => &[],
            };
            let signature = match id.as_str() {
                "filesize" => Some("filesize(\"path\")"),
                "functions" => Some("fn name(parameters) = expression"),
                _ => None,
            };
            let examples: Vec<_> = body
                .split("```")
                .skip(1)
                .step_by(2)
                .filter_map(|block| {
                    let (lang, source) = block.split_once('\n')?;
                    Some(json!({"language":lang.trim(),"source":source.trim_end()}))
                })
                .collect();
            let related: Vec<_> = related
                .iter()
                .map(|name| format!("{family}/{name}"))
                .collect();
            topics.push(json!({"id":key,"topic":id,"cpu":family,"kind":kind,"scope":"builtin","signature":signature,"markdown":body,"examples":examples,"related":related}));
            let anchor = format!("topic-{family}-{id}");
            index.push_str(&format!("- [{id}](#{anchor})\n"));
            markdown.push_str(&format!("\n<a id=\"{anchor}\"></a>\n\n{body}\n\n"));
        }
    }
    let cli = super::super::parse::command();
    let commands: Vec<_> = cli
        .get_subcommands()
        .map(|command| {
            let options: Vec<_> = command
                .get_arguments()
                .filter_map(|arg| arg.get_long())
                .collect();
            json!({"name":command.get_name(),"options":options})
        })
        .collect();
    let data = json!({"schema_version":1,"version":version,"revision":revision,"commands":commands,"topics":topics});
    fs::write(root.join("topics.json"), serde_json::to_vec_pretty(&data)?)?;
    fs::write(root.join("manual.md"), index + &markdown)?;
    // Embed the data so the manual works offline under file:// without fetch.
    let safe = serde_json::to_string(&data)?.replace('<', "\\u003c");
    fs::write(
        root.join("index.html"),
        include_str!("../../../assets/manual.html").replace("GAZM_CATALOGUE", &safe),
    )?;
    println!("Wrote {} topics to {}", topics.len(), root.display());
    Ok(())
}
