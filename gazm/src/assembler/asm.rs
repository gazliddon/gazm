#![forbid(unused_imports)]
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::{
    assembler::Sizer,
    error::{
        to_user_error, AstError, Diagnostic, DiagnosticBag, ErrorCollectorTrait, GResult,
        GazmErrorKind,
    },
    frontend::{
        tokenize_parallel, tokenize_serial, CpuSpecific, FrontEndError, FrontEndErrorKind,
        TokenStore, TokenizeResult,
    },
    gazmsymbols::SymbolTree,
    lookup::LabelUsageAndDefintions,
    messages::status,
    opts::{BinReference, Opts},
    semantic::{Ast, AstCtx, AstNodeId, AstNodeRef, AstTree},
    status_err,
    vars::{Vars, VarsErrorKind},
};

use grl_sources::{
    fileloader::SourceFileLoader, AsmSource, BinToWrite, ItemType, Position, SourceDatabase,
    SourceErrorType, SourceFile, SourceFiles, SourceInfo, SourceMapping, TextEditTrait,
};
use grl_utils::{FResult, FileIo, PathSearcher};

use super::{
    binary::{AccessType, BinRef, Binary},
    BinaryError,
};

pub struct Assembler {
    pub token_store: TokenStore,
    pub source_file_loader: SourceFileLoader,
    pub cwd: PathBuf,
    pub opts: Opts,

    pub asm_out: AsmOut,
}

/// Collects the output of a project being assembled
// TODO Need to split out Ast and Lookup to a separate struct
//      that handles mapping source code -> binary lookups
#[derive(Debug, Clone, Default)]
pub struct AsmOut {
    /// Holds the symbol ID of the current PC value
    pub pc_symbol_id: Option<SymbolScopeId>,
    /// Direct page value
    pub direct_page: Option<u8>,
    /// Shared with the lookup snapshot after assembly. Mutate via get_symbols_mut.
    pub symbols: Arc<SymbolTree>,
    /// Errors collected so far
    pub errors: DiagnosticBag,
    /// The output binary
    pub binary: Binary,
    /// Maps memory addressses to source code
    pub source_map: SourceMapping,
    /// The Execution address
    pub exec_addr: Option<usize>,
    /// Binary chunks to write out
    pub bin_to_write_chunks: Vec<BinToWrite>,
    /// Final sections from the in-asm `section` directive, persisted into
    /// the v4 metadata header (contract §6).
    pub sections: Vec<crate::sections::SectionDescriptor>,
    /// Total size in bytes of each struct, keyed by the struct's scope id.
    /// `sizeof(Name)` reads this; the old auto-created `Name::size` symbol
    /// is gone.
    pub struct_sizes: std::collections::HashMap<u64, usize>,
    pub ast: Option<Ast>,
    /// Used for mapping labesl to source position
    pub lookup: Option<LabelUsageAndDefintions>,
}

impl AsmOut {
    pub fn set_dp(&mut self, val: u8) {
        self.direct_page = Some(val)
    }
    pub fn reset_dp(&mut self) {
        self.direct_page = None;
    }
    pub fn get_binary_mut(&mut self) -> &mut Binary {
        &mut self.binary
    }
    pub fn get_binary(&self) -> &Binary {
        &self.binary
    }
}

impl AsmOut {
    pub fn add_source_mapping(&mut self, pos: Position, addr: usize, item_type: ItemType) {
        let (logical_range, phys_range) = self.binary.range_to_write_address(addr);
        self.source_map
            .add_mapping(phys_range.clone(), logical_range, &pos, item_type);
    }
}

#[derive(Default, Debug, Clone)]
pub struct LstFile {
    pub lines: Vec<String>,
}

impl LstFile {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn add(&mut self, line: &str) {
        self.lines.push(line.to_string())
    }
}

impl Assembler {
    pub fn compile_node(
        &mut self,
        node: AstNodeRef,
        node_kind: CpuSpecific,
        current_scope_id: u64,
    ) -> GResult<()> {
        cpu_dispatch!(compile, self, node, node_kind, current_scope_id)
    }

