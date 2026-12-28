//! Each research note is an ordinary Markdown file. Rebuild the index from disk
//! so manual edits, new agent sessions and version-control changes agree.
use super::*;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io::Write};
#[derive(Deserialize, JsonSchema)]
pub struct Find {
    /// Leave empty to list all notes. Otherwise match words or a hex address such as $B821.
    query: String,
    offset: Option<usize>,
}
#[derive(Deserialize, JsonSchema)]
pub struct Id {
    slug: String,
}
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(rename_all = "lowercase")]
enum Confidence {
    Hypothesis,
    Likely,
    High,
}
#[derive(Deserialize, JsonSchema)]
pub struct Note {
    /// Unique lowercase name, using hyphens and digits. Example player-motion.
    slug: String,
    title: String,
    confidence: Confidence,
    /// Describe the finding and separate observations from interpretation.
    finding: String,
    /// Instruction addresses to verify against the current analysis. Include at least one.
    evidence: Vec<String>,
    /// How to reproduce the result, including assumptions or probe parameters.
    reproduction: String,
    /// List remaining uncertainties and the most useful next test.
    open_questions: String,
    /// Optional slug of an earlier finding corrected by this one.
    supersedes: Option<String>,
}
fn valid(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 72
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}
fn io(e: std::io::Error) -> String {
    e.to_string()
}
fn hash(s: &Snapshot) -> String {
    Sha256::digest(&s.bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
impl Server {
    fn notes_dir(&self) -> Result<PathBuf, String> {
        let dir = self.folder.join("notes");
        match dir.symlink_metadata() {
            Ok(m) if !m.is_dir() => Err("notes must be a real directory".into()),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io(e)),
            _ => Ok(dir),
        }
    }
    fn all_notes(&self) -> Result<BTreeMap<String, String>, String> {
        let dir = self.notes_dir()?;
        let mut notes = BTreeMap::new();
        if !dir.exists() {
            return Ok(notes);
        }
        for entry in fs::read_dir(dir).map_err(io)? {
            let file = entry.map_err(io)?;
            let name = file.file_name().to_string_lossy().into_owned();
            let Some(slug) = name.strip_suffix(".md").filter(|s| valid(s)) else {
                continue;
            };
            if file.file_type().map_err(io)?.is_file()
                && file.metadata().map_err(io)?.len() <= 32768
            {
                notes.insert(
                    slug.to_owned(),
                    fs::read_to_string(file.path()).map_err(io)?,
                );
            }
        }
        Ok(notes)
    }
    pub fn lookup(&self, slug: Option<&str>, query: &str, offset: usize) -> Result<Value, String> {
        let snap = self.snapshot()?;
        let image = hash(&snap);
        let notes = self.all_notes()?;
        let q = query.to_ascii_lowercase();
        let mut found = vec![];
        for (key, body) in &notes {
            if slug.is_some_and(|s| s != key) {
                continue;
            }
            let lower = body.to_ascii_lowercase();
            if !q
                .split_whitespace()
                .all(|term| lower.contains(term) || key.contains(term))
            {
                continue;
            }
            let later = notes
                .iter()
                .filter(|(_, s)| {
                    s.lines()
                        .take(7)
                        .any(|l| l == format!("Supersedes `{key}`"))
                })
                .map(|(k, _)| k)
                .collect::<Vec<_>>();
            let mut item = json!({"slug":key,"title":body.lines().next(),"confidence":body.lines().nth(2),"same_image":body.contains(&format!("SHA-256 `{image}`"))&&body.contains(&format!("Origin `{}`",hex(snap.base))),"superseded_by":later});
            if slug.is_some() {
                item["markdown"] = json!(body);
                return Ok(item);
            }
            found.push(item);
        }
        if slug.is_some() {
            return Err("No such note".into());
        }
        Ok(
            json!({"total":found.len(),"notes":found.into_iter().skip(offset).take(32).collect::<Vec<_>>()}),
        )
    }
    pub fn save(&self, n: Note) -> Result<String, String> {
        let s = self.snapshot()?;
        if !valid(&n.slug)
            || n.title.trim().is_empty()
            || n.title.lines().count() != 1
            || n.title.len() > 128
            || !(1..=20).contains(&n.evidence.len())
            || [&n.finding, &n.reproduction, &n.open_questions]
                .iter()
                .any(|v| v.trim().is_empty() || v.len() > 6000)
        {
            return Err("Use a lowercase slug, single-line title, 1–20 evidence sites and nonempty sections up to 6000 bytes each".into());
        }
        let mut body = format!(
            "# {}\n\nConfidence **{:?}**  \nOrigin `{}`  \nSHA-256 `{}`  \n",
            n.title,
            n.confidence,
            hex(s.base),
            hash(&s)
        );
        if let Some(older) = n.supersedes {
            if !self.all_notes()?.contains_key(&older) {
                return Err("Unknown superseded note".into());
            }
            body += &format!("Supersedes `{older}`\n");
        }
        body += &format!("\n{}\n\n## Instruction evidence\n\n", n.finding);
        for site in n.evidence {
            let pc = s.addr(&site)?;
            let ins =
                s.a.code
                    .get(&pc)
                    .ok_or_else(|| format!("No analysed instruction at {}", hex(pc)))?;
            body += &format!("- `{}  {}`\n", hex(pc), ins);
        }
        body += &format!(
            "\n## Reproduction\n\n{}\n\n## Open questions\n\n{}\n",
            n.reproduction, n.open_questions
        );
        let dir = self.notes_dir()?;
        fs::create_dir_all(&dir).map_err(io)?;
        let name = format!("{}.md", n.slug);
        let tmp = dir.join(format!(".{}-{}.tmp", n.slug, std::process::id()));
        let mut f = fs::File::create_new(&tmp).map_err(io)?;
        let result = f
            .write_all(body.as_bytes())
            .and_then(|_| f.sync_all())
            .and_then(|_| fs::hard_link(&tmp, dir.join(&name)));
        let _ = fs::remove_file(tmp);
        result.map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                "Note already exists. Use a new slug and supersedes.".to_owned()
            } else {
                io(e)
            }
        })?;
        Ok(format!("Created notes/{name}"))
    }
}
pub fn find(server: &Server, q: Find) -> Result<String, String> {
    Ok(server
        .lookup(None, &q.query, q.offset.unwrap_or(0))?
        .to_string())
}
pub fn read(server: &Server, q: Id) -> Result<String, String> {
    Ok(server.lookup(Some(&q.slug), "", 0)?.to_string())
}

