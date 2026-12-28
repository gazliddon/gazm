//! Optional per-file syntax cache. Only the parser's immutable tree crosses
//! process boundaries. Rebuild include paths, scopes and outputs every run.
use super::{AstNodeKind, NodeId, TokenizeRequest, TokenizeResult};
use crate::{
    cpukind::CpuKind,
    error::NewErrorCollector,
    opts::Opts,
    semantic::{AstTree, ItemWithPos},
};
use bincode::Options;
use grl_sources::{AsmSource, Position};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};
use xxhash_rust::xxh3::xxh3_128;

// Limit the cost of damaged files. A larger source can still assemble normally.
const MAX_BYTES: u64 = 32 << 20;
const MAX_NODES: usize = 256_000;

#[derive(serde::Serialize, serde::Deserialize, PartialEq)]
struct Key {
    path: u128,
    options: u128,
    source: u128,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Record<T> {
    from_file: bool,
    line: u32,
    column: u32,
    start: u32,
    end: u32,
    item: T,
}

pub(super) struct Cache {
    dir: PathBuf,
    options: u128,
    target: u128,
}

impl Cache {
    pub(super) fn new(opts: &Opts) -> Option<Self> {
        if !opts.ast_cache
            || !matches!(
                opts.cpu,
                CpuKind::Cpu6809 | CpuKind::Cpu6800 | CpuKind::Cpu6502 | CpuKind::CpuZ80
            )
        {
            return None;
        }
        // Instruction IDs are local to the compiled ISA tables. Invalidate
        // development builds too, even if the package version hasn't changed.
        let exe = fs::metadata(std::env::current_exe().ok()?).ok()?;
        let options = bincode::serialize(&(
            env!("CARGO_PKG_VERSION"),
            exe.len(),
            exe.modified().ok()?,
            opts.cpu,
            opts.madmac_compat,
            opts.max_errors,
            opts.vars.sorted_entries(),
        ))
        .ok()?;
        let dir = opts.assemble_dir.as_ref()?.join(".gazm/ast-v1");
        fs::create_dir_all(&dir).ok()?;
        Some(Self {
            dir,
            options: xxh3_128(&options),
            target: xxh3_128(opts.target_name.as_deref().unwrap_or_default().as_bytes()),
        })
    }

    pub(super) fn parse(&self, request: TokenizeRequest) -> (TokenizeResult, bool) {
        let source = &request.source_file;
        let path_hash = xxh3_128(source.file.as_os_str().as_encoded_bytes());
        // Replace the previous revision in place so edits don't accumulate files.
        let key = Key {
            path: path_hash,
            options: self.options,
            source: xxh3_128(source.get_entire_source().as_bytes()),
        };
        let file = self
            .dir
            .join(format!("{path_hash:032x}-{:032x}.ast", self.target));
        if let Some(tree) = read(&file, &key, &request) {
            let errors = NewErrorCollector::new(request.opts.max_errors);
            return (request.finish(tree, errors), true);
        }
        let result = request.to_result();
        if !result.has_errors() {
            if let Some(bytes) = encode(&key, &result.tree) {
                publish(&file, &bytes);
            }
        }
        (result, false)
    }
}

// A reader sees an entire old or new entry even when two targets race.
fn publish(path: &Path, bytes: &[u8]) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let temp = path.with_extension(format!(
        "{}.{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    if let Ok(mut f) = fs::File::create_new(&temp) {
        let written = f.write_all(bytes);
        drop(f);
        if written.and_then(|_| fs::rename(&temp, path)).is_err() {
            let _ = fs::remove_file(temp);
        }
    }
}

// Keep allocation order for local labels, and traversal order for sibling
// links. No pointer, shared arena, or process-specific file ID is persisted.
fn encode(key: &Key, tree: &AstTree) -> Option<Vec<u8>> {
    let count = tree.nodes().len();
    if count > MAX_NODES {
        return None;
    }
    let mut buf = Vec::with_capacity(count * 48 + 80);
    bincode::serialize_into(&mut buf, &(key, count as u32)).ok()?;
    for n in tree.nodes() {
        let v = n.value();
        let pos = v.pos;
        let range = pos.range();
        let record = Record {
            from_file: pos.src() != AsmSource::FromStr,
            line: pos.line() as u32,
            column: pos.col() as u32,
            start: range.start as u32,
            end: range.end as u32,
            item: &v.item,
        };
        bincode::serialize_into(&mut buf, &record).ok()?;
    }
    for n in tree.root().descendants().skip(1) {
        let edge = (n.parent()?.id().index() as u32, n.id().index() as u32);
        bincode::serialize_into(&mut buf, &edge).ok()?;
    }
    buf.extend_from_slice(&xxh3_128(&buf).to_le_bytes());
    (buf.len() <= MAX_BYTES as usize).then_some(buf)
}

fn read(path: &Path, key: &Key, req: &TokenizeRequest) -> Option<AstTree> {
    let f = fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len > MAX_BYTES {
        return None;
    }
    let mut data = Vec::with_capacity(len as usize);
    f.take(len + 1).read_to_end(&mut data).ok()?;
    if data.len() as u64 != len {
        return None;
    }
    let (payload, checksum) = data.split_at_checked(data.len().checked_sub(16)?)?;
    if xxh3_128(payload).to_le_bytes() != checksum {
        return None;
    }
    decode(payload, key, req)
}

fn decode(mut bytes: &[u8], key: &Key, req: &TokenizeRequest) -> Option<AstTree> {
    let (stored, count): (Key, u32) = bincode::deserialize_from(&mut bytes).ok()?;
    let count = count as usize;
    if &stored != key || count == 0 || count > MAX_NODES {
        return None;
    }
    let text = req.source_file.get_entire_source();
    let mut node = || {
        let record: Record<AstNodeKind> = bincode::DefaultOptions::new()
            .with_fixint_encoding()
            .with_limit(bytes.len() as u64)
            .deserialize_from(&mut bytes)
            .ok()?;
        // The backends assume opcode IDs came from their current ISA tables.
        if let AstNodeKind::TargetSpecific(cpu) = &record.item {
            use super::CpuSpecific;
            use crate::{cpu6800::frontend::NodeKind6800, cpu6809::frontend::NodeKind6809};
            match cpu {
                CpuSpecific::CpuZ80(op) => {
                    let crate::cpu_z80::frontend::NodeKindZ80::OpCode(id, _) = op else {
                        return None;
                    };
                    emuz80::isa::ROWS.get(id.0)?;
                }
                CpuSpecific::Cpu6809(NodeKind6809::OpCode(id, _)) => {
                    crate::cpu6809::assembler::ISA_DBASE
                        .instructions()
                        .get(id.0)?;
                }
                CpuSpecific::Cpu6800(NodeKind6800::OpCode(id, _)) => {
                    emu6800::cpu_core::DBASE.get_instruction_info_from_opcode(id.0)?;
                }
                _ => {}
            }
        }
        let range = record.start as usize..record.end as usize;
        text.get(range.clone())?;
        let src = if record.from_file {
            req.source_file.file_id
        } else {
            AsmSource::FromStr
        };
        let pos = Position::new(record.line as usize, record.column as usize, range, src);
        Some(ItemWithPos {
            item: record.item,
            pos,
        })
    };
    // A file can move to another include site without its contents changing.
    let mut root = node()?;
    let AstNodeKind::TokenizedFile(path, parent) = &mut root.item else {
        return None;
    };
    if path != &req.source_file.file {
        return None;
    }
    parent.clone_from(&req.parent);
    let mut tree = AstTree::with_capacity(root, count);
    for _ in 1..count {
        tree.orphan(node()?);
    }
    // Only attach a fresh node below an already reachable parent.
    for _ in 1..count {
        let (p, c): (u32, u32) = bincode::deserialize_from(&mut bytes).ok()?;
        if c == 0 || c as usize >= count || p as usize >= count {
            return None;
        }
        let parent = NodeId::at(p as usize);
        let child = NodeId::at(c as usize);
        if (p != 0 && tree.get(parent)?.parent().is_none()) || tree.get(child)?.parent().is_some() {
            return None;
        }
        tree.append_detached(parent, child);
    }
    bytes.is_empty().then_some(tree)
}

#[cfg(test)]
mod tests {
    use super::*;
    use grl_sources::SourceFile;

