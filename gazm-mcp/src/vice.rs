//! VICE binary monitor protocol v2. Single persistent connection per MCP process.
//! Commands enter the monitor. Responses with request ID $FFFFFFFF are events.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use rmcp::model::{CallToolResult, ContentBlock};
use std::{
    io::{ErrorKind, Read, Write},
    net::{SocketAddr, TcpStream},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const ENDPOINT: SocketAddr = SocketAddr::V4(std::net::SocketAddrV4::new(
    std::net::Ipv4Addr::LOCALHOST,
    6502,
));
type Res<T> = Result<T, String>;
fn io(e: std::io::Error) -> String {
    format!("VICE monitor: {e}")
}
fn word(b: &[u8], n: usize) -> Res<u16> {
    Ok(u16::from_le_bytes(
        b.get(n..n + 2)
            .ok_or("short monitor word")?
            .try_into()
            .unwrap(),
    ))
}
fn long(b: &[u8], n: usize) -> Res<u32> {
    Ok(u32::from_le_bytes(
        b.get(n..n + 4)
            .ok_or("short monitor dword")?
            .try_into()
            .unwrap(),
    ))
}
fn items(b: &[u8]) -> Res<Vec<&[u8]>> {
    let count = word(b, 0)?;
    let mut at = 2;
    let mut result = vec![];
    for _ in 0..count {
        let size = *b.get(at).ok_or("missing item")? as usize;
        at += 1;
        result.push(b.get(at..at + size).ok_or("short item")?);
        at += size;
    }
    Ok(result)
}
struct Packet {
    kind: u8,
    id: u32,
    status: u8,
    b: Vec<u8>,
}
pub struct Monitor {
    stream: TcpStream,
    id: u32,
    hit: Option<u32>,
}
impl Monitor {
    fn connect() -> Res<Self> {
        Self::connect_at(ENDPOINT)
    }
    pub(super) fn connect_at(endpoint: SocketAddr) -> Res<Self> {
        let stream=TcpStream::connect_timeout(&endpoint,Duration::from_millis(600)).map_err(|e|format!("Start x64sc with vice_launch or enable its local binary monitor on {endpoint}. {e}"))?;
        stream.set_nodelay(true).map_err(io)?;
        stream
            .set_write_timeout(Some(Duration::from_secs(2)))
            .map_err(io)?;
        Ok(Self {
            stream,
            id: 0,
            hit: None,
        })
    }
    fn packet(&mut self, until: Instant) -> Res<Packet> {
        let left = until
            .checked_duration_since(Instant::now())
            .ok_or("VICE response timeout")?;
        self.stream
            .set_read_timeout(Some(left.max(Duration::from_millis(1))))
            .map_err(io)?;
        let mut h = [0; 12];
        self.stream.read_exact(&mut h).map_err(io)?;
        if h[..2] != [2, 2] {
            return Err("Expected VICE binary API v2".into());
        }
        let size = long(&h, 2)? as usize;
        if size > 2_000_000 {
            return Err("Oversized VICE response".into());
        }
        let mut b = vec![0; size];
        self.stream.read_exact(&mut b).map_err(io)?;
        let p = Packet {
            kind: h[6],
            status: h[7],
            id: long(&h, 8)?,
            b,
        };
        if p.kind == 0x11 && p.b.get(4) == Some(&1) {
            self.hit = Some(long(&p.b, 0)?)
        }
        Ok(p)
    }
    pub(super) fn cmd(&mut self, kind: u8, body: &[u8]) -> Res<Vec<u8>> {
        self.id = self.id.wrapping_add(1);
        let mut req = vec![2, 2];
        req.extend((body.len() as u32).to_le_bytes());
        req.extend(self.id.to_le_bytes());
        req.push(kind);
        req.extend(body);
        self.stream.write_all(&req).map_err(io)?;
        let until = Instant::now() + Duration::from_secs(4);
        loop {
            let p = self.packet(until)?;
            if p.id != self.id {
                continue;
            }
            if p.status != 0 {
                return Err(format!(
                    "VICE command {kind:02X} returned error {:02X}",
                    p.status
                ));
            }
            if p.kind != kind && !(kind == 0x12 && p.kind == 0x11) {
                return Err(format!("Unexpected VICE response {:02X}", p.kind));
            }
            return Ok(p.b);
        }
    }
    pub(super) fn memory(&mut self, start: u16, len: usize, ram: bool) -> Res<Vec<u8>> {
        if len == 0 || len > 65535 || start as usize + len > 65536 {
            return Err("Invalid memory range".into());
        }
        let mut b = vec![0];
        b.extend(start.to_le_bytes());
        b.extend((start + ((len - 1) as u16)).to_le_bytes());
        b.extend([0, ram as u8, 0]); // C64 bank 0 is CPU-visible, 1 is underlying RAM
        let data = self.cmd(1, &b)?;
        if word(&data, 0)? as usize != len || data.len() != len + 2 {
            return Err("Incorrect VICE read length".into());
        }
        Ok(data[2..].to_vec())
    }
    pub(super) fn state(&mut self, s: &Snapshot) -> Res<Value> {
        let mut r = std::collections::BTreeMap::new();
        let (mut pc, mut x, mut y) = (None, 0, 0);
        for field in items(&self.cmd(0x31, &[0])?)? {
            let v = word(field, 1)?;
            let name = match field[0] {
                0 => "A",
                1 => {
                    x = v;
                    "X"
                }
                2 => {
                    y = v;
                    "Y"
                }
                3 => {
                    pc = Some(v);
                    "PC"
                }
                4 => "SP",
                5 => "flags",
                55 => "DDR",
                56 => "port",
                53 => "raster",
                54 => "cycle",
                _ => continue,
            };
            r.insert(name, v);
        }
        let pc = pc.ok_or("No 6510 PC in register packet")?;
        let bytes = self.memory(pc, 3.min(65536 - pc as usize), false)?;
        let ins = emu6502::decode::decode(pc, &bytes);
        let mut effective = None;
        if let Some(i) = ins {
            use AddrModeEnum::*;
            if let Some(base) = i.operand {
                effective = match i.mode {
                    AbsoluteX => Some(base.wrapping_add(x)),
                    AbsoluteY => Some(base.wrapping_add(y)),
                    ZeroPageX => Some((base + x) & 255),
                    ZeroPageY => Some((base + y) & 255),
                    Absolute | ZeroPage => Some(base),
                    _ => None,
                }
            }
        }
        let match_at_pc = ins.and_then(|i| {
            pc.checked_sub(s.base)
                .and_then(|delta| {
                    s.bytes
                        .get(delta as usize..delta as usize + i.size as usize)
                })
                .map(|slice| slice == &bytes[..i.size as usize])
        });
        Ok(
            json!({"pc":hex(pc),"registers_decimal":r,"live_instruction":ins.map(|i|i.to_string()),"effective_address":effective.map(hex),"project_label":s.a.names.get(&pc),"matches_project_at_pc":match_at_pc,"checkpoint":self.hit.take(),"paused":true}),
        )
    }
    pub(super) fn wait(&mut self, ms: u64) -> Res<bool> {
        let until = Instant::now() + Duration::from_millis(ms);
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            self.stream
                .set_read_timeout(Some(left.max(Duration::from_millis(1))))
                .map_err(io)?;
            match self.stream.peek(&mut [0; 1]) {
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                    return Ok(false)
                }
                Err(e) => return Err(io(e)),
                Ok(0) => return Err("VICE disconnected".into()),
                _ => {}
            }
            let p = self.packet(Instant::now() + Duration::from_secs(2))?;
            if matches!(p.kind, 0x62 | 0x61) {
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub(super) fn until(&mut self, s: &Snapshot, addr: u16, access: Access, ms: u64) -> Res<Value> {
        self.state(s)?;
        let mut data = vec![];
        data.extend(addr.to_le_bytes());
        data.extend(addr.to_le_bytes());
        data.extend([
            1,
            1,
            match access {
                Access::Read => 1,
                Access::Write => 2,
                Access::Execute => 4,
            },
            0,
            0,
        ]);
        let id = long(&self.cmd(0x12, &data)?, 0)?;
        let result: Res<Value> = (|| {
            self.cmd(0xaa, &[])?;
            let stopped = self.wait(ms)?;
            let mut status = self.state(s)?;
            status["outcome"] = json!(if status["checkpoint"] == id {
                "hit"
            } else if stopped {
                "other_stop"
            } else {
                "timeout"
            });
            status["watched"] = json!(hex(addr));
            Ok(status)
        })();
        let cleanup = self.cmd(0x13, &id.to_le_bytes());
        let state = result?;
        cleanup?;
        Ok(state)
    }
    pub(super) fn frame(&mut self) -> Res<CallToolResult> {
        let palette = self.cmd(0x91, &[1])?;
        let colors = items(&palette)?;
        let d = self.cmd(0x84, &[1, 0])?;
        let w = word(&d, 4)? as usize;
        let h = word(&d, 6)? as usize;
        let off = long(&d, 0)? as usize + 4;
        if d.get(16) != Some(&8)
            || w == 0
            || h == 0
            || w * h > 1_000_000
            || long(&d, off)? as usize != w * h
        {
            return Err("Unexpected VICE display format".into());
        }
        let pixels = d.get(off + 4..off + 4 + w * h).ok_or("Short frame")?;
        // VICE returns the entire debug buffer. Use its visible rectangle.
        let (x, y, width, height) = (
            word(&d, 8)? as usize,
            word(&d, 10)? as usize,
            word(&d, 12)? as usize,
            word(&d, 14)? as usize,
        );
        if width == 0 || height == 0 || x + width > w || y + height > h {
            return Err("Invalid VICE crop".into());
        }
        let mut rgb = Vec::with_capacity(width * height * 3);
        for &v in pixels
            .chunks_exact(w)
            .skip(y)
            .take(height)
            .flat_map(|row| &row[x..x + width])
        {
            rgb.extend_from_slice(
                colors
                    .get(v as usize)
                    .and_then(|c| c.get(..3))
                    .ok_or("Invalid palette")?,
            )
        }
        let mut png = vec![];
        let mut enc = png::Encoder::new(&mut png, width as u32, height as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.write_header()
            .map_err(|e| e.to_string())?
            .write_image_data(&rgb)
            .map_err(|e| e.to_string())?;
        Ok(CallToolResult::success(vec![ContentBlock::image(
            STANDARD.encode(png),
            "image/png",
        )]))
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    Read,
    Write,
    Execute,
}
#[derive(Deserialize, JsonSchema)]
pub struct Until {
    pub address: String,
    pub access: Access,
    pub timeout_ms: Option<u64>,
}
#[derive(Deserialize, JsonSchema)]
pub struct Memory {
    pub address: String,
    pub count: Option<usize>,
    pub ram: Option<bool>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Resume,
    Step,
    Pause,
    Disconnect,
}
#[derive(Deserialize, JsonSchema)]
pub struct Control {
    pub action: Action,
    pub instructions: Option<u16>,
}
#[derive(Deserialize, JsonSchema)]
pub struct Joy {
    pub port: u8,
    pub bits: u8,
    pub frames: u16,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Image {
    Snapshot,
    Rebuilt,
    Disk,
}
#[derive(Deserialize, JsonSchema)]
pub struct Launch {
    pub image: Option<Image>,
    /// Capture a new entry.vsf from a disk launch. Implies stop_at_entry.
    pub save_entry: Option<bool>,
    /// Set a breakpoint at the project origin during autostart and wait up to 20 seconds.
    pub stop_at_entry: Option<bool>,
}
impl Server {
    pub fn live<T>(&self, f: impl FnOnce(&mut Monitor, &Snapshot) -> Res<T>) -> Res<T> {
        let snap = self.snapshot()?;
        let mut conn = self.vice.lock().map_err(|_| "Monitor unavailable")?;
        if conn.is_none() {
            *conn = Some(Monitor::connect()?)
        }
        let result = f(conn.as_mut().unwrap(), &snap);
        if result.as_ref().is_err_and(|e| {
            e.starts_with("VICE monitor:") || e.contains("disconnected") || e.contains("timeout")
        }) {
            *conn = None
        }
        result
    }
    pub(super) fn snapshot_command(&self, m: &mut Monitor, s: &Snapshot, save: bool) -> Res<Value> {
        let path = self.folder.join("entry.vsf");
        let file = if save {
            path.with_extension("vsf.tmp")
        } else {
            path.clone()
        };
        let name = file.as_os_str().as_encoded_bytes();
        let mut body = if save { vec![0, 1] } else { vec![] };
        body.push(u8::try_from(name.len()).map_err(|_| "Snapshot path exceeds 255 bytes")?);
        body.extend(name);
        if !save {
            if !file.is_file() {
                return Err("Missing entry.vsf. Launch disk with save_entry=true.".into());
            }
            m.cmd(0x42, &body)?;
            m.hit = None;
        }
        let state = m.state(s)?;
        if state["pc"] != hex(s.base) {
            return Err(format!(
                "Expected entry {}, found {}",
                hex(s.base),
                state["pc"]
            ));
        }
        for (i, chunk) in s.bytes.chunks(16384).enumerate() {
            if m.memory(s.base.wrapping_add((i * 16384) as u16), chunk.len(), true)? != chunk {
                return Err("Entry RAM differs from project. Check disk and game.bin before using this snapshot.".into());
            }
        }
        if save {
            if file.symlink_metadata().is_ok() {
                return Err("Temporary snapshot path occupied".into());
            }
            m.cmd(0x41, &body)?;
            std::fs::rename(file, path).map_err(io)?;
        }
        Ok(state)
    }
    pub fn restore(&self) -> Res<String> {
        self.live(|m, s| Ok(self.snapshot_command(m, s, false)?.to_string()))
    }
    pub fn launch(&self, image: Image, stop: bool, save: bool) -> Res<String> {
        if save && !matches!(image, Image::Disk) {
            return Err("save_entry requires image=disk".into());
        }
        let restore = matches!(image, Image::Snapshot);
        let snap = self.snapshot()?;
        let mut conn = self.vice.lock().map_err(|_| "Monitor unavailable")?;
        if conn.is_some() || std::net::TcpListener::bind(ENDPOINT).is_err() {
            return Err("Monitor in use. Disconnect and close the existing emulator before launching another.".into());
        }
        let file = self.folder.join(match image {
            Image::Rebuilt => super::c64::rebuilt(&self.folder)?,
            Image::Disk => "original.d64".to_string(),
            Image::Snapshot => "entry.vsf".to_string(),
        });
        if !file.is_file() {
            return Err(format!("Missing {}", file.display()));
        }
        let mut command = Command::new("/opt/homebrew/bin/x64sc");
        command.args([
            "-default",
            "-pal",
            "-sound",
            "-sounddev",
            "dummy",
            "-sidenginemodel",
            "256",
            "-attach8ro",
            "-autostart-warp",
            "-binarymonitor",
            "-binarymonitoraddress",
            "ip4://127.0.0.1:6502",
            "-autostartprgmode",
            "1",
        ]);
        if !restore {
            command.arg("-autostart").arg(&file);
        }
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(io)?;
        let pid = child.id();
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(100));
            if let Ok(mut m) = Monitor::connect() {
                let mut report = json!({"pid":pid,"autostarting":file.file_name().unwrap_or_default().to_string_lossy()});
                if restore {
                    report["entry"] = self.snapshot_command(&mut m, &snap, false)?;
                    report["restored"] = json!(true);
                } else if stop || save {
                    m.cmd(0xaa, &[])?;
                    std::thread::sleep(Duration::from_millis(150));
                    report["entry"] = m.until(&snap, snap.base, Access::Execute, 20000)?;
                    if save {
                        self.snapshot_command(&mut m, &snap, true)?;
                        report["saved"] = json!("entry.vsf");
                    }
                } else {
                    m.cmd(0xaa, &[])?;
                    report["running"] = json!(true);
                }
                *conn = Some(m);
                return Ok(report.to_string());
            }
        }
        Err("VICE did not open its monitor within 6 seconds".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_incomplete_register_items() {
        assert!(items(&[1, 0, 3, 1, 2]).is_err());
        assert_eq!(items(&[1, 0, 3, 3, 0x20, 8]).unwrap(), [&[3, 0x20, 8]]);
    }

    #[test]
    fn reads_ram_without_side_effects_and_handles_async_hit() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let mut mon = Monitor {
            stream,
            id: 0,
            hit: None,
        };
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut req = [0; 19];
            socket.read_exact(&mut req).unwrap();
            assert_eq!(
                req,
                [2, 2, 8, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0x95, 0xfb, 0x96, 0xfb, 0, 1, 0]
            );
            let mut reply = vec![2, 2, 5, 0, 0, 0, 0x11, 0, 255, 255, 255, 255, 7, 0, 0, 0, 1];
            reply.extend([2, 2, 4, 0, 0, 0, 1, 0, 1, 0, 0, 0, 2, 0, 29, 30]);
            for pair in reply.chunks(2) {
                socket.write_all(pair).unwrap()
            }
        });
        assert!(mon.memory(65535, 2, true).is_err());
        assert_eq!(mon.memory(0xfb95, 2, true).unwrap(), [29, 30]);
        assert_eq!(mon.hit, Some(7));
        server.join().unwrap();
    }
}