    pub(crate) fn size_node(
        &mut self,
        sizer: &mut Sizer,
        id: AstNodeId,
        node_kind: CpuSpecific,
        _current_scope_id: u64,
    ) -> GResult<()> {
        cpu_dispatch!(size, self, sizer, id, node_kind)
    }

    pub fn get_untokenized_files(&self, files: &[(Position, PathBuf)]) -> Vec<(Position, PathBuf)> {
        let mut seen = HashSet::new();
        files
            .iter()
            .cloned()
            .filter_map(
                |(pos, path)| match self.get_tokens_from_full_path(&path).is_some() {
                    true => None,
                    false => Some((pos, path)),
                },
            )
            .filter(|path| seen.insert((*path).clone()))
            .collect()
    }

    pub fn get_project_file(&self) -> FResult<PathBuf> {
        self.get_full_path(&self.opts.project_file)
    }

    pub fn reset_output(&mut self) {
        self.asm_out = AsmOut::from_opts(&self.opts);
    }

    pub fn reset_all(&mut self) {
        // Keep editor-provided source snapshots when rebuilding the context.
        // The normal CLI starts with an empty database, while the LSP may have
        // unsaved buffers that must be used instead of reading from disk.
        let mut new_ctx = Self::new_for_assembly(self.opts.clone()).expect("can't reset all");
        std::mem::swap(
            &mut new_ctx.source_file_loader.sources,
            &mut self.source_file_loader.sources,
        );
        // Reuse tokenized files whose source snapshot is unchanged.  This is
        // particularly important for LSP rebuilds, where editing one file
        // should not force every included file through the lexer again.
        new_ctx.token_store = std::mem::take(&mut self.token_store);
        let cached_files = new_ctx.token_store.tokens.len();
        new_ctx.token_store.tokens.retain(|path, tokenized| {
            new_ctx
                .source_file_loader
                .sources
                .get_source(path)
                .map(|(_, source)| {
                    source.get_entire_source() == tokenized.request.source_file.get_entire_source()
                })
                .unwrap_or(false)
        });
        let changed = cached_files != new_ctx.token_store.tokens.len();
        *self = new_ctx;
        if changed {
            self.token_store.names.prune();
        }
    }

    pub fn get_source_file_loader(&self) -> &SourceFileLoader {
        &self.source_file_loader
    }

    pub fn get_source_file_loader_mut(&mut self) -> &mut SourceFileLoader {
        &mut self.source_file_loader
    }

    pub fn get_token_store_mut(&mut self) -> &mut TokenStore {
        &mut self.token_store
    }

    pub fn get_tokens_from_full_path<P: AsRef<Path>>(&self, file: P) -> Option<&TokenizeResult> {
        self.token_store.get_tokens(&file)
    }

    pub fn sources(&self) -> &SourceFiles {
        &self.source_file_loader.sources
    }

    pub fn sources_mut(&mut self) -> &mut SourceFiles {
        &mut self.source_file_loader.sources
    }

    pub fn get_vars(&self) -> &Vars {
        &self.opts.vars
    }

    pub fn read_source<P: AsRef<Path>>(
        &mut self,
        path: P,
    ) -> Result<&SourceFile, FrontEndErrorKind> {
        let path = self.get_full_path(&path)?;
        // let path_string = path.to_string_lossy();
        // Is it in the cache?
        if let Ok((_, _)) = self.source_file_loader.sources.get_source(&path) {
        } else {
            self.source_file_loader.read_source(&path)?;
        };

        let sf = self
            .source_file_loader
            .sources
            .get_source(&path)
            .map(|(_, b)| b)?;

        Ok(sf)
    }

    // TODO: TIDY  Remove this and do all path expansion in the opts reading
    pub fn expand_path_to_deprecate<P: AsRef<Path>>(
        &self,
        path: P,
    ) -> Result<PathBuf, VarsErrorKind> {
        self.get_vars().expand_vars_in_path(path)
    }

    pub fn get_full_path<P: AsRef<Path>>(&self, path: P) -> FResult<PathBuf> {
        let path = path.as_ref();
        let ret = self.source_file_loader.get_full_path(path)?;
        Ok(ret)
    }

