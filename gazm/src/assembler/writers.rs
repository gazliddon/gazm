#![forbid(unused_imports)]
use super::Assembler;

use crate::{
    astformat, debug_mess,
    error::GResult,
    info_mess, interesting_mess,
    messages::{info, measured, phase, record_phase, status},
    opts::BinReference,
    status_err,
};

use grl_sources::SourceDatabase;
use grl_utils::{hash::get_hash, FileIo};

use anyhow::Context as AnyContext;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

// Version 3 reflects the compact source-mapping indexes and single-separator
// symbol syntax serialization; version 4 adds the optional `TargetInfo`
// header block (flag bit 0). Files without the header stay version 3 so
// consumers that predate the header keep loading them (contract §3/§4).
const ARTIFACT_VERSION: u16 = 3;
/// v4: header present, bincode (positional). Frozen for old-file compat.
const ARTIFACT_VERSION_WITH_HEADER: u16 = 4;
/// v5: header present, rmp-serde named map (evolvable — contract §4).
const ARTIFACT_VERSION_NAMED_HEADER: u16 = 5;
const FLAG_HAS_TARGET_INFO: u16 = 0x0001;

/// Per-build target identity embedded at v4. Field order and types must
/// match `gazm-metadata`'s `TargetInfo` exactly — bincode 1.x is
/// layout-sensitive and the reader deserializes this block. Append-only:
/// new fields go at the end with `#[serde(default)]` (contract §4).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct TargetInfo {
    target_name: String,
    cpu: crate::cpukind::CpuKind,
    mem_size: usize,
    exec_addr: Option<usize>,
    bin_references: Vec<BinReference>,
    checksums: Vec<RomChecksum>,
    sections: Vec<Section>,
    tool_version: String,
    #[serde(default)]
    struct_sizes: Vec<StructSize>,
}

/// A struct's total size in bytes, e.g. `Proc -> 15`. Mirror of
/// `gazm-metadata`'s `StructSize`.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct StructSize {
    name: String,
    size: usize,
}

/// Mirror of `gazm-metadata`'s `RomChecksum` (same field order).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct RomChecksum {
    name: String,
    addr: usize,
    size: usize,
    sha1: String,
}

/// Mirror of `gazm-metadata`'s `Section` (same field order). Note the
/// `AccessType` variant order here matches the reader's
/// (`Read, Write, ReadWrite`), which differs from the assembler's own
/// `AccessType` — that is why this mirror exists.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Section {
    name: String,
    logical_range: std::ops::Range<usize>,
    physical_range: std::ops::Range<usize>,
    access: AccessType,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
enum AccessType {
    Read,
    Write,
    ReadWrite,
}

// Timings travel with the result because either encoder can run on a
// different Rayon worker from the one capturing the target report.
struct EncodedArtifact {
    bytes: Vec<u8>,
    serialize: std::time::Duration,
    envelope: std::time::Duration,
}

fn encode_artifact<T: Serialize>(
    magic: &[u8; 4],
    target_info: Option<&TargetInfo>,
    value: &T,
    capacity: usize,
) -> GResult<EncodedArtifact> {
    // Stream the payload straight into its envelope. The body length is
    // unknown until serialization finishes, so backpatch it at the end.
    const LENGTH: std::ops::Range<usize> = 8..16;
    const PREFIX: usize = LENGTH.end;
    let (bytes, envelope) = measured(|| -> GResult<Vec<u8>> {
        let (version, flags) = if target_info.is_some() {
            (ARTIFACT_VERSION_NAMED_HEADER, FLAG_HAS_TARGET_INFO)
        } else {
            (ARTIFACT_VERSION, 0)
        };
        let mut bytes = Vec::with_capacity(4096 + capacity);
        bytes.extend_from_slice(magic);
        bytes.extend_from_slice(&version.to_le_bytes());
        bytes.extend_from_slice(&flags.to_le_bytes());
        bytes.extend_from_slice(&0u64.to_le_bytes());
        if let Some(info) = target_info {
            // Version 5 carries a length-prefixed MessagePack named map.
            bytes.extend_from_slice(&0u64.to_le_bytes());
            rmp_serde::encode::write_named(&mut bytes, info)
                .context("Unable to serialize TargetInfo header")?;
            let size = u64::try_from(bytes.len() - PREFIX - 8)
                .context("TargetInfo header is too large")?;
            bytes[PREFIX..PREFIX + 8].copy_from_slice(&size.to_le_bytes());
        }
        Ok(bytes)
    });
    let mut bytes = bytes?;
    let (result, serialize) = measured(|| bincode::serialize_into(&mut bytes, value));
    result.context("Unable to serialize binary artifact")?;
    let body_len = u64::try_from(bytes.len() - PREFIX).context("Binary artifact is too large")?;
    bytes[LENGTH].copy_from_slice(&body_len.to_le_bytes());
    Ok(EncodedArtifact {
        bytes,
        serialize,
        envelope,
    })
}

