use crate::helpentry::HelpEntry;
use crate::template::TEMPLATE;
use handlebars::Handlebars;
use serde_json::json;

pub fn generate_rust_code(entries: &[HelpEntry]) -> String {
    let mut errors = Vec::new();
    let mut names = Vec::new();
    let mut opcodes = Vec::new();
    for entry in entries {
        let stem = entry
            .file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        // Quote Markdown as Rust literals, including embedded quotes and backslashes.
        let body = format!("{:?}", entry.text.trim());
        // Diagnostics live directly under help/. Each CPU owns its mnemonic pages.
        let directory = entry
            .file
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str());
        if let Some(cpu @ ("6800" | "6809")) = directory {
            let name = stem;
            names.push(format!("({cpu:?}, {name:?}),"));
            opcodes.push(format!("({cpu:?}, {name:?}) => Some({body}),"));
        } else {
            errors.push(json!({"topic":stem.replace('_', "-"),"id":entry.id, "short":format!("{:?}",entry.short), "body":body}));
        }
    }
    Handlebars::new()
        .render_template(
            TEMPLATE,
            &json!({"errors":errors, "opcodes":opcodes,"names":names}),
        )
        .unwrap()
}