pub fn status(server: &Server, q: super::research::Page) -> Result<String, String> {
    let notes = server.all_notes()?;
    let snap = server.snapshot()?;
    let image = hash(&snap);
    let replaced = notes
        .values()
        .flat_map(|b| b.lines().take(7))
        .filter_map(|line| line.strip_prefix("Supersedes `")?.strip_suffix('`'))
        .collect::<std::collections::BTreeSet<_>>();
    let mut rows = vec![];
    let mut stale = 0;
    for (slug, body) in &notes {
        if replaced.contains(slug.as_str()) {
            continue;
        }
        if !body.contains(&format!("SHA-256 `{image}`"))
            || !body.contains(&format!("Origin `{}`", hex(snap.base)))
        {
            stale += 1;
            continue;
        }
        if let Some((_, questions)) = body.rsplit_once("\n## Open questions\n") {
            if !questions.trim().is_empty() {
                rows.push(json!({"slug":slug,"confidence":body.lines().nth(2),"questions":questions.trim().chars().take(512).collect::<String>()}));
            }
        }
    }
    Ok(json!({"notes":notes.len(),"stale":stale,"with_questions":rows.len(),"review":snap.a.review.len(),"backlog":rows.iter().skip(q.offset.unwrap_or(0)).take(16).collect::<Vec<_>>(),"scope":"Current, unsuperseded notebook question sections. Answers may exist elsewhere."}).to_string())
}