fn join_paths<P: AsRef<Path>, I: Iterator<Item = P>>(i: I, sep: &str) -> String {
    let z: Vec<String> = i.map(|s| s.as_ref().to_string_lossy().into()).collect();
    z.join(sep)
}

impl Assembler {
    fn output_path<P: AsRef<Path>>(&self, path: P) -> GResult<std::path::PathBuf> {
        let path = self.expand_path_to_deprecate(path)?;
        Ok(if path.is_absolute() {
            path
        } else {
            self.cwd.join(path)
        })
    }

    /// Write any outputs that need writing
    pub fn write_outputs(&mut self) -> GResult<()> {
        status("Writing files", |_| {
            self.write_roms_and_metadata()?;
            self.write_deps_file()?;
            self.write_ast_file()?;
            Ok(())
        })
    }

    fn write_roms_and_metadata(&mut self) -> GResult<()> {
        let (dirs, dir_time) = measured(|| -> GResult<()> {
            let mut previous = None;
            for bin_to_write in &self.asm_out.bin_to_write_chunks {
                if let Some(parent) = bin_to_write.bin_desc.file.parent() {
                    if previous == Some(parent) {
                        continue;
                    }
                    previous = Some(parent);
                    fs::create_dir_all(parent)
                        .with_context(|| format!("Unable to create output directory {parent:?}"))?;
                }
            }
            Ok(())
        });
        record_phase("rom_directories", dir_time);
        dirs?;
        let chunks = &self.asm_out.bin_to_write_chunks;
        let overlap = !chunks.is_empty()
            && matches!(
                self.opts.metadata,
                Some(crate::opts::Metadata::Derived(true) | crate::opts::Metadata::File(_))
            );
        // Repeated destinations must keep their original write order.
        let parallel = chunks.len() > 1 && {
            let mut paths = std::collections::HashSet::with_capacity(chunks.len());
            chunks
                .iter()
                .all(|chunk| paths.insert(&chunk.bin_desc.file))
        };
        let write = || {
            let save = |chunk: &grl_sources::BinToWrite| {
                let file = &chunk.bin_desc.file;
                fs::write(file, &chunk.data)
                    .with_context(|| format!("Unable to write binary file {file:?}"))
            };
            measured(|| {
                if parallel {
                    // Use coarse batches to limit contention while the two
                    // metadata encoders share the pool.
                    let batch = if overlap { chunks.len() / 2 } else { 1 };
                    chunks
                        .par_iter()
                        .with_min_len(batch)
                        .map(save)
                        .collect::<Vec<_>>()
                } else {
                    chunks.iter().map(save).collect()
                }
            })
        };

        let (results, write_time, metadata) = info("Writing binary chunks", |_| {
            let encode = || self.encode_metadata();
            if !overlap {
                let (results, elapsed) = write();
                return (results, elapsed, encode());
            }
            // Keep metadata timings on the target thread. Both jobs borrow
            // the ROMs, and the scope joins all writes before metadata is saved.
            let mut results = Vec::new();
            let mut elapsed = std::time::Duration::ZERO;
            let metadata = rayon::in_place_scope(|scope| {
                scope.spawn(|_| (results, elapsed) = write());
                encode()
            });
            (results, elapsed, metadata)
        });
        record_phase("rom_write", write_time);
        record_phase("write_roms", dir_time + write_time);
        for (chunk, result) in chunks.iter().zip(results) {
            result?;
            let desc = &chunk.bin_desc;
            self.source_file_loader
                .add_to_files_written(desc.file.clone());
            debug_mess!(
                "Written binary: {:?} ${:x} ${:x}",
                desc.file,
                desc.addr.start,
                desc.addr.len()
            );
        }
        // Preserve error precedence and never replace metadata after a failed ROM write.
        phase("checksums", || self.checksum_report());
        if let Some((path, data)) = metadata? {
            Self::write_metadata(&path, &data)?;
        }
        Ok(())
    }

