//! Per-file frontend cache. Only immutable syntax or file IR crosses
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
// A large record stream can be decoded in disjoint ranges. Small files
// and the existing AST cache have no index or extra tasks.
const CHUNK: usize = 2048;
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

fn ir_cache_dir(opts: &Opts) -> Option<PathBuf> {
    if let Some(root) = std::env::var_os("GAZM_CACHE_DIR") {
        let root = PathBuf::from(root);
        return root.is_absolute().then(|| root.join("ir-v1"));
    }
    // Anchor the cache to the config even when invoked from another directory.
    // Don't let a checkout redirect automatic cache writes through symlinks.
    let root = opts.assemble_dir.as_ref()?.join(".gazm");
    let dir = root.join("ir-v1");
    (!root.is_symlink() && !dir.is_symlink()).then_some(dir)
}

impl Cache {
    pub(super) fn new(opts: &Opts) -> Option<Self> {
        if !(opts.ast_cache || opts.ir_cache)
            || !matches!(
                opts.cpu,
                CpuKind::Cpu6809
                    | CpuKind::Cpu6800
                    | CpuKind::Cpu6502
                    | CpuKind::CpuZ80
                    | CpuKind::Cpu68000
                    | CpuKind::CpuJagrisc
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
        let dir = if opts.ir_cache {
            ir_cache_dir(opts)?
        } else {
            opts.assemble_dir.as_ref()?.join(".gazm/ast-v1")
        };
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
        let suffix = if request.opts.ir_cache { "ir" } else { "ast" };
        let file = self
            .dir
            .join(format!("{path_hash:032x}-{:032x}.{suffix}", self.target));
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
    if let Some(program) = &tree.program {
        // Frame the two sections so large modules can be decoded in parallel.
        let prefix = buf.len();
        buf.extend_from_slice(&[0; 4]);
        bincode::DefaultOptions::new()
            .serialize_into(&mut buf, program)
            .ok()?;
        let size = u32::try_from(buf.len() - prefix - 4).ok()?;
        buf[prefix..prefix + 4].copy_from_slice(&size.to_le_bytes());
    }
    let indexed = tree.program.is_some() && count > CHUNK;
    let offsets = buf.len();
    if indexed {
        buf.resize(offsets + 4 * count.div_ceil(CHUNK), 0);
    }
    for (i, n) in tree.nodes().enumerate() {
        if indexed && i % CHUNK == 0 {
            let index = offsets + 4 * (i / CHUNK);
            let start = u32::try_from(buf.len() - offsets).ok()?;
            buf[index..index + 4].copy_from_slice(&start.to_le_bytes());
        }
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
    if !req.opts.ir_cache {
        return decode_tree(bytes, count, req);
    }
    let size: u32 = bincode::deserialize_from(&mut bytes).ok()?;
    let (program, records) = bytes.split_at_checked(size as usize)?;
    let read_program = || {
        let result: super::file_ir::Program = bincode::DefaultOptions::new()
            .with_limit(size as u64)
            .deserialize(program)
            .ok()?;
        result.validate(count)?;
        Some(Box::new(result))
    };
    let read_records = || decode_tree(records, count, req);
    let (program, tree) = if !req.opts.no_async && bytes.len() >= super::lexer::MIN_PARALLEL_BYTES {
        rayon::join(read_program, read_records)
    } else {
        (read_program(), read_records())
    };
    let mut tree = tree?;
    tree.program = Some(program?);
    Some(tree)
}

pub(super) fn validate_instruction(cpu: &super::CpuSpecific) -> Option<()> {
    use super::CpuSpecific;
    use crate::{cpu6800::frontend::NodeKind6800, cpu6809::frontend::NodeKind6809};
    match cpu {
        CpuSpecific::Cpu68000(crate::cpu68000::frontend::NodeKind68000::OpCode(row, _)) => {
            emu68000::isa::Dbase::get().entries.get(*row)?;
        }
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

    Some(())
}

fn decode_tree(mut bytes: &[u8], count: usize, req: &TokenizeRequest) -> Option<AstTree> {
    let expanded = req.expanded_source();
    let text = expanded
        .as_deref()
        .unwrap_or_else(|| req.source_file.get_entire_source());
    let decode_node = |bytes: &mut &[u8]| {
        let record: Record<AstNodeKind> = bincode::DefaultOptions::new()
            .with_fixint_encoding()
            .with_limit(bytes.len() as u64)
            .deserialize_from(bytes)
            .ok()?;
        // The backends assume opcode IDs came from their current ISA tables.
        if let AstNodeKind::TargetSpecific(cpu) = &record.item {
            validate_instruction(cpu)?;
        } else if let AstNodeKind::FileOp { index, folded } = &record.item {
            if !req.opts.ir_cache || *index as usize >= count || *folded as usize > MAX_NODES {
                return None;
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
    // The edge list always has one fixed-width (parent, child) pair per
    // non-root node. Decode only the payloads concurrently. Link them in
    // traversal order below, after all chunk boundaries have been checked.
    let mut tree = if req.opts.ir_cache && count > CHUNK {
        use rayon::prelude::*;
        let edge_size = (count - 1) * 8;
        let (records, edges) = bytes.split_at_checked(bytes.len().checked_sub(edge_size)?)?;
        bytes = edges;
        let chunks = count.div_ceil(CHUNK);
        let mut offsets: Vec<_> = records
            .get(..4 * chunks)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_le_bytes(*b) as usize)
            .collect();
        if offsets[0] != 4 * chunks {
            return None;
        }
        offsets.push(records.len());
        let mut values = vec![
            ItemWithPos {
                item: AstNodeKind::BlankLine,
                pos: Position::default()
            };
            count
        ];
        let read = |(i, items): (usize, &mut [ItemWithPos])| {
            let mut stream = records.get(offsets[i]..offsets[i + 1])?;
            for item in items {
                *item = decode_node(&mut stream)?;
            }
            stream.is_empty().then_some(())
        };
        if req.opts.no_async {
            values.chunks_mut(CHUNK).enumerate().try_for_each(read)?;
        } else {
            values
                .par_chunks_mut(CHUNK)
                .enumerate()
                .try_for_each(read)?;
        }
        AstTree::from_values(values)
    } else {
        let mut tree = AstTree::with_capacity(decode_node(&mut bytes)?, count);
        for _ in 1..count {
            tree.orphan(decode_node(&mut bytes)?);
        }
        tree
    };
    // A file can move to another include site without its contents changing.
    let AstNodeKind::TokenizedFile(path, parent) = &mut tree.value_mut(NodeId::at(0)).item else {
        return None;
    };
    if path != &req.source_file.file {
        return None;
    }
    parent.clone_from(&req.parent);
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
        opts.cpu = CpuKind::Cpu65c02;
        assert!(Cache::new(&opts).is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn jaguar_cache_round_trips_instructions_and_expanded_positions() {
        let dir = std::env::temp_dir().join(format!("gazm-ast-jaguar-{}", std::process::id()));
        let gpu = r#"    MACRO twice
    movei #$12345678,\1
    addq #1,\1
    ENDM
    twice r4
    twice r5
    twice r6
    nop
"#;
        for (cpu, text) in [
            (
                CpuKind::Cpu68000,
                "start: move.l #7,d0\n    movem.l d0-d3/a1,-(sp)\n    bra start\n",
            ),
            (CpuKind::CpuJagrisc, gpu),
        ] {
            let opts = Opts {
                cpu,
                assemble_dir: Some(dir.clone()),
                ast_cache: true,
                madmac_compat: true,
                ..Default::default()
            };
            let cache = Cache::new(&opts).unwrap();
            let parse = |src: &str| {
                cache.parse(TokenizeRequest::for_single_source_file(
                    SourceFile::new("unit.s", src, AsmSource::FileId(1)),
                    &opts,
                ))
            };
            let (fresh, hit) = parse(text);
            assert!(!hit && !fresh.has_errors(), "{cpu:?}");
            if cpu == CpuKind::CpuJagrisc {
                assert!(fresh
                    .tree
                    .nodes()
                    .any(|node| node.value().pos.range().end > text.len()));
            }
            let (cached, hit) = parse(text);
            assert!(hit, "{cpu:?}");
            assert_eq!(fresh.tree, cached.tree);
            assert!(!parse(&format!("{text}    nop\n")).1);
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
