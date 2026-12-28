use super::*;
use sha2::{Digest, Sha256};
use std::{io::Write, path::Path, process::Command};
use toml_edit::{DocumentMut, Item, Table};

#[derive(Deserialize, JsonSchema)]
pub struct Batch {
    cases: Vec<Case>,
    details: Option<bool>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    probe: Probe,
    /// Optional watched byte expectations in probe.watch order.
    expected: Option<Vec<u8>>,
    /// Optional decimal A, X, Y, P, carry, cycles and steps. Use lowercase keys.
    registers: Option<std::collections::BTreeMap<String, u64>>,
}
pub fn run(s: &Snapshot, q: Batch) -> Result<Value, String> {
    let count = q.cases.len();
    if !(1..=1024).contains(&count) {
        return Err("Expected 1 to 1024 cases".into());
    }
    let mut results = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    let mut failed = 0;
    for (i, c) in q.cases.into_iter().enumerate() {
        if c.id.is_empty() || !ids.insert(c.id.clone()) {
            return Err(format!("Empty or duplicate case id at {i}"));
        }
        let mut errors = Vec::new();
        let actual = match s.probe(c.probe) {
            Err(e) => {
                errors.push(e);
                Value::Null
            }
            Ok(v) => {
                if v["reason"] != "stop" {
                    errors.push(format!("{} at {}", v["reason"], v["pc"]))
                }
                if let Some(want) = c.expected {
                    let got: Vec<_> = v["final"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|a| a[1].as_u64().unwrap() as u8)
                        .collect();
                    if got != want {
                        errors.push(format!("expected {want:?}, got {got:?}"))
                    }
                }
                for (k, want) in c.registers.unwrap_or_default() {
                    let got = match k.as_str() {
                        "cycles" | "steps" => v[&k].as_u64(),
                        "carry" => v["registers"]["p"].as_u64().map(|p| p & 1),
                        _ => v["registers"][&k].as_u64(),
                    };
                    if got != Some(want) {
                        errors.push(format!("{k} expected {want}, got {got:?}"))
                    }
                }
                v
            }
        };
        if !errors.is_empty() {
            failed += 1
        }
        if !errors.is_empty() || q.details.unwrap_or(false) {
            results.push(json!({"id":c.id,"errors":errors,"actual":actual}));
        }
    }
    Ok(json!({"total":count,"passed":count-failed,"failed":failed,"results":results}))
}
#[derive(Deserialize, JsonSchema)]
pub struct Quality {
    limit: Option<usize>,
}
pub fn quality(s: &Snapshot, q: Quality) -> Value {
    let candidates = s.p.repeat_candidates(&s.a);
    let mut rows = vec![];
    for (address, refs) in &s.a.refs {
        let Some(name) = s.a.names.get(address) else {
            continue;
        };
        if refs.iter().all(|r| {
            s.a.grid_operands.contains_key(&r.from) || s.a.alias_operands.contains_key(&r.from)
        }) {
            continue;
        }
        if !["sub_", "table_", "mem_", "loc_", "zp_", "ptr_"]
            .iter()
            .any(|p| name.starts_with(p))
            || s.p.names.contains_key(name)
        {
            continue;
        }
        rows.push((
            std::cmp::Reverse(refs.len()),
            *address,
            name,
            refs.iter()
                .filter(|r| matches!(r.access, gazm_analysis::Access::Call))
                .count(),
        ));
    }
    rows.sort();
    let calls: Vec<_> =
        s.a.refs
            .iter()
            .filter(|(_, rs)| {
                rs.iter()
                    .any(|r| matches!(r.access, gazm_analysis::Access::Call))
            })
            .map(|(pc, _)| *pc)
            .collect();
    let documented = |pc: u16| s.p.routines.iter().any(|d| d.address == pc);
    let limit = q.limit.unwrap_or(20).min(200);
    let reviewed: std::collections::BTreeSet<_> = s.p.locals.iter().map(|l| l.address).collect();
    let local_review =
        s.a.local_scopes
            .iter()
            .filter(|(pc, _)| !reviewed.contains(*pc))
            .take(limit)
            .map(|(pc, owner)| {
                json!({
                    "address":hex(*pc), "scope":hex(*owner),
                    "owner":s.a.names[owner], "label":s.a.names[pc]
                })
            })
            .collect::<Vec<_>>();
    let mut missing = calls
        .iter()
        .filter(|pc| !documented(**pc) && !s.a.inherited_stubs.contains(*pc))
        .map(|pc| {
            (
                std::cmp::Reverse(
                    s.a.refs[pc]
                        .iter()
                        .filter(|r| matches!(r.access, gazm_analysis::Access::Call))
                        .count(),
                ),
                *pc,
            )
        })
        .collect::<Vec<_>>();
    missing.sort();
    let header_review = missing
        .iter()
        .take(limit)
        .map(|(n, pc)| {
            json!({
                "address":hex(*pc),"name":s.a.names[pc],"calls":n.0
            })
        })
        .collect::<Vec<_>>();
    let top = rows
        .iter()
        .take(limit)
        .map(|(n, a, name, calls)| {
            json!({
                "address":hex(*a),"label":name,"references":n.0,"calls":calls
            })
        })
        .collect::<Vec<_>>();
    json!({
        "repeat_blocks":s.p.repeats.len(),"repeated_instructions":s.a.repeat_sites.len(),
        "repeat_candidates":candidates.len(),
        "repeat_review":candidates.iter().take(limit).map(|r|json!({"start":hex(r.start),"count":r.count,"strides":r.strides,"instructions":r.instructions()})).collect::<Vec<_>>(),
        "aliases":s.p.aliases.len(),"alias_operands":s.a.alias_operands.len(),"grid_operands":s.a.grid_operands.len(),"grids":s.p.grids.len(),"ram_ranges":s.p.ram.len(),"reserved_bytes":s.a.reserved_bytes,
        "local_labels":s.a.local_scopes.len(),
        "named_locals":reviewed.len(),
        "automatic_locals":s.a.local_scopes.len()-reviewed.len(),
        "local_review":local_review,
        "routine_headers":s.p.routines.len(),
        "direct_call_targets":calls.len(),
        "direct_with_headers":calls.iter().filter(|pc|documented(**pc)).count(),
        "direct_with_comments":calls.iter().filter(|pc|s.p.comments.iter().any(|c|c.address==**pc)).count(),
        "header_review":header_review,
        "inherited_stubs":s.a.inherited_stubs.len(),
        "names":s.p.names.len(),"data_tables":s.p.tables.len(),
        "constants":s.p.constants.len(),"comments":s.p.comments.len(),
        "instructions":s.a.code.len(),"review":s.a.review,
        "generated_targets":rows.len(),"top":top
    })
}
pub fn token(s: &Snapshot, extra: &[u8]) -> String {
    let mut h = Sha256::new();
    for field in [
        &s.base.to_le_bytes()[..],
        s.config.as_bytes(),
        &s.bytes,
        extra,
    ] {
        h.update((field.len() as u64).to_le_bytes());
        h.update(field)
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    fragment: String,
    apply_token: Option<String>,
}
fn merge(s: &Snapshot, text: &str) -> Result<(String, Project, Analysis), String> {
    if text.len() > 131072 {
        return Err("Metadata fragment exceeds 128 KiB".into());
    }
    let mut doc = s.config.parse::<DocumentMut>().map_err(err)?;
    let patch = text.parse::<DocumentMut>().map_err(err)?;
    for (key, item) in patch.iter() {
        match key {
            "names" => {
                let dest = doc
                    .entry(key)
                    .or_insert(Item::Table(Table::new()))
                    .as_table_mut()
                    .ok_or("Expected [names]")?;
                for (name, v) in item.as_table().ok_or("Use [names]")?.iter() {
                    if dest.contains_key(name) {
                        return Err(format!("{name} already exists"));
                    }
                    dest.insert(name, v.clone());
                }
            }
            "comments" | "tables" | "constants" | "locals" | "routines" | "ram" | "grids"
            | "aliases" | "repeats" => {
                let dest = doc
                    .entry(key)
                    .or_insert(Item::ArrayOfTables(Default::default()))
                    .as_array_of_tables_mut()
                    .ok_or("Expected array of tables")?;
                for table in item
                    .as_array_of_tables()
                    .ok_or("Expected an array of metadata tables")?
                    .iter()
                {
                    dest.push(table.clone());
                }
            }
            _ => return Err(format!("Unsupported metadata section {key}")),
        }
    }
    let config = doc.to_string();
    validate(s, config)
}
fn validate(s: &Snapshot, config: String) -> Result<(String, Project, Analysis), String> {
    let p: Project = toml::from_str(&config).map_err(err)?;
    let a = p.analyze(s.base, &s.bytes)?;
    if a.source == s.a.source {
        return Err("No generated source changes".into());
    }
    if a.code.keys().ne(s.a.code.keys()) {
        return Err("Edit changes discovered code boundaries. Review control flow first.".into());
    }
    Ok((config, p, a))
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn verify(s: &Snapshot, p: &Project, a: &Analysis) -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!(
        "gazm-check-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(err)?
            .as_nanos()
    ));
    fs::create_dir(&dir).map_err(err)?;
    let _guard = Scratch(dir.clone());
    for t in p.tables.iter().filter(|t| t.incbin) {
        let start = (t.start - s.base) as usize;
        fs::write(
            dir.join(format!("{}.bin", t.name)),
            &s.bytes[start..start + t.length],
        )
        .map_err(err)?;
    }
    fs::write(
        dir.join("main.gazm"),
        format!(
            "{}\n    writebin \"result.bin\", ${:04x}, ${:04x}\n",
            a.source,
            s.base,
            s.bytes.len()
        ),
    )
    .map_err(err)?;
    fs::write(
        dir.join("gazm.toml"),
        "[[targets]]\nname=\"main\"\ncpu=\"Cpu6502\"\nproject-file=\"main.gazm\"\nmem-size=65536\n",
    )
    .map_err(err)?;
    let gazm = std::env::var_os("GAZM_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/debug/gazm"));
    let out = Command::new(gazm)
        .arg("build")
        .current_dir(&dir)
        .output()
        .map_err(|e| format!("Set GAZM_BIN to an absolute Gazm path. {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "Reassembly failed {}",
            String::from_utf8_lossy(&[out.stderr, out.stdout].concat())
                .chars()
                .take(1500)
                .collect::<String>()
        ));
    }
    if fs::read(dir.join("result.bin")).map_err(err)? != s.bytes {
        return Err("Reassembled bytes differ".into());
    }
    Ok(())
}
pub fn edit(server: &Server, q: Edit) -> Result<String, String> {
    let s = server.snapshot()?;
    let digest = token(&s, q.fragment.as_bytes());
    if q.apply_token.as_ref().is_some_and(|v| *v != digest) {
        return Err("Stale preview. Preview again.".into());
    }
    let (config, p, a) = merge(&s, &q.fragment)?;
    commit(
        server,
        &s,
        config,
        &p,
        &a,
        digest,
        q.apply_token.is_some(),
        q.fragment,
    )
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rename {
    old: String,
    new: String,
    apply_token: Option<String>,
}
pub fn rename(server: &Server, q: Rename) -> Result<String, String> {
    let s = server.snapshot()?;
    if !s.p.names.contains_key(&q.old) {
        return Err("Only existing explicit [names] are supported".into());
    }
    if q.new.is_empty()
        || q.new.len() > 96
        || !q
            .new
            .starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        || !q.new.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        || s.a.names.values().any(|k| k.eq_ignore_ascii_case(&q.new))
    {
        return Err("Invalid or existing name".into());
    }
    let desc = format!("rename {} to {}", q.old, q.new);
    let digest = token(&s, desc.as_bytes());
    if q.apply_token.as_ref().is_some_and(|v| v != &digest) {
        return Err("Stale rename preview".into());
    }
    let folder = server.folder.join("experiments");
    if folder.try_exists().map_err(err)? {
        for entry in fs::read_dir(folder).map_err(err)? {
            let path = entry.map_err(err)?.path();
            if path.extension().is_some_and(|e| e == "toml")
                && fs::read_to_string(&path)
                    .map_err(err)?
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .any(|w| w.eq_ignore_ascii_case(&q.old))
            {
                return Err(format!("Saved experiment uses {} in {}. Replace that reference with its address first.",q.old,path.display()));
            }
        }
    }
    let mut doc = s.config.parse::<DocumentMut>().map_err(err)?;
    let names = doc["names"].as_table_mut().ok_or("Expected [names]")?;
    let (key, item) = names.remove_entry(&q.old).ok_or("Missing old key")?;
    let mut new_key = toml_edit::Key::new(&q.new);
    *new_key.leaf_decor_mut() = key.leaf_decor().clone();
    names.insert_formatted(&new_key, item);
    let (config, p, a) = validate(&s, doc.to_string())?;
    if a.names.get(&s.p.names[&q.old]) != Some(&q.new) {
        return Err("Rename was not resolved".into());
    }
    commit(
        server,
        &s,
        config,
        &p,
        &a,
        digest,
        q.apply_token.is_some(),
        desc,
    )
}
fn commit(
    server: &Server,
    s: &Snapshot,
    config: String,
    p: &Project,
    a: &Analysis,
    digest: String,
    apply: bool,
    fragment: String,
) -> Result<String, String> {
    verify(s, p, a)?;
    if apply {
        let path = server.folder.join("project.toml");
        let tmp = server.folder.join(".gazm-metadata.tmp");
        let mut f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)
            .map_err(err)?;
        let result = (|| {
            f.write_all(config.as_bytes()).map_err(err)?;
            f.set_permissions(fs::metadata(&path).map_err(err)?.permissions())
                .map_err(err)?;
            f.sync_all().map_err(err)?;
            if fs::symlink_metadata(&path)
                .map_err(err)?
                .file_type()
                .is_symlink()
                || server.snapshot()?.config != s.config
                || fs::read(server.folder.join("game.bin")).map_err(err)? != s.bytes
            {
                return Err("Project changed or symlinked".to_string());
            }
            fs::rename(&tmp, path).map_err(err)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result?;
    }
    Ok(json!({"applied":apply,"apply_token":digest,"verified_bytes":s.bytes.len(),"names_added":p.names.len()-s.p.names.len(),"repeats_added":p.repeats.len()-s.p.repeats.len(),"aliases_added":p.aliases.len()-s.p.aliases.len(),"grids_added":p.grids.len()-s.p.grids.len(),"ram_ranges_added":p.ram.len()-s.p.ram.len(),"tables_added":p.tables.len()-s.p.tables.len(),"constants_added":p.constants.len()-s.p.constants.len(),"locals_added":p.locals.len()-s.p.locals.len(),"routines_added":p.routines.len()-s.p.routines.len(),"comments_added":p.comments.len()-s.p.comments.len(),"fragment":fragment,"scope":"Generated RAM source. Project packaging has not run."}).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scoped_metadata_roundtrip() {
        let config = "entries=[4096,4101]\n[names]\nfirst_pass=4096\nsecond_pass=4101";
        let p: Project = toml::from_str(config).unwrap();
        let bytes = vec![0xea, 0xca, 0xd0, 0xfd, 0x60, 0xea, 0x88, 0xd0, 0xfd, 0x60];
        let mut s = Snapshot {
            graph: Default::default(),
            a: p.analyze(4096, &bytes).unwrap(),
            p,
            bytes,
            base: 4096,
            config: config.into(),
        };
        let patch = r#"[[locals]]
address=4097
scope=4096
name="again"
[[locals]]
address=4102
scope=4101
name="again"
[[routines]]
address=4096
summary="Count down"
inputs="X"
outputs="X = 0"
alters="X and flags"
"#;
        (s.config, s.p, s.a) = merge(&s, patch).unwrap();
        assert_eq!(s.addr("second_pass.again").unwrap(), 4102);
        assert!(s.addr("!again").is_err());
        let report = quality(&s, Quality { limit: None });
        assert_eq!(report["routine_headers"], 1);
        assert_eq!(report["named_locals"], 2);
        assert_eq!(report["automatic_locals"], 0);
        assert!(merge(&s, patch).is_err());
    }
    #[test]
    fn preserve_source_format_and_reject_overlaps() {
        let config = "# preserve me\nentries=[0x820]\n[names]\nentry = 0x820 # existing\n";
        let p: Project = toml::from_str(config).unwrap();
        let bytes = vec![0xa9, 42, 0x85, 2, 0x60, 1, 2];
        let s = Snapshot {
            graph: Default::default(),
            a: p.analyze(0x820, &bytes).unwrap(),
            config: config.into(),
            p,
            bytes,
            base: 0x820,
        };
        let fragment = r#"[names]
result_byte=2
[[comments]]
address=0x822
text="Store the result."
[[tables]]
name="tail_data"
start=0x825
length=2
[[constants]]
name="ANSWER"
value=42
sites=[0x820]"#;
        let (updated, _, a) = merge(&s, fragment).unwrap();
        assert!(updated.starts_with(config));
        for word in ["ANSWER", "result_byte", "tail_data", "Store the result."] {
            assert!(a.source.contains(word), "{word}");
        }
        assert!(merge(&s, "[names]\nentry=3").is_err());
        assert!(merge(&s, "[[tables]]\nname='mask'\nstart=0x822\nlength=2").is_err());
        assert!(merge(&s, "[[comments]]\ntext='middle'\naddress=0x821").is_err());
    }
}