    /// Encode the source map and symbols in parallel into one bundle.
    /// Versioned envelopes let readers reject unsupported formats.
    ///
    /// Writing is driven by the `metadata` option (contract §5):
    /// `metadata = true` writes the derived `<target>.meta` bundle, a
    /// string names the bundle file explicitly, and an absent option
    /// writes nothing. The bundle holds the source-map and symbols v5
    /// envelopes concatenated back to back, each carrying the
    /// `TargetInfo` header. The old two-file `.map`/`.sym` layout is
    /// removed.
    fn encode_metadata(&self) -> GResult<Option<(PathBuf, Vec<u8>)>> {
        let Some((target, bundle_path)) = self.metadata_paths()? else {
            return Ok(None);
        };

        // The header is part of the metadata bundle.
        let target_info = phase("metadata_target_info", || {
            Some(TargetInfo {
                target_name: target,
                cpu: self.opts.cpu,
                mem_size: self.opts.mem_size,
                exec_addr: self.asm_out.exec_addr,
                bin_references: self.opts.bin_references.clone(),
                checksums: self
                    .opts
                    .checksums
                    .iter()
                    .map(|(name, c)| RomChecksum {
                        name: name.clone(),
                        addr: c.addr,
                        size: c.size,
                        sha1: c.sha1.clone(),
                    })
                    .collect(),
                sections: self
                    .asm_out
                    .sections
                    .iter()
                    .map(|s| Section {
                        name: s.name.clone(),
                        logical_range: s.logical_range.clone(),
                        physical_range: s.physical_range.clone(),
                        access: match s.access_type {
                            crate::assembler::AccessType::ReadWrite => AccessType::ReadWrite,
                            crate::assembler::AccessType::ReadOnly => AccessType::Read,
                        },
                    })
                    .collect(),
                tool_version: env!("CARGO_PKG_VERSION").to_string(),
                struct_sizes: self
                    .asm_out
                    .struct_sizes
                    .iter()
                    .filter_map(|(scope_id, size)| {
                        let name = self
                            .get_symbols()
                            .get_scope_info_from_id(*scope_id)
                            .map(|info| info.name.clone());
                        name.map(|name| StructSize { name, size: *size })
                    })
                    .collect(),
            })
        });

        // Capacity hints only. The source buffer will also hold the symbol
        // envelope, so leave room for it before encoding either payload.
        let symbols_size = self.get_symbols().symbols().len()
            * std::mem::size_of::<crate::gazmsymbols::SymbolInfo>();
        let map = &self.asm_out.source_map;
        let bundle_size = symbols_size
            + std::mem::size_of_val(map.mappings.as_slice())
            + std::mem::size_of_val(map.addr_to_mapping.as_slice())
            + std::mem::size_of_val(map.phys_addr_to_mapping.as_slice());
        // Both envelopes are built in parallel, then concatenated into
        // the single bundle file.
        let (source, symbols) = phase("metadata_encode", || {
            rayon::join(
                || {
                    let (database, snapshot_time) = measured(|| {
                        SourceDatabase::serialization_view(
                            &self.asm_out.source_map,
                            self.sources(),
                            self.asm_out
                                .bin_to_write_chunks
                                .iter()
                                .map(|chunk| chunk.bin_desc.clone())
                                .collect(),
                            self.asm_out.exec_addr,
                            bundle_path.clone(),
                        )
                    });
                    (
                        encode_artifact(b"GZMP", target_info.as_ref(), &database, bundle_size),
                        snapshot_time,
                    )
                },
                || {
                    encode_artifact(
                        b"GZSY",
                        target_info.as_ref(),
                        self.get_symbols(),
                        symbols_size,
                    )
                },
            )
        });
        // These jobs overlap. metadata_encode is the elapsed time for both.
        let (source, snapshot) = source;
        record_phase("metadata_snapshot", snapshot);
        let source = source?;
        let symbols = symbols?;
        record_phase("metadata_source_serialize", source.serialize);
        record_phase("metadata_symbols_serialize", symbols.serialize);
        record_phase("metadata_source_envelope", source.envelope);
        record_phase("metadata_symbols_envelope", symbols.envelope);

        let data = phase("metadata_bundle", || {
            // Reuse the source envelope instead of copying both into a third buffer.
            let mut data = source.bytes;
            data.extend_from_slice(&symbols.bytes);
            data
        });

        Ok(Some((bundle_path, data)))
    }