    pub fn asm_source_to_path(&self, a: &AsmSource) -> Option<PathBuf> {
        match a {
            AsmSource::FromStr => None,
            AsmSource::FileId(id) => self
                .source_file_loader
                .sources
                .get_source_file_from_id(*id)
                .ok()
                .map(|sf| sf.file.clone()),
        }
    }

    pub fn get_symbols_mut(&mut self) -> &mut SymbolTree {
        Arc::make_mut(&mut self.asm_out.symbols)
    }

    pub fn get_symbols(&self) -> &SymbolTree {
        &self.asm_out.symbols
    }

    pub fn has_source_info(&self, pos: &Position) -> bool {
        self.get_source_info(pos).is_ok()
    }

    pub fn get_source_info(&self, pos: &Position) -> Result<SourceInfo<'_>, SourceErrorType> {
        self.get_source_file_loader().sources.get_source_info(pos)
    }

    /// Diagnostics may use an enclosing span when generated text has no mapping.
    /// Source maps must continue to use the exact position.
    pub fn find_source_info(&self, node: AstNodeRef<'_>) -> Option<SourceInfo<'_>> {
        std::iter::successors(Some(node), |n| n.parent())
            .find_map(|n| self.get_source_info(&n.value().pos).ok())
    }

    pub(crate) fn ast_error(&self, tree: &AstTree, error: AstError) -> Diagnostic {
        match tree
            .get(error.node_id)
            .and_then(|node| self.find_source_info(node))
        {
            Some(info) => Diagnostic::from_ast_error(error, &info),
            None => Diagnostic::from_ast_error_missing_position(error),
        }
    }

    /// Resolve source information where failure indicates an internal
    /// compiler/source-map contract violation rather than bad assembly input.
    pub fn get_source_info_internal(&self, pos: &Position) -> GResult<SourceInfo<'_>> {
        self.get_source_info(pos).map_err(Into::into)
    }

    pub fn binary_error(&self, node: AstNodeRef, e: BinaryError) -> GazmErrorKind {
        let diagnostic = self.make_user_error(e.to_string(), node, true);
        match e {
            BinaryError::DoesNotFit { .. } => diagnostic
                .with_explanation(crate::help::ErrCode::ValueDoesNotFit)
                .into(),
            _ => diagnostic.into(),
        }
    }

    pub fn binary_error_map<T>(
        &self,
        node: AstNodeRef,
        e: Result<T, BinaryError>,
    ) -> Result<T, GazmErrorKind> {
        if !self.opts.error_mismatches {
            if let Err(BinaryError::DoesNotMatchReference(_r)) = &e {}
        }

        e.map_err(|e| self.binary_error(node, e))
    }

    pub fn write_word(&mut self, val: u16, node: AstNodeRef) -> GResult<()> {
        let ret = self.get_binary_mut().write_word(val);
        self.binary_error_map(node, ret)?;
        Ok(())
    }

    pub fn write_byte(&mut self, val: u8, node: AstNodeRef) -> GResult<()> {
        let ret = self.get_binary_mut().write_byte(val);
        self.binary_error_map(node, ret)?;
        Ok(())
    }

    pub fn write_byte_check_size(&mut self, val: i64, node: AstNodeRef) -> GResult<()> {
        let ret = self.get_binary_mut().write_byte_check_size(val);
        self.binary_error_map(node, ret)?;
        Ok(())
    }

    pub fn write_word_check_size(&mut self, val: i64, node: AstNodeRef) -> GResult<()> {
        let ret = self.get_binary_mut().write_word_check_size(val);
        self.binary_error_map(node, ret)?;
        Ok(())
    }

    pub fn write_long_check_size(&mut self, val: i64, node: AstNodeRef) -> GResult<()> {
        let ret = self.get_binary_mut().write_long_check_size(val);
        self.binary_error_map(node, ret)?;
        Ok(())
    }

    pub fn write_quad_check_size(&mut self, val: i64, node: AstNodeRef) -> GResult<()> {
        let ret = self.get_binary_mut().write_quad_check_size(val);
        self.binary_error_map(node, ret)?;
        Ok(())
    }
}

