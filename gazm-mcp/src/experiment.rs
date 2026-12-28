//! Small, data-only experiment language. Never run a project script or touch the interactive session.
use super::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    net::{Ipv4Addr, TcpListener},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// File name without extension under experiments/. ASCII letters, digits, hyphens and underscores.
    slug: String,
    /// Omit to inspect the plan. Supply the preview token to run this exact plan.
    run_token: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    name: String,
    step: Vec<Step>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    id: String,
    until: Option<String>,
    timeout_ms: Option<u64>,
    run_ms: Option<u64>,
    joystick: Option<[u16; 3]>,
    #[serde(default)]
    set: BTreeMap<String, u8>,
    #[serde(default)]
    capture: Vec<String>,
    #[serde(default)]
    expect: BTreeMap<String, u8>,
    /// Each key must have been captured by the specified earlier step.
    delta_from: Option<String>,
    #[serde(default)]
    delta: BTreeMap<String, i16>,
}
struct Session(Child);
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn launch() -> Result<(Session, vice::Monitor), String> {
    let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
    let addr = socket.local_addr().map_err(|e| e.to_string())?;
    drop(socket);
    let mut child = Session(
        Command::new("/opt/homebrew/bin/x64sc")
            .args([
                "-default",
                "-pal",
                "-sound",
                "-sounddev",
                "dummy",
                "-sidenginemodel",
                "256",
                "-attach8ro",
                "-binarymonitor",
                "-binarymonitoraddress",
                &format!("ip4://{addr}"),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?,
    );
    for _ in 0..80 {
        if child.0.try_wait().map_err(|e| e.to_string())?.is_some() {
            return Err("VICE exited during launch".into());
        }
        if let Ok(m) = vice::Monitor::connect_at(addr) {
            return Ok((child, m));
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err("VICE launch timeout".into())
}
pub(super) fn addr(s: &Snapshot, key: &str, regs: Option<&Value>) -> Result<u16, String> {
    let Some((base, index)) = key.split_once('[') else {
        return s.addr(key);
    };
    let idx = index
        .strip_suffix(']')
        .ok_or_else(|| format!("Invalid index {key}"))?;
    let n = match idx {
        "x" | "y" | "X" | "Y" => match regs {
            Some(v) => v[idx.to_uppercase()].as_u64().ok_or("Missing register")? as u8,
            None => 0,
        },
        _ => idx
            .parse::<u8>()
            .map_err(|_| format!("Expected decimal index or X/Y in {key}"))?,
    };
    s.addr(base)?
        .checked_add(n.into())
        .ok_or_else(|| format!("Address overflow {key}"))
}
fn validate(s: &Snapshot, p: &Plan) -> Result<(), String> {
    if !(1..=128).contains(&p.step.len()) {
        return Err("Expected 1–128 steps".into());
    }
    let mut seen = BTreeSet::new();
    for step in &p.step {
        if step.id.is_empty() || seen.contains(&step.id) {
            return Err(format!("Empty or duplicate step {}", step.id));
        }
        if step.run_ms.is_some() && step.until.is_some() {
            return Err("Choose run_ms or until per step".into());
        }
        if step.run_ms.is_some_and(|v| !(1..=10000).contains(&v))
            || step
                .timeout_ms
                .is_some_and(|v| !(100..=20000).contains(&v) || step.until.is_none())
        {
            return Err("Invalid timing".into());
        }
        if let Some(pc) = &step.until {
            s.addr(pc)?;
        }
        if let Some([port, bits, frames]) = step.joystick {
            if !(1..=2).contains(&port) || bits > 31 || !(1..=300).contains(&frames) {
                return Err("Invalid joystick triple".into());
            }
        }
        if step.set.len() + step.capture.len() + step.expect.len() + step.delta.len() > 64 {
            return Err("Too many fields in one step".into());
        }
        for key in step
            .set
            .keys()
            .chain(&step.capture)
            .chain(step.expect.keys())
            .chain(step.delta.keys())
        {
            addr(s, key, None)?;
        }
        if !step.delta.is_empty() {
            let before = step
                .delta_from
                .as_ref()
                .ok_or("delta requires delta_from")?;
            if !seen.contains(before) {
                return Err(format!("Missing earlier step {before}"));
            }
            let old = p.step.iter().find(|v| v.id == *before).unwrap();
            for k in step.delta.keys() {
                if !old.capture.contains(k) {
                    return Err(format!("Capture {k} at {before} before using delta"));
                }
            }
        }
        seen.insert(step.id.clone());
    }
    Ok(())
}
fn run(server: &Server, s: &Snapshot, p: &Plan) -> Result<Value, String> {
    let (_session, mut m) = launch()?;
    server.snapshot_command(&mut m, s, false)?;
    let start = Instant::now();
    let mut out = Vec::new();
    let mut history = BTreeMap::<String, BTreeMap<String, u8>>::new();
    for step in &p.step {
        if start.elapsed() > Duration::from_secs(90) {
            return Err(format!("Experiment deadline at {}", step.id));
        }
        let state = if let Some(pc) = &step.until {
            m.until(
                s,
                s.addr(pc)?,
                vice::Access::Execute,
                step.timeout_ms.unwrap_or(8000),
            )?
        } else {
            if let Some(ms) = step.run_ms {
                m.cmd(0xaa, &[])?;
                thread::sleep(Duration::from_millis(ms));
            }
            m.state(s)?
        };
        if step.until.is_some() && state["outcome"] != "hit" {
            return Ok(json!({"passed":false,"failed_step":step.id,"stop":state,"events":out}));
        }
        let regs = &state["registers_decimal"];
        let mut writes = BTreeMap::new();
        for (key, value) in &step.set {
            let a = addr(s, key, Some(regs))?;
            if a < 2 || writes.insert(a, *value).is_some() {
                return Err(format!("Invalid or duplicate RAM write {key}"));
            }
        }
        for (a, value) in writes {
            let [lo, hi] = a.to_le_bytes();
            m.cmd(2, &[0, lo, hi, lo, hi, 0, 1, 0, value])?;
            if m.memory(a, 1, true)?[0] != value {
                return Err(format!("RAM write failed at {}", hex(a)));
            }
        }
        if let Some([port, bits, frames]) = step.joystick {
            let [lo, hi] = frames.to_le_bytes();
            m.cmd(0xa3, &[port as u8, bits as u8, 0, lo, hi])?;
        }
        let mut bytes = BTreeMap::new();
        let mut errors = Vec::new();
        for k in step
            .capture
            .iter()
            .chain(step.expect.keys())
            .chain(step.delta.keys())
        {
            if bytes.contains_key(k) {
                continue;
            }
            let v = m.memory(addr(s, k, Some(regs))?, 1, true)?[0];
            bytes.insert(k.clone(), v);
            if let Some(w) = step.expect.get(k) {
                if v != *w {
                    errors.push(format!("{k} expected {w}, got {v}"))
                }
            }
            if let Some(delta) = step.delta.get(k) {
                let old = history[step.delta_from.as_ref().unwrap()][k];
                if v as i16 - old as i16 != *delta {
                    errors.push(format!("{k} expected delta {delta}, got {old} -> {v}"))
                }
            }
        }
        out.push(json!({"id":step.id,"pc":state["pc"],"registers":regs,"bytes":bytes,"set":step.set,"errors":errors}));
        if !errors.is_empty() {
            return Ok(json!({"passed":false,"failed_step":step.id,"events":out}));
        }
        history.insert(step.id.clone(), bytes);
    }
    Ok(json!({"passed":true,"events":out}))
}
pub fn execute(server: &Server, q: Request) -> Result<String, String> {
    if q.slug.is_empty()
        || q.slug.len() > 80
        || !q
            .slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err("Invalid experiment slug".into());
    }
    let path = server
        .folder
        .join("experiments")
        .join(format!("{}.toml", q.slug));
    if !path
        .canonicalize()
        .map_err(|e| e.to_string())?
        .starts_with(&server.folder)
        || fs::metadata(&path).map_err(|e| e.to_string())?.len() > 65536
    {
        return Err("Experiment outside project or over 64 KiB".into());
    }
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let s = server.snapshot()?;
    let plan: Plan = toml::from_str(&text).map_err(|e| e.to_string())?;
    validate(&s, &plan)?;
    let snapshot = server.folder.join("entry.vsf");
    if !snapshot
        .canonicalize()
        .map_err(|e| e.to_string())?
        .starts_with(&server.folder)
    {
        return Err("Snapshot outside project".into());
    }
    let mut fingerprint = text.as_bytes().to_vec();
    fingerprint.extend(fs::read(snapshot).map_err(|e| e.to_string())?);
    let token = batch::token(&s, &fingerprint);
    if let Some(asked) = q.run_token {
        if token != asked {
            return Err("Stale experiment preview".into());
        }
        let mut report = run(server, &s, &plan)?;
        report["name"] = json!(plan.name);
        report["run_token"] = json!(token);
        report["verified_entry_bytes"] = json!(s.bytes.len());
        return Ok(report.to_string());
    }
    Ok(json!({"name":plan.name,"steps":plan.step.len(),"plan":text,"run_token":token,"executed":false}).to_string())
}

/// Run a project-supplied smoke test on a private monitor, even when the interactive port is busy.
#[cfg(test)]
#[test]
#[ignore = "requires x64sc and GAZM_LIVE_TEST pointing at a local JSON fixture"]
fn record_monitor() -> Result<(), String> {
    let fixture = PathBuf::from(std::env::var("GAZM_LIVE_TEST").map_err(|e| e.to_string())?)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let spec: Value = serde_json::from_slice(&fs::read(&fixture).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let (_session, m) = launch()?;
    let server = Server {
        vice: Arc::new(Mutex::new(Some(m))),
        folder: fixture.parent().unwrap().to_owned(),
        base: parse(spec["base"].as_str().unwrap())?,
        cache: Default::default(),
        tool_router: Server::tool_router(),
    };
    server.restore()?;
    let decode = |s: String| serde_json::from_str::<Value>(&s).unwrap();
    let record = decode(research::inspect(
        &server,
        serde_json::from_value(spec["inspect"].clone()).unwrap(),
    )?);
    assert_eq!(record["paused"], true);
    let field = spec["field"].as_str().unwrap();
    let addr = parse(record["addresses"][field].as_str().unwrap())?;
    assert_eq!(
        record["bytes"][field],
        server.live(|m, _| Ok(m.memory(addr, 1, true)?[0]))?
    );
    let trace = decode(research::writes(
        &server,
        serde_json::from_value(spec["writes"].clone()).unwrap(),
    )?);
    let timeline = decode(research::timeline(
        &server,
        serde_json::from_value(spec["timeline"].clone()).unwrap(),
    )?);
    println!(
        "{}",
        json!({"record":record,"writes":trace,"timeline":timeline})
    );
    assert_eq!(trace["events"][0]["stop"]["outcome"], "hit");
    assert_eq!(
        timeline["samples"].as_array().unwrap().len() as u64,
        spec["timeline"]["samples"].as_u64().unwrap()
    );
    Ok(())
}