    fn write_metadata(bundle_path: &Path, data: &[u8]) -> GResult<()> {
        if let Some(parent) = bundle_path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Unable to create output directory {parent:?}"))?;
        }
        phase("metadata_write", || fs::write(bundle_path, data))
            .with_context(|| format!("Unable to write {bundle_path:?}"))?;
        interesting_mess!("Written metadata bundle: {}", bundle_path.to_string_lossy());
        Ok(())
    }

    pub fn write_ast_file(&mut self) -> GResult<()> {
        if let Some(ast_file) = &self.opts.ast_file {
            let ast_file = self.output_path(ast_file)?;
            if let Some(parent) = ast_file.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("Unable to create output directory {parent:?}"))?;
            }

            interesting_mess!("Writing ast: {}", ast_file.to_string_lossy());

            if let Some(ast) = &self.asm_out.ast {
                let x = astformat::as_string(ast.as_ref().root());
                fs::write(&ast_file, x).with_context(|| {
                    format!("Unable to write list file {}", ast_file.to_string_lossy())
                })?;
            } else {
                status_err!("No AST file to write");
            }
        }
        Ok(())
    }

    /// The metadata bundle target name and output path (contract §5), or
    /// `None` when the `metadata` option does not request one.  The target
    /// name is the configured `[[targets]] name`, falling back to the
    /// project file stem; the file is the derived `<target>.meta` for
    /// `metadata = true` or the configured name, resolved through
    /// `output_path` (the build directory). Shared by the metadata and
    /// deps writers so the derivation lives in one place.
    fn metadata_paths(&self) -> GResult<Option<(String, std::path::PathBuf)>> {
        let target = self.opts.target_name.clone().unwrap_or_else(|| {
            self.opts
                .project_file
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "gazm".to_string())
        });
        let Some(bundle_name) = self
            .opts
            .metadata
            .as_ref()
            .and_then(|m| m.bundle_name(&target))
        else {
            return Ok(None);
        };
        Ok(Some((target, self.output_path(bundle_name)?)))
    }

    pub fn write_deps_file(&mut self) -> GResult<()> {
        if let Some(deps) = &self.opts.deps_file {
            if let Some((_, bundle_file)) = self.metadata_paths()? {
                let deps = self.output_path(deps)?;
                let sf = self.get_source_file_loader();
                let read = join_paths(sf.get_files_read().iter(), " \\\n");
                let written = join_paths(sf.get_files_written().iter(), " \\\n");
                let deps_line_2 = format!("{written} : {:?}", bundle_file);
                let deps_line = format!("{deps_line_2}\n{:?} : {read}", bundle_file);

                interesting_mess!("Writing deps file: {deps:?}");

                if let Some(parent) = deps.parent() {
                    fs::create_dir_all(parent)
                        .with_context(|| format!("Unable to create output directory {parent:?}"))?;
                }

                std::fs::write(&deps, deps_line)
                    .with_context(|| format!("Unable to write {deps:?}"))?;
            }
        }

        Ok(())
    }

    fn checksum_report(&self) {
        if !self.opts.checksums.is_empty() {
            let mut errors = vec![];

            for (name, csum) in &self.opts.checksums {
                let data = self
                    .get_binary()
                    .get_bytes(csum.addr, csum.size)
                    .expect("Binary error");
                let this_hash = get_hash(data);
                let expected_hash = csum.sha1.to_lowercase();

                if this_hash != expected_hash {
                    let hash = format!("{name} : {this_hash} != {expected_hash}");
                    errors.push(hash);
                }
            }

            if errors.is_empty() {
                info_mess!("✅: {} Checksums correct", self.opts.checksums.len())
            } else {
                crate::messages::error_message(format_args!("❌ : Mismatched Checksums"));
                for name in errors {
                    status_err!("{name} : ❌");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opts::{Metadata, Opts};

    use gazm_metadata::envelope::{AccessType as ReaderAccess, CpuKind as ReaderCpu};
    use gazm_metadata::{decode_artifact, Magic};

    fn sample_target_info() -> TargetInfo {
        TargetInfo {
            target_name: "stargate".to_string(),
            cpu: crate::cpukind::CpuKind::Cpu6809,
            mem_size: 94208,
            exec_addr: Some(0xE000),
            bin_references: vec![BinReference {
                file: "orig/roms/01".into(),
                addr: 0x0000,
            }],
            checksums: vec![RomChecksum {
                name: "rom_1".into(),
                addr: 0x0000,
                size: 0x1000,
                sha1: "f003a5a9319c4eb8991fa2aae3f10c72d6b8e81a".into(),
            }],
            sections: vec![Section {
                name: "lo_rom".into(),
                logical_range: 0x0000..0x9000,
                physical_range: 0x0000..0x9000,
                access: AccessType::Read,
            }],
            tool_version: "test".into(),
            struct_sizes: vec![StructSize {
                name: "Proc".into(),
                size: 15,
            }],
        }
    }

    /// No header: version 3, flags 0, `target_info = None` — the layout
    /// v3 consumers already read.
    #[test]
    fn artifact_without_header_round_trips_as_v3() {
        let payload: Vec<u32> = vec![1, 2, 3];
        let bytes = encode_artifact(b"GZMP", None, &payload, 0).unwrap().bytes;

        let art = decode_artifact(&bytes, Magic::SourceMap).unwrap();
        assert_eq!(art.version, ARTIFACT_VERSION);
        assert_eq!(art.flags, 0);
        assert!(art.target_info.is_none());

        let decoded: Vec<u32> = bincode::deserialize(art.payload).unwrap();
        assert_eq!(decoded, payload);
    }

    /// With header: version 5 (named map), flag bit 0, and every
    /// `TargetInfo` field decodes through the real reader with identical
    /// values.
    #[test]
    fn artifact_with_header_round_trips_through_reader() {
        let info = sample_target_info();
        let payload: Vec<u32> = vec![7, 8];
        let bytes = encode_artifact(b"GZSY", Some(&info), &payload, 0)
            .unwrap()
            .bytes;

        let art = decode_artifact(&bytes, Magic::Symbols).unwrap();
        assert_eq!(art.payload, bincode::serialize(&payload).unwrap());
        let header = rmp_serde::to_vec_named(&info).unwrap();
        assert_eq!(&bytes[24..24 + header.len()], header);

        assert_eq!(art.version, ARTIFACT_VERSION_NAMED_HEADER);
        assert_eq!(art.flags, FLAG_HAS_TARGET_INFO);

        let got = art.target_info.expect("header present");
        assert_eq!(got.target_name, "stargate");
        assert_eq!(got.cpu, ReaderCpu::Cpu6809);
        assert_eq!(got.mem_size, 94208);
        assert_eq!(got.exec_addr, Some(0xE000));
        assert_eq!(got.bin_references.len(), 1);
        assert_eq!(got.bin_references[0].file.to_string_lossy(), "orig/roms/01");
        assert_eq!(got.bin_references[0].addr, 0x0000);
        assert_eq!(got.checksums.len(), 1);
        assert_eq!(got.checksums[0].name, "rom_1");
        assert_eq!(
            got.checksums[0].sha1,
            "f003a5a9319c4eb8991fa2aae3f10c72d6b8e81a"
        );
        assert_eq!(got.sections.len(), 1);
        assert_eq!(got.sections[0].name, "lo_rom");
        assert_eq!(got.sections[0].logical_range, 0x0000..0x9000);
        assert_eq!(got.sections[0].access, ReaderAccess::Read);
        assert_eq!(got.tool_version, "test");

        let decoded: Vec<u32> = bincode::deserialize(art.payload).unwrap();
        assert_eq!(decoded, payload);
    }

    #[test]
    fn batch_source_maps_follow_metadata_output() {
        use crate::opts::BuildType;

        let dir = std::env::temp_dir();
        let path = dir.join(format!("gazm_batch_map_{}.gazm", std::process::id()));
        std::fs::write(&path, "    org $1000\n    fcb $12, $34\n").unwrap();
        let mut asm = Assembler::new(Opts {
            project_file: path.clone(),
            assemble_dir: Some(dir),
            build_type: BuildType::Check,
            metadata: Some(Metadata::Derived(true)),
            ..Default::default()
        })
        .unwrap();

        // Library callers can inspect a checked program without writing files.
        asm.assemble().unwrap();
        assert!(asm.asm_out.source_map.get_mapping(0x1000).is_some());
        for (mode, metadata, mapped) in [
            (BuildType::Check, Some(Metadata::Derived(true)), false),
            (
                BuildType::Build,
                Some(Metadata::File("out.meta".into())),
                true,
            ),
            (BuildType::Build, Some(Metadata::Derived(false)), false),
            (BuildType::Build, Some(Metadata::Derived(true)), true),
            (BuildType::Build, None, false),
        ] {
            asm.opts.build_type = mode;
            asm.opts.metadata = metadata;
            asm.opts.configure_batch();
            asm.reassemble().unwrap();
            let map = &asm.asm_out.source_map;
            assert_eq!(map.get_mapping(0x1000).is_some(), mapped);
            if !mapped {
                assert!(map.mappings.is_empty());
                assert!(map.addr_to_mapping.is_empty());
                assert!(map.phys_addr_to_mapping.is_empty());
            }
            assert_eq!(
                asm.get_binary().get_bytes(0x1000, 2).unwrap(),
                &[0x12, 0x34]
            );
        }
        std::fs::remove_file(path).unwrap();
    }

    /// End to end: `metadata = true` writes `<target>.meta` with the
    /// header, the in-asm sections are persisted, and the reader's
    /// `Target::load_file` accepts the bundle.
    #[test]
    fn metadata_bundle_written_by_assembler_loads_in_reader() {
        let src = r#"
            section rom_01, start = $1000, size = $1000
            nop
            put $2000
            fcb $12, $34
            section dp_ram, start = $9800, size = $100
            rmb 2
        "#;
        let dir = std::env::temp_dir();
        let path = dir.join("gazm_metadata_bundle_test.gazm");
        std::fs::write(&path, src).unwrap();

        let opts = Opts {
            project_file: path.clone(),
            assemble_dir: Some(dir.clone()),
            metadata: Some(Metadata::Derived(true)),
            target_name: Some("mytest".to_string()),
            ..Default::default()
        };
        let mut asm = Assembler::new(opts).unwrap();
        asm.opts.configure_batch();
        let res = asm.assemble();
        assert!(res.is_ok(), "Assembly failed: {:?}", res.err());
        // One source file keeps map ordering deterministic. Compare both
        // v5 payloads with their owned equivalents before testing the reader.
        let bundle = dir.join("mytest.meta");
        {
            let map = &asm.asm_out.source_map;
            let owned =
                SourceDatabase::for_serialization(map, asm.sources(), vec![], None, bundle.clone());
            let view = SourceDatabase::serialization_view(
                map,
                asm.sources(),
                vec![],
                None,
                bundle.clone(),
            );
            assert_eq!(
                bincode::serialize(&owned).unwrap(),
                bincode::serialize(&view).unwrap()
            );
            let symbols = asm.get_symbols();
            let snapshot = grl_symbols::serialize::Seriablizable::from(symbols);
            assert_eq!(
                bincode::serialize(&snapshot).unwrap(),
                bincode::serialize(symbols).unwrap()
            );
        }
        let (result, _, timing) = crate::messages::capture(|| asm.write_outputs());
        result.unwrap();
        for name in [
            "metadata_target_info",
            "metadata_snapshot",
            "metadata_source_serialize",
            "metadata_source_envelope",
            "metadata_symbols_serialize",
            "metadata_symbols_envelope",
            "metadata_encode",
            "metadata_bundle",
            "metadata_write",
        ] {
            assert!(timing.phases.contains_key(name), "missing {name}");
        }

        let target = gazm_metadata::Target::load_file(&bundle).unwrap();
        // The writer omits runtime indexes. The reader must still resolve
        // the instruction in both directions while the source exists.
        let map = &target.source_map;
        let loc = map.location_at(0x1000).unwrap();
        assert_eq!(map.source_text(&loc).unwrap().trim(), "nop");
        assert_eq!(map.addresses_for(loc.file_id, loc.line), [0x1000]);

        // PUT relocates the data in the ROM without changing the logical PC.
        let data = map.location_at(0x1001).unwrap();
        assert_eq!(map.source_text(&data).unwrap().trim(), "fcb $12, $34");
        assert_eq!(map.location_at_physical(0x2000).unwrap().line, data.line);
        assert!(map.location_at(0x2000).is_none());
        assert!(map.location_at_physical(0x1001).is_none());
        let records = &asm.asm_out.source_map.mappings;
        assert_eq!(
            records
                .iter()
                .filter(|m| m.line == data.line && m.file_id == data.file_id)
                .count(),
            1
        );
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&bundle);

        let info = target.info.expect("v5 header present");
        assert_eq!(info.target_name, "mytest");
        assert_eq!(info.cpu, ReaderCpu::Cpu6809);

        let rom = info
            .sections
            .iter()
            .find(|s| s.name == "rom_01")
            .expect("rom_01 persisted");
        assert_eq!(rom.logical_range.start, 0x1000);
        assert!(rom.logical_range.end > 0x1000);
        assert_eq!(rom.access, ReaderAccess::ReadWrite);

        // The single `nop` must show up as an instruction boundary.
        assert!(!target.source_map.boundaries().is_empty());
    }

    #[test]
    fn repeated_rom_path_keeps_last_write() {
        let path = std::env::temp_dir().join(format!("gazm-repeat-{}.bin", std::process::id()));
        let mut asm = Assembler::new(Opts::default()).unwrap();
        asm.add_bin_to_write(&path, 0..1).unwrap();
        asm.add_bin_to_write(&path, 1..3).unwrap();
        asm.write_outputs().unwrap();
        assert_eq!(fs::read(&path).unwrap().len(), 2);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn failed_rom_write_preserves_previous_metadata() {
        let dir = std::env::temp_dir().join(format!("gazm-rom-failure-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let bundle = dir.join("previous.meta");
        fs::write(&bundle, b"previous").unwrap();
        let mut asm = Assembler::new(Opts {
            assemble_dir: Some(dir.clone()),
            metadata: Some(Metadata::File(bundle.to_string_lossy().into_owned())),
            ..Default::default()
        })
        .unwrap();
        // A directory is a valid parent but cannot be opened as a ROM file.
        asm.add_bin_to_write(&dir, 0..1).unwrap();
        assert!(asm.write_outputs().is_err());
        assert_eq!(fs::read(&bundle).unwrap(), b"previous");
        fs::remove_file(bundle).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    /// metadata absent + no explicit paths -> nothing written.
    #[test]
    fn metadata_absent_writes_nothing() {
        let dir = std::env::temp_dir();
        let path = dir.join("gazm_metadata_absent_test.gazm");
        std::fs::write(&path, "nop\n").unwrap();

        let opts = Opts {
            project_file: path.clone(),
            assemble_dir: Some(dir.clone()),
            target_name: Some("quiet".to_string()),
            ..Default::default()
        };
        let mut asm = Assembler::new(opts).unwrap();
        let res = asm.assemble();
        assert!(res.is_ok(), "Assembly failed: {:?}", res.err());
        asm.write_outputs().unwrap();
        let _ = std::fs::remove_file(&path);

        assert!(!dir.join("quiet.meta").exists());
    }
}