impl From<&Assembler> for SourceDatabase {
    fn from(c: &Assembler) -> Self {
        let bins: Vec<_> = c
            .asm_out
            .bin_to_write_chunks
            .iter()
            .map(|c| c.bin_desc.clone())
            .collect();
        SourceDatabase::new(
            &c.asm_out.source_map,
            c.sources(),
            &bins,
            c.asm_out.exec_addr,
        )
    }
}

/// Default settings for Context
impl Default for Assembler {
    fn default() -> Self {
        let cwd = std::env::current_dir().unwrap_or_default();
        Self {
            source_file_loader: SourceFileLoader::with_working_dir(&cwd),
            opts: Opts {
                launch_dir: Some(cwd.clone()),
                ..Opts::default()
            },
            cwd,
            token_store: TokenStore::new(),
            asm_out: Default::default(),
        }
    }
}

impl BinRef {
    pub fn from_bin_reference(
        BinReference { file, addr }: BinReference,
        r: std::ops::Range<usize>,
    ) -> Self {
        BinRef::new(file, r, addr)
    }
}

/// Create a Context from the command line Opts
impl TryFrom<Opts> for AsmOut {
    type Error = String;

    fn try_from(opts: Opts) -> Result<AsmOut, String> {
        Ok(Self::from_opts(&opts))
    }
}

impl AsmOut {
    fn from_opts(opts: &Opts) -> Self {
        let mut binary = Binary::new(opts.mem_size, AccessType::ReadWrite);
        binary.set_endianness(opts.cpu.endianness());

        if !opts.bin_references.is_empty() {
            crate::messages::phase("reference_load", || {
                for br in &opts.bin_references {
                    let reference_file = if br.file.is_absolute() {
                        br.file.clone()
                    } else if let Some(dir) = &opts.assemble_dir {
                        dir.join(&br.file)
                    } else {
                        br.file.clone()
                    };
                    match std::fs::read(&reference_file) {
                        Ok(bytes) => binary.add_reference_chunk(
                            br.file.clone(),
                            br.addr..br.addr + bytes.len(),
                            bytes,
                        ),

                        Err(_) => {
                            status_err!(
                                "Cannot load binary ref file {}",
                                reference_file.to_string_lossy()
                            )
                        }
                    }
                }
            });
        }
        let mut ret = Self {
            errors: DiagnosticBag::new(opts.max_errors),
            binary,
            ..Default::default()
        };

        ret.add_default_symbols(opts);
        ret
    }
}

impl AsmOut {
    /// Add in default symbols from build
    pub fn add_default_symbols(&mut self, opts: &Opts) {
        let mut write = Arc::make_mut(&mut self.symbols).get_root_writer();
        if let Err(error) = write.create_or_set_scope("gazm") {
            status_err!("Cannot create default gazm scope: {error}");
            return;
        }
        if let Err(error) = write.create_and_set_symbol("mem_size", opts.mem_size as i64) {
            status_err!("Cannot create default mem_size symbol: {error}");
        }
    }
}

/// Create a Context from the command line Opts
impl TryFrom<Opts> for Assembler {
    type Error = String;

    fn try_from(mut opts: Opts) -> Result<Self, String> {
        let launch_dir = match &opts.launch_dir {
            Some(dir) => dir,
            None => opts
                .launch_dir
                .insert(std::env::current_dir().map_err(|e| e.to_string())?),
        };
        if !launch_dir.is_absolute() {
            return Err("The launch directory must be absolute".into());
        }
        let cwd = match &opts.assemble_dir {
            Some(dir) => launch_dir.join(dir),
            None => launch_dir.to_owned(),
        };
        // Output resets and configured reference ROMs use the same project root.
        opts.assemble_dir = Some(cwd.clone());
        let source_file_loader = SourceFileLoader::with_working_dir(launch_dir);
        let asm_out = AsmOut::from_opts(&opts);
        let token_store = TokenStore::new();

        let mut ret = Self {
            token_store,
            source_file_loader,
            cwd,
            asm_out,
            opts,
        };
        ret.source_file_loader.add_search_path(&ret.cwd);

        let file = ret.get_project_file().map_err(|e| e.to_string())?;

        if let Some(dir) = file.parent() {
            ret.get_source_file_loader_mut().add_search_path(dir);
        }

        Ok(ret)
    }
}