    #[test]
    fn reload_preserves_node_ids_and_rebinds_source_and_parent() {
        let text="    org $1000\nentry:\n    ldb #4\n    leax 1,x\n    bne entry\n    include \"other.gazm\"\n";
        let request = |id, parent: &str| {
            let source = SourceFile::new("unit.gazm", text, AsmSource::FileId(id));
            let mut request = TokenizeRequest::for_single_source_file(source, &Opts::default());
            request.parent = Some(parent.into());
            request
        };
        let first = request(1, "a").to_result();
        assert!(!first.has_errors());
        let key = Key {
            path: 0,
            options: 1,
            source: 2,
        };
        let bytes = encode(&key, &first.tree).unwrap();
        let second = request(9, "b");
        let payload = &bytes[..bytes.len() - 16];
        let tree = decode(payload, &key, &second).unwrap();
        let fresh = second.to_result();
        assert_eq!(tree, *fresh.tree);
        assert!(decode(&payload[..payload.len() - 1], &key, &request(1, "a")).is_none());
    }

    #[test]
    fn cache_rejects_stale_options_and_contents() {
        let dir = std::env::temp_dir().join(format!("gazm-ast-options-{}", std::process::id()));
        let mut opts = Opts {
            assemble_dir: Some(dir.clone()),
            ast_cache: true,
            ..Default::default()
        };
        let parse = |opts: &Opts, text: &str| {
            let req = TokenizeRequest::for_single_source_file(
                SourceFile::new("unit.gazm", text, AsmSource::FileId(1)),
                opts,
            );
            Cache::new(opts).unwrap().parse(req)
        };
        let src = "    fcb 1\n";
        assert!(!parse(&opts, src).1);
        assert!(parse(&opts, src).1);
        assert!(!parse(&opts, "    fcb 2\n").1);
        assert!(!parse(&opts, src).1);
        opts.vars.set_var("FOO", "1");
        assert!(!parse(&opts, src).1);
        opts.cpu = CpuKind::Cpu6800;
        assert!(!parse(&opts, src).1);
        assert!(parse(&opts, src).1);
        opts.madmac_compat = !opts.madmac_compat;
        assert!(!parse(&opts, src).1);
        opts.cpu = CpuKind::Cpu6502;
        let program = "    lda $20,x\n    lda >$20\n    bne target\ntarget: nop\n";
        let (fresh, hit) = parse(&opts, program);
        assert!(!hit && !fresh.has_errors());
        let (cached, hit) = parse(&opts, program);
        assert!(hit);
        assert_eq!(fresh.tree, cached.tree);
        opts.cpu = CpuKind::CpuZ80;
        let program = "    ld a,(ix-2)\n    set 4,(iy),b\n    jr nz,target\ntarget: nop\n";
        let (fresh, hit) = parse(&opts, program);
        assert!(!hit && !fresh.has_errors());
        let (cached, hit) = parse(&opts, program);
        assert!(hit);
        assert_eq!(fresh.tree, cached.tree);
        opts.cpu = CpuKind::Cpu68000;
        assert!(Cache::new(&opts).is_none());
        fs::remove_dir_all(dir).unwrap();
    }
}
