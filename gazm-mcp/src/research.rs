use super::*;
use gazm_analysis::{research as core, research6502::graph};
use std::collections::BTreeMap;
fn label(s: &Snapshot, addr: u64) -> Value {
    let a = addr as u16;
    json!({"address":hex(a),"name":s.a.names.get(&a)})
}
fn describe(pc: u64, a: &core::Use) -> Value {
    json!({"pc":hex(pc as u16),"kind":a.kind,"indexed":a.indexed})
}
pub fn routine(s: &Snapshot, q: Query) -> Result<String, String> {
    let start = s.addr(&q.address)?;
    if !s.a.code.contains_key(&start) {
        return Err("Start must be a decoded instruction".into());
    }
    let g = s.graph.get_or_init(|| graph(&s.a));
    let r = core::summarize(g, start.into(), 4096);
    let mut fields = BTreeMap::<u64, Vec<Value>>::new();
    for &pc in &r.visited {
        for a in &g[&pc].accesses {
            fields.entry(a.base).or_default().push(describe(pc, a));
        }
    }
    let rows = fields
        .iter()
        .skip(q.offset.unwrap_or(0))
        .take(q.count.unwrap_or(32).clamp(1, 96))
        .map(|(&a, v)| {
            json!({
                "operand":label(s,a), "sites":v.iter().take(12).collect::<Vec<_>>(), "total":v.len()
            })
        })
        .collect::<Vec<_>>();
    let calls = r
        .calls
        .iter()
        .map(|(&pc, to)| {
            json!({
                "pc": hex(pc as u16),
                "targets": to.iter().map(|&a| label(s,a)).collect::<Vec<_>>()
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "alias_operands":r.visited.iter().filter_map(|pc|s.a.alias_operands.get(&(*pc as u16)).map(|v|(hex(*pc as u16),v))).collect::<BTreeMap<_,_>>(),
        "documentation":s.p.routines.iter().find(|d|d.address==start),
        "suggested_effects":gazm_analysis::research6502::effects(&s.a,g,&r),
        "entry":label(s,start.into()), "instructions":r.visited.len(),
        "callers":r.callers.iter().map(|&v|hex(v as u16)).collect::<Vec<_>>(),
        "calls":calls,
        "exits":r.exits.iter().map(|(&v,kind)|(hex(v as u16),kind)).collect::<Vec<_>>(),
        "backward_edges":r.backward_edges.iter().map(|&(a,b)|(hex(a as u16),hex(b as u16))).collect::<Vec<_>>(),
        "unresolved":r.unresolved.iter().map(|&a|hex(a as u16)).collect::<Vec<_>>(),
        "truncated":r.truncated,"operands":rows,"total_operands":fields.len(),
        "scope":"Direct reachability including jumps and shared tails. Calls fall through. Indexed operands are bases."
    }).to_string())
}
#[derive(Deserialize, JsonSchema)]
pub struct Range {
    address: String,
    /// Number of consecutive operand bases starting at address, default one.
    length: Option<u32>,
    offset: Option<usize>,
}
pub fn memory(s: &Snapshot, q: Range) -> Result<String, String> {
    let first = u64::from(s.addr(&q.address)?);
    let len = q.length.unwrap_or(1);
    if len == 0 || first + u64::from(len) > 65536 {
        return Err("Invalid address range".into());
    }
    let g = s.graph.get_or_init(|| graph(&s.a));
    let uses = core::usage(g, first..=first + u64::from(len) - 1).collect::<Vec<_>>();
    let mut counts = BTreeMap::new();
    for (_, a) in &uses {
        *counts.entry(a.kind).or_insert(0usize) += 1;
    }
    let rows=uses.iter().skip(q.offset.unwrap_or(0)).take(64).map(|(pc,a)|json!({"site":describe(*pc,a),"base":label(s,a.base),"asm":s.a.code[&(*pc as u16)].to_string()})).collect::<Vec<_>>();
    Ok(json!({"counts":counts,"total":uses.len(),"uses":rows,"scope":"Static operand bases. Effective indexed and indirect addresses unknown."}).to_string())
}
#[derive(Deserialize, JsonSchema)]
pub struct Page {
    pub offset: Option<usize>,
}
pub fn tables(s: &Snapshot, q: Page) -> String {
    let g = s.graph.get_or_init(|| graph(&s.a));
    let groups = core::candidates(g);
    let mut list = groups.iter().peekable();
    let mut rows = vec![];
    while let Some((&a, pcs)) = list.next() {
        let gap = list.peek().map(|(&next, _)| next - a);
        let table = s.p.tables.iter().find(|t| u64::from(t.start) == a);
        rows.push((std::cmp::Reverse(pcs.len()),a,json!({"operand":label(s,a),"sites":pcs.iter().take(6).map(|&v|hex(v as u16)).collect::<Vec<_>>(),"references":pcs.len(),"next_base_distance":gap,"declared_bytes":table.map(|t|t.length)})));
    }
    rows.sort_by_key(|r| (r.0, r.1));
    json!({"total":rows.len(),"candidates":rows.into_iter().skip(q.offset.unwrap_or(0)).take(32).map(|r|r.2).collect::<Vec<_>>(),"scope":"Ranked indexed operands. Adjacent bases can overlap or be unrelated. Distance is not a proven length."}).to_string()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profiles {
    records: BTreeMap<String, core::Layout>,
}
#[derive(Deserialize, JsonSchema)]
pub struct Record {
    pub record: String,
    pub index: u32,
    /// Default false reads game.bin. True pauses VICE and reads underlying RAM.
    pub live: Option<bool>,
}
#[derive(Deserialize, JsonSchema)]
pub struct Timeline {
    pub record: String,
    pub index: u32,
    /// Execute breakpoint to sample repeatedly. Each hit is one sample.
    pub until: String,
    pub samples: Option<u8>,
}
struct Resolved {
    fields: BTreeMap<String, u16>,
    aliases: Vec<String>,
    views: BTreeMap<String, core::View>,
}
impl Resolved {
    fn decode(&self, bytes: &Value) -> Value {
        json!(self
            .views
            .iter()
            .map(|(k, v)| (k, v.decode(|f| bytes.get(f)?.as_u64()?.try_into().ok())))
            .collect::<BTreeMap<_, _>>())
    }
}
fn layout(server: &Server, key: &str, index: u32) -> Result<Resolved, String> {
    let mut p = profiles(server)?;
    let l = p
        .records
        .remove(key)
        .ok_or_else(|| format!("Choose a record from {:?}", p.records.keys()))?;
    if l.fields.len() > 64 {
        return Err("Maximum 64 fields".into());
    }
    let fields = l
        .addresses(index)?
        .into_iter()
        .map(|(k, v)| {
            Ok((
                k,
                u16::try_from(v).map_err(|_| "Address exceeds 6502 range")?,
            ))
        })
        .collect::<Result<_, String>>()?;
    Ok(Resolved {
        fields,
        views: l.views,
        aliases: l
            .special
            .iter()
            .filter_map(|(k, &v)| (v == index).then_some(k.clone()))
            .collect(),
    })
}
fn sample(
    s: &Snapshot,
    fields: &BTreeMap<String, u16>,
    mut monitor: Option<&mut vice::Monitor>,
) -> Result<Value, String> {
    let mut out = BTreeMap::new();
    for (k, &addr) in fields {
        let byte = if let Some(m) = monitor.as_deref_mut() {
            Some(m.memory(addr, 1, true)?[0])
        } else {
            addr.checked_sub(s.base)
                .and_then(|v| s.bytes.get(v as usize))
                .copied()
        };
        out.insert(k, byte);
    }
    Ok(json!(out))
}
pub fn inspect(server: &Server, q: Record) -> Result<String, String> {
    let record = layout(server, &q.record, q.index)?;
    let live = q.live.unwrap_or(false);
    let bytes = if live {
        server.live(|m, s| {
            m.state(s)?;
            sample(s, &record.fields, Some(m))
        })?
    } else {
        sample(server.snapshot()?.as_ref(), &record.fields, None)?
    };
    Ok(json!({"record":q.record,"index":q.index,"special":record.aliases,"decoded":record.decode(&bytes),"addresses":record.fields.iter().map(|(k,&v)|(k,hex(v))).collect::<BTreeMap<_,_>>(),"bytes":bytes,"source":if live{"VICE RAM"}else{"game.bin, null outside image"},"paused":live}).to_string())
}
pub fn timeline(server: &Server, q: Timeline) -> Result<String, String> {
    let record = layout(server, &q.record, q.index)?;
    if !(1..=16).contains(&q.samples.unwrap_or(4)) {
        return Err("samples must be 1..16".into());
    }
    server.live(|m, s| {
        let pc = s.addr(&q.until)?;
        let mut samples = vec![];
        for _ in 0..q.samples.unwrap_or(4) {
            let stop = m.until(s, pc, vice::Access::Execute, 1500)?;
            if stop["outcome"] != "hit" {
                return Ok(json!({"samples":samples,"stop":stop,"paused":true}).to_string());
            }
            let bytes=sample(s,&record.fields,Some(m))?;
            samples.push(json!({"pc":stop["pc"],"registers":stop["registers_decimal"],"bytes":bytes,"decoded":record.decode(&bytes)}));
        }
        Ok(
            json!({"samples":samples,"paused":true,"unit":"execute hits, not necessarily frames"})
                .to_string(),
        )
    })
}
#[derive(Deserialize, JsonSchema)]
pub struct Watch {
    address: String,
    samples: Option<u8>,
}
pub fn writes(server: &Server, q: Watch) -> Result<String, String> {
    if !(1..=16).contains(&q.samples.unwrap_or(4)) {
        return Err("samples must be 1..16".into());
    }
    server.live(|m, s| {
        let addr = s.addr(&q.address)?;
        m.state(s)?;
        let mut old = m.memory(addr, 1, true)?[0];
        let mut events = vec![];
        for _ in 0..q.samples.unwrap_or(4) {
            let stop = m.until(s, addr, vice::Access::Write, 1500)?;
            let new = m.memory(addr, 1, true)?[0];
            let hit = stop["outcome"] == "hit";
            events.push(json!({"stop":stop,"ram_before":old,"ram_after":new}));
            if !hit { break; }
            old = new;
        }
        Ok(json!({
            "events":events,
            "paused":true,
            "scope":"VICE stop PC and underlying RAM at checkpoints. PC may follow the writer. I/O writes can leave RAM unchanged."
        }).to_string())
    })
}

fn profiles(server: &Server) -> Result<Profiles, String> {
    let data = fs::read_to_string(server.folder.join("records.toml"))
        .map_err(|e| format!("records.toml: {e}"))?;
    let p: Profiles = toml::from_str(&data).map_err(|e| e.to_string())?;
    Ok(p)
}
pub fn layouts(server: &Server) -> Result<String, String> {
    if !server
        .folder
        .join("records.toml")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        return Ok("[]".into());
    }
    let mut result = vec![];
    for (name, l) in profiles(server)?.records {
        let first = l.addresses(0)?;
        let last = l.addresses(l.count - 1)?;
        if last.values().any(|&a| a > 65535) || first.len() > 64 {
            return Err(format!("Unsupported 6502 layout: {name}"));
        }
        result.push(json!({"record":name,"count":l.count,"special":l.special,"views":l.views,"fields":first.keys().collect::<Vec<_>>()}));
    }
    Ok(json!(result).to_string())
}