impl Assembler {
    /// Create an Assembler
    pub fn new(opts: Opts) -> Result<Self, String> {
        Assembler::try_from(opts)
    }

    /// Create an assembler target from a project-owned source snapshot.
    ///
    /// `SourceFiles` is cheap to clone because `SourceFile` shares its text
    /// buffers copy-on-write. Each target still receives independent token,
    /// AST, symbol, and output state.
    pub fn new_with_sources(opts: Opts, sources: SourceFiles) -> Result<Self, String> {
        let mut assembler = Self::new(opts)?;
        assembler.source_file_loader.sources = sources;
        Ok(assembler)
    }

    fn new_for_assembly(opts: Opts) -> Result<Self, String> {
        let mut asm = Self::new(opts)?;
        // Keep collecting diagnostics after a mismatch unless strict reference
        // checking was requested. This applies on both first and later builds.
        if !asm.opts.error_mismatches {
            asm.collect_reference_mismatches();
        }
        Ok(asm)
    }

    /// Assemble a fresh target without resetting it and rereading its ROMs.
    /// Use `assemble` on an existing instance to apply edits or changed options.
    pub fn assemble_once(opts: Opts) -> GResult<Self> {
        let mut asm = Self::new_for_assembly(opts).map_err(GazmErrorKind::Misc)?;
        asm.assemble_project()?;
        Ok(asm)
    }

    /// Rebuild from the current options, preserving editor snapshots.
    pub fn assemble(&mut self) -> GResult<()> {
        self.reset_all();
        self.assemble_project()
    }

    /// Reassemble the project keeping the same caches
    /// but clearing the assembly output
    pub fn reassemble(&mut self) -> GResult<()> {
        self.reset_output();
        self.assemble_project()
    }

    /// Tokenize the project file and all of its includes
    /// Converts errors into a GResult
    fn tokenize_project(&mut self) -> GResult<()> {
        if self.opts.no_async {
            status("Lexing and parsing serially", |_| tokenize_serial(self))
        } else {
            status("Lexing and parsing in parallel", |_| {
                tokenize_parallel(self)
            })
        }
        .map_err(|errors| {
            let mut err_col = DiagnosticBag::new(1000);

            for fe_err in errors.to_vec() {
                let diagnostic = self.to_diagnostic(fe_err);
                err_col.push(diagnostic);
            }

            GazmErrorKind::Diagnostics(err_col)
        })
        .inspect(|_| {
            let files = self.source_file_loader.sources.id_to_source_file.len();
            let lines: usize = self
                .source_file_loader
                .sources
                .id_to_source_file
                .values()
                .map(|source| source.get_text().num_of_lines())
                .sum();
            crate::messages::record_parse_stats(files, lines);
        })
    }

    fn to_diagnostic(&self, err: FrontEndError) -> Diagnostic {
        match self.get_source_info(&err.position) {
            Ok(source_info) => to_user_error(err, source_info.source_file).into(),
            // Loading/config errors carry a synthetic position with no
            // backing file; report the message alone rather than panicking.
            Err(_) => {
                let d = Diagnostic::error(err.kind.to_string(), err.position, PathBuf::new());
                match err.kind.help_code() {
                    Some(code) => d.with_explanation(code),
                    None => d,
                }
            }
        }
    }

    pub fn set_pc_symbol(&mut self, val: usize) -> Result<(), SymbolError> {
        let id = self.get_pc_symbol_id();
        self.get_symbols_mut().set_value_for_id(id, val as i64)
    }

    pub fn set_pc_symbol_internal(&mut self, val: usize) -> GResult<()> {
        self.set_pc_symbol(val).map_err(|error| {
            crate::error::InternalCompilerError::symbol("setting PC", error).into()
        })
    }

    pub fn get_pc_symbol_id(&mut self) -> SymbolScopeId {
        if let Some(id) = self.asm_out.pc_symbol_id {
            id
        } else {
            let mut writer = self.get_symbols_mut().get_root_writer();

            let pc_symbol_id = writer
                .set_or_create_and_set_symbol("*", 0)
                .expect("Can't make PC symbol");

            self.asm_out.pc_symbol_id = Some(pc_symbol_id);
            pc_symbol_id
        }
    }

    fn assemble_project(&mut self) -> GResult<()> {
        let standalone =
            std::env::var_os("GAZM_IR_ONLY").as_deref() == Some(std::ffi::OsStr::new("1"));
        #[cfg(not(feature = "ir-verify"))]
        if standalone {
            return Err("GAZM_IR_ONLY requires the ir-verify build feature"
                .to_string()
                .into());
        }
        #[cfg(feature = "ir-verify")]
        let use_ir = {
            use crate::cpukind::CpuKind::*;
            let verify =
                std::env::var_os("GAZM_VERIFY_IR").as_deref() == Some(std::ffi::OsStr::new("1"));
            if standalone && verify {
                return Err("choose either GAZM_IR_ONLY or GAZM_VERIFY_IR"
                    .to_string()
                    .into());
            }
            let supported = matches!(
                self.opts.cpu,
                CpuZ80 | Cpu6809 | Cpu6800 | Cpu6502 | Cpu68000 | CpuJagrisc
            );
            if standalone && !supported {
                return Err(format!("IR-only mode does not support {:?}", self.opts.cpu).into());
            }
            supported
                && (standalone
                    || verify
                    || (cfg!(test)
                        && matches!(self.opts.cpu, CpuZ80 | Cpu6502 | Cpu68000 | CpuJagrisc)))
        };
        self.tokenize_project()?;
        let file = self.get_project_file()?;
        let AstCtx { docs, ast_tree, .. } = AstCtx::from_file(self, &file)?;
        #[cfg(feature = "ir-verify")]
        let ir = if use_ir {
            Some(crate::messages::phase("ir_lower", || {
                super::ir::lower(self, &ast_tree)
            })?)
        } else {
            None
        };
        #[cfg(feature = "ir-verify")]
        let ir_layout = ir
            .as_ref()
            .map(|program| {
                crate::messages::phase("ir_layout", || {
                    program.module.layout(1_000_000).map_err(|e| {
                        let message = match e.error {
                            gazm_ir::Error::SectionOverflow(id) => format!(
                                "Section '{}' overflowed",
                                program.section_name(id).unwrap_or("<unknown>")
                            ),
                            gazm_ir::Error::InvalidByteRange => {
                                "incbin range outside file".to_string()
                            }
                            gazm_ir::Error::UndocumentedOpcode => {
                                "Undocumented opcode. Set allow-undocumented = true to enable it"
                                    .to_string()
                            }
                            gazm_ir::Error::OutsideLoop => {
                                "break or continue outside a loop".to_string()
                            }
                            gazm_ir::Error::WhileLimit => {
                                "while exceeded 65536 iterations".to_string()
                            }
                            gazm_ir::Error::Budget => {
                                "IR layout exceeded its work budget".to_string()
                            }
                            other => format!("IR layout: {other:?}"),
                        };
                        match ast_tree.tree.get(e.source) {
                            Some(node) => {
                                GazmErrorKind::from(self.make_user_error(message, node, true))
                            }
                            None => GazmErrorKind::from(message),
                        }
                    })
                })
            })
            .transpose()?;

        status("Compiling", |_| {
            #[cfg(feature = "ir-verify")]
            if standalone {
                let (Some(ir), Some(layout)) = (&ir, &ir_layout) else {
                    return Err(GazmErrorKind::from("IR layout missing".to_string()));
                };
                crate::messages::record_plan_entries(layout.visits());
                return crate::messages::phase("ir_emission", || {
                    super::ir::emit(self, &ast_tree, ir, layout)
                });
            }
            let plan = crate::messages::phase("sizing", || super::sizer::size(self, &ast_tree))?;
            crate::messages::record_plan_entries(plan.entries().len());
            // Non-fatal diagnostics raised during sizing (e.g. a failed
            // `assert`) must still fail the build, like semantic-phase
            // diagnostics do.
            if self.asm_out.errors.has_errors() {
                return Err(GazmErrorKind::Diagnostics(self.asm_out.errors.clone()));
            }
            #[cfg(feature = "ir-verify")]
            if let (Some(ir), Some(layout)) = (&ir, &ir_layout) {
                return super::ir::verify(ir, layout, self, &ast_tree, &plan);
            }
            crate::messages::phase("emission", || {
                super::compile::compile(self, &ast_tree, &plan)
            })?;
            Ok::<(), GazmErrorKind>(())
        })?;

        if !self.opts.skip_lookup {
            self.asm_out.lookup = Some(status("Lookup", |_| {
                LabelUsageAndDefintions::from_shared(
                    &ast_tree,
                    Arc::clone(&self.asm_out.symbols),
                    docs,
                )
            }));
        }
        self.asm_out.ast = Some(ast_tree);
        Ok(())
    }
}

// Symbol
use crate::gazmsymbols::{SymbolError, SymbolScopeId};

impl Assembler {
    pub fn set_symbol_value(
        &mut self,
        symbol_id: SymbolScopeId,
        val: usize,
    ) -> Result<(), SymbolError> {
        self.get_symbols_mut()
            .set_symbol_for_id(symbol_id, val as i64)
    }

    pub fn set_symbol_value_internal(
        &mut self,
        symbol_id: SymbolScopeId,
        val: usize,
    ) -> GResult<()> {
        self.set_symbol_value(symbol_id, val).map_err(|error| {
            crate::error::InternalCompilerError::symbol("setting a resolved symbol", error).into()
        })
    }
}

// File fuunction
impl Assembler {
    pub fn get_file_size<P: AsRef<Path>>(&self, path: P) -> GResult<usize> {
        let ret = self.get_source_file_loader().get_size(path)?;
        Ok(ret)
    }

    pub fn read_binary_file<P: AsRef<Path>>(&mut self, path: P) -> GResult<(PathBuf, Vec<u8>)> {
        let ret = self.get_source_file_loader_mut().read_binary(path)?;
        Ok(ret)
    }

    pub fn read_binary_file_chunk<P: AsRef<Path>>(
        &mut self,
        path: P,
        r: std::ops::Range<usize>,
    ) -> GResult<(PathBuf, Vec<u8>)> {
        let ret = self
            .get_source_file_loader_mut()
            .read_binary_chunk(path, r)?;
        Ok(ret)
    }
}

impl Assembler {
    pub fn get_binary_extents<P: AsRef<Path>>(
        &self,
        asm: &Assembler,
        file_name: P,
        node: AstNodeRef,
        current_scope_id: u64,
    ) -> GResult<std::ops::Range<usize>> {
        let data_len = asm.get_file_size(&file_name)?;

        // `.incbin "file"` (whole file) or `.incbin "file", offset, size`.
        let mut children = node.children();
        if let (Some(offset), Some(size)) = (children.next(), children.next()) {
            let offset = asm.eval_node(offset, current_scope_id)?;
            let size = asm.eval_node(size, current_scope_id)?;
            // Check the half-open range directly. Computing the last
            // byte underflows on an empty include and can wrap on bad input.
            let range = usize::try_from(offset)
                .ok()
                .zip(usize::try_from(size).ok())
                .and_then(|(start, len)| start.checked_add(len).map(|end| start..end))
                .filter(|range| range.end <= data_len);
            return range.ok_or_else(|| {
                asm.make_user_error(
                    format!("Trying to grab {offset:04X} {size:04X} from file size {data_len:X}"),
                    node,
                    true,
                )
                .into()
            });
        }

        Ok(0..data_len)
    }

    pub fn get_binary(&self) -> &Binary {
        &self.asm_out.binary
    }

    pub fn get_binary_mut(&mut self) -> &mut Binary {
        &mut self.asm_out.binary
    }

    pub fn collect_reference_mismatches(&mut self) {
        self.asm_out.binary.collect_reference_mismatches();
    }

    pub fn add_bin_to_write<P: AsRef<Path>>(
        &mut self,
        path: P,
        range: std::ops::Range<usize>,
    ) -> GResult<PathBuf> {
        let physical_address = range.start;
        let count = range.len();

        let data = self
            .asm_out
            .binary
            .get_bytes(physical_address, count)?
            .to_vec();

        let path = path.as_ref();
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.cwd.join(path)
        };
        // Save a record of the file Written
        // this goes into the written sym file eventually
        let bin_to_write = BinToWrite::new(data, &path, range);
        self.asm_out.bin_to_write_chunks.push(bin_to_write);

        // return the path written to, may have been expanded
        Ok(path)
    }
}

// Fixup
impl Assembler {
    pub fn add_source_mapping(&mut self, pos: &Position, pc: usize, kind: ItemType) {
        self.asm_out.add_source_mapping(*pos, pc, kind)
    }

    pub fn make_user_error<S: Into<String>>(
        &self,
        err: S,
        node: AstNodeRef,
        is_failure: bool,
    ) -> Diagnostic {
        match self.find_source_info(node) {
            Some(info) => Diagnostic::from_text(err, &info, is_failure),
            None => Diagnostic::without_position(err, is_failure),
        }
    }
}

#[cfg(test)]
mod directory_tests {
    use super::*;

    #[test]
    fn fresh_assembly_respects_reference_policy_and_rebuilds_reread_roms() {
        let dir = std::env::temp_dir().join(format!("gazm-refs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.gazm"), "    org $1000\n    fcb 1, 2\n").unwrap();
        let rom = dir.join("ref.bin");
        std::fs::write(&rom, [9, 2]).unwrap();
        let mut opts = Opts {
            assemble_dir: Some(dir.clone()),
            project_file: "main.gazm".into(),
            bin_references: vec![BinReference {
                file: "ref.bin".into(),
                addr: 0x1000,
            }],
            ..Default::default()
        };
        let mut asm = Assembler::assemble_once(opts.clone()).unwrap();
        assert_eq!(asm.get_binary().reference_mismatches().len(), 1);
        assert_eq!(asm.get_binary().get_bytes(0x1000, 2).unwrap(), &[1, 2]);

        opts.error_mismatches = true;
        assert!(matches!(
            Assembler::assemble_once(opts),
            Err(GazmErrorKind::Diagnostic(_))
        ));
        std::fs::write(&rom, [1, 2]).unwrap();
        asm.assemble().unwrap();
        assert!(asm.get_binary().reference_mismatches().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn launch_and_project_directories_survive_resets() {
        // Use a different launch directory without changing the process cwd
        // underneath concurrent tests.
        let launch = std::env::temp_dir().join(format!("gazm-launch-{}", std::process::id()));
        let project = launch.join("project");
        let src = project.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("main.gazm"), "    org $1000\n    include \"shared.gazm\"\n    include \"leaf.gazm\"\n    writebin \"result.bin\",$1000,2\n").unwrap();
        std::fs::write(launch.join("shared.gazm"), "    fcb 1\n").unwrap();
        std::fs::write(project.join("shared.gazm"), "    fcb 2\n").unwrap();
        std::fs::write(src.join("leaf.gazm"), "    fcb 3\n").unwrap();
        let mut asm = Assembler::new(Opts {
            launch_dir: Some(launch.clone()),
            assemble_dir: Some("project".into()),
            project_file: "src/main.gazm".into(),
            ..Default::default()
        })
        .unwrap();
        for _ in 0..2 {
            asm.assemble().unwrap();
            assert_eq!(asm.cwd, project);
            assert_eq!(asm.get_binary().get_bytes(0x1000, 2).unwrap(), &[1, 3]);
            assert_eq!(
                asm.asm_out.bin_to_write_chunks[0].bin_desc.file,
                project.join("result.bin")
            );
        }
        asm.reassemble().unwrap();
        assert_eq!(asm.get_binary().get_bytes(0x1000, 2).unwrap(), &[1, 3]);
        std::fs::remove_dir_all(launch).unwrap();
    }
}
