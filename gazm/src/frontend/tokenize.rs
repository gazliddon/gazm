#![deny(unused_imports)]

use super::{AstNodeKind, FrontEndError, FrontEndErrorKind, GazmParser, ParseArena};

use crate::{
    assembler::Assembler,
    debug_mess,
    error::{ErrorCollectorTrait, NewErrorCollector},
    opts::Opts,
};

use grl_sources::{
    fileloader::{PreparedSource, SourceFileLoader},
    Position, SourceFile,
};
use grl_utils::Stack;

use crate::semantic::{AstNodeId, AstTree, ItemWithPos};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use thiserror::Error;

////////////////////////////////////////////////////////////////////////////////
#[derive(Debug, Clone)]
pub struct TokenizeRequest {
    pub(crate) names: super::LabelNames,
    pub source_file: SourceFile,
    pub requested_file: PathBuf,
    pub parent: Option<PathBuf>,
    pub opts: Opts,
    pub include_stack: IncludeStack,
    pub opt_pos: Option<Position>,
}

impl TokenizeRequest {
    pub fn for_single_source_file(source_file: SourceFile, opts: &Opts) -> Self {
        Self {
            names: Default::default(),
            requested_file: source_file.file.clone(),
            source_file,
            opts: opts.clone(),
            parent: None,
            include_stack: Default::default(),
            opt_pos: None,
        }
    }
}

impl TokenizeRequest {
    pub fn get_file_name_string(&self) -> String {
        self.source_file.file.to_string_lossy().to_string()
    }
    pub fn get_file_name(&self) -> &PathBuf {
        &self.source_file.file
    }
}

#[derive(Debug, Clone)]
pub struct TokenizeResult {
    /// Immutable indexed syntax owned by the current source snapshot.
    pub tree: Arc<AstTree>,
    pub(crate) includes: Vec<AstNodeId>,
    pub request: TokenizeRequest,
    pub errors: NewErrorCollector<FrontEndError>,
}

impl TokenizeResult {
    pub fn has_errors(&self) -> bool {
        self.errors.has_errors()
    }

    pub fn get_includes(&self) -> Vec<(Position, PathBuf)> {
        self.includes
            .iter()
            .map(|&id| {
                let value = self.tree.get(id).unwrap().value();
                (value.pos, value.item.unwrap_include().unwrap().clone())
            })
            .collect()
    }
}

impl TryInto<TokenizeResult> for TokenizeRequest {
    type Error = FrontEndError;

    fn try_into(self) -> Result<TokenizeResult, Self::Error> {
        Ok(self.to_result())
    }
}

impl TokenizeRequest {
    pub fn to_result(mut self) -> TokenizeResult {
        let (mut tree, errors) = self.tokenize();
        if self.opts.uses_file_ir() && tree.program.is_none() && !errors.has_errors() {
            super::file_ir::lower(&mut tree, self.opts.cpu);
        }
        self.finish(tree, errors)
    }

    pub(super) fn finish(
        self,
        tree: AstTree,
        errors: NewErrorCollector<FrontEndError>,
    ) -> TokenizeResult {
        #[cfg(feature = "frontend-profile")]
        let started = std::time::Instant::now();
        let includes = tree
            .root()
            .descendants()
            .filter(|n| matches!(n.value().item, AstNodeKind::Include(_)))
            .map(|n| n.id())
            .collect();
        #[cfg(feature = "frontend-profile")]
        super::profile::record(|p| p.includes_ns = super::profile::elapsed(started));
        TokenizeResult {
            tree: Arc::new(tree),
            includes,
            errors,
            request: self,
        }
    }

    /// Positions in a parsed or cached tree refer to the expanded input.
    pub(super) fn expanded_source(&self) -> Option<String> {
        // The JRISC backend uses rmac-style text macros (`MACRO name` /
        // `ENDM` with `\1`..`\N` parameters and `\~label` local labels),
        // which no token-level grammar can express. Expand them on the
        // source text first; the lexer never sees a backslash.
        // Retain the original snapshot on the request for cache validation.
        if self.opts.cpu != crate::cpukind::CpuKind::CpuJagrisc {
            return None;
        }
        let text = self.source_file.get_entire_source();
        let expanded = crate::cpujrisc::preprocess::expand_jrisc_macros(text);
        (expanded != text).then_some(expanded)
    }

    pub fn tokenize(&mut self) -> (AstTree, NewErrorCollector<FrontEndError>) {
        use crate::frontend::{lex_for_parser, LexErrorKind};

        let source = &self.source_file;
        let expanded_file = self
            .expanded_source()
            .map(|expanded| SourceFile::new(&source.file, &expanded, source.file_id));
        let source = expanded_file.as_ref().unwrap_or(source);

        let item = AstNodeKind::TokenizedFile(source.file.clone(), self.parent.clone());
        let mut errors: NewErrorCollector<FrontEndError> =
            NewErrorCollector::new(self.opts.max_errors);

        if !errors.is_over_max_errors() {
            if let Some(tree) = super::batches::parse_streaming(self, source, &item) {
                return (tree, errors);
            }
        }
        #[cfg(feature = "frontend-profile")]
        let started = std::time::Instant::now();
        let (tokens, lex_errors) = lex_for_parser(source, !self.opts.no_async);
        #[cfg(feature = "frontend-profile")]
        super::profile::record(|p| {
            p.lex_ns = super::profile::elapsed(started);
            p.tokens = tokens.len();
        });

        for lex_error in lex_errors {
            let kind = match lex_error.kind {
                LexErrorKind::InvalidCharacter => FrontEndErrorKind::Unexpected,
                LexErrorKind::InvalidNumber => FrontEndErrorKind::InvalidNumber,
                LexErrorKind::InvalidString => FrontEndErrorKind::InvalidString,
                LexErrorKind::InvalidCharacterLiteral => FrontEndErrorKind::InvalidCharacterLiteral,
            };
            errors.add(FrontEndError::error_pos(
                source.get_position(lex_error.span),
                kind,
            ));
        }

        if tokens.is_empty() {
            let position = source.get_position(0..0);
            return (
                AstTree::new(ItemWithPos {
                    item,
                    pos: position,
                }),
                errors,
            );
        }

        if !errors.has_errors() && !errors.is_over_max_errors() {
            if let Some(tree) = super::batches::parse_batches(self, source, &tokens, &item) {
                return (tree, errors);
            }
        }

        #[cfg(feature = "frontend-profile")]
        let started = std::time::Instant::now();
        let arena = ParseArena::new(item, tokens.len());
        let inputs = super::ParseInputs {
            names: Some(&self.names),
            ..super::ParseInputs::new(source, &self.opts, &arena)
        };
        let mut span = inputs.span(&tokens);

        #[cfg(feature = "frontend-profile")]
        super::profile::record(|p| p.arena_setup_ns = super::profile::elapsed(started));
        #[cfg(feature = "frontend-profile")]
        let started = std::time::Instant::now();
        let result = GazmParser::parse_all_with_resume(span);

        #[cfg(feature = "frontend-profile")]
        super::profile::record(|p| p.parse_ns += super::profile::elapsed(started));
        match result {
            Err(e) => errors.add_errors(e),

            Ok(rest) => span = rest,
        }
        let pos = super::to_pos(span);
        #[cfg(feature = "frontend-profile")]
        let started = std::time::Instant::now();
        let mut tree = arena.finish();
        #[cfg(feature = "frontend-profile")]
        super::profile::record(|p| p.arena_finish_ns = super::profile::elapsed(started));
        let root = tree.root().id();
        tree.value_mut(root).pos = pos;
        (tree, errors)
    }
}

////////////////////////////////////////////////////////////////////////////////
#[derive(Clone, Default, Debug)]
#[allow(dead_code)]
pub struct IncludeStack {
    include_stack: Stack<PathBuf>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::FrontEndErrorKind;
    use grl_sources::{AsmSource, SourceFile};

    #[test]
    fn large_late_includes_keep_discovery_order() {
        let job = |bytes| FileJob {
            path: PathBuf::new(),
            parent: None,
            site: Position::default(),
            input: Input::Read { id: bytes, bytes },
        };
        let jobs = [1, 2, 30, 4].map(job);
        assert!(prioritize_large_files(&jobs, 2));
        assert!(!prioritize_large_files(&jobs, 4));
        assert!(!prioritize_large_files(&jobs, 1));
        assert!(!prioritize_large_files(&[1, 1, 10, 10].map(job), 2));
        assert!(!prioritize_large_files(&[30, 4, 2, 1].map(job), 2));
        assert!(!prioritize_large_files(&[5, 5, 5, 5].map(job), 2));

        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .build()
            .unwrap();
        let sizes = pool.install(|| run_parallel(jobs.into(), |job| job.size_hint()));
        assert_eq!(sizes, [1, 2, 30, 4]);
    }

    #[test]
    fn file_jobs_preserve_ids_editor_snapshots_and_read_errors() {
        use grl_utils::FileIo;
        let dir = std::env::temp_dir().join(format!("gazm-file-jobs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.join("root.gazm");
        let first = dir.join("first.gazm");
        let second = dir.join("second.gazm");
        let third = dir.join("third.gazm");
        std::fs::write(
            &root,
            " include \"first.gazm\"\n include \"second.gazm\"\n include \"third.gazm\"\n",
        )
        .unwrap();
        std::fs::write(&first, " fcb 1\n").unwrap();
        std::fs::write(&second, [0xff]).unwrap();
        std::fs::write(&third, " fcb 3\n").unwrap();

        for tokenize in [tokenize_serial, tokenize_parallel] {
            let mut asm = Assembler::new(Opts {
                project_file: root.clone(),
                assemble_dir: Some(dir.clone()),
                ..Default::default()
            })
            .unwrap();
            let errors = tokenize(&mut asm).unwrap_err().to_vec();
            assert_eq!(errors.len(), 1);
            assert_eq!(errors[0].position.line(), 1);
            assert!(errors[0].to_string().contains("not UTF-8"));
            assert_eq!(asm.sources().get_source(&root).unwrap().0, 0);
            assert_eq!(asm.sources().get_source(&first).unwrap().0, 1);
            assert!(asm.sources().get_source(&second).is_err());
            assert_eq!(asm.sources().get_source(&third).unwrap().0, 3);

            // Mix a cached tree, a changed snapshot and a new disk read.
            asm.sources_mut()
                .replace_source_file(&first, " fcb 7\n")
                .unwrap();
            std::fs::write(&second, " fcb 2\n").unwrap();
            tokenize(&mut asm).unwrap();
            let edited = &asm
                .token_store
                .get_tokens(&first)
                .unwrap()
                .request
                .source_file;
            assert_eq!(edited.file_id, AsmSource::FileId(1));
            assert_eq!(edited.get_entire_source(), " fcb 7\n");
            assert_eq!(asm.sources().get_source(&second).unwrap().0, 4);
            assert_eq!(
                asm.source_file_loader.read_binary(&first).unwrap().1,
                b" fcb 1\n"
            );
            std::fs::write(&second, [0xff]).unwrap();
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn parallel_files_and_cached_trees_share_label_spellings() {
        use crate::frontend::{LabelDefinition, TokenStore};
        use std::sync::Arc;

        let mut store = TokenStore::new();
        let parse = |file: &str| {
            let source = SourceFile::new(
                file,
                "    jmp player_x\n    jmp player_x\n",
                AsmSource::FromStr,
            );
            let mut request = TokenizeRequest::for_single_source_file(source, &Opts::default());
            request.names = store.names.clone();
            let result = request.to_result();
            assert!(!result.has_errors());
            result
        };
        let (a, b) = rayon::join(|| parse("a.asm"), || parse("b.asm"));
        let labels = |file: &TokenizeResult| {
            file.tree
                .nodes()
                .filter_map(|n| match &n.value().item {
                    AstNodeKind::Label(LabelDefinition::Text(name)) => Some(Arc::clone(name)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let first = labels(&a);
        assert_eq!(first.len(), 2);
        assert!(Arc::ptr_eq(&first[0], &first[1]));
        assert!(Arc::ptr_eq(&first[0], &labels(&b)[0]));
        assert_ne!(first[0], store.names.intern("PLAYER_X"));
        let weak = Arc::downgrade(&first[0]);
        drop(first);
        store.add_tokens(a);
        store.add_tokens(b);
        store.invalidate_tokens("a.asm");
        let remaining = store.get_tokens("b.asm").unwrap();
        assert!(Arc::ptr_eq(
            &labels(remaining)[0],
            &store.names.intern("player_x")
        ));
        store.invalidate_tokens("b.asm");
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn lexer_failures_are_reported_with_source_positions() {
        let source = SourceFile::new(
            "test.gazm",
            "  lda #999999999999999999999999\n",
            AsmSource::FromStr,
        );
        let result = TokenizeRequest::for_single_source_file(source, &Opts::default()).to_result();
        let errors = result.errors.to_vec();
        assert!(errors.iter().any(|error| {
            matches!(error.kind, FrontEndErrorKind::InvalidNumber)
                && error.position.line() == 0
                && error.position.col() == 7
        }));
    }

    #[test]
    fn lexer_failure_does_not_panic_when_no_tokens_remain() {
        let source = SourceFile::new("test.gazm", "~", AsmSource::FromStr);
        let result = TokenizeRequest::for_single_source_file(source, &Opts::default()).to_result();
        assert!(result
            .errors
            .to_vec()
            .iter()
            .any(|error| matches!(error.kind, FrontEndErrorKind::Unexpected)));
    }
}

#[derive(Error, Debug, Clone)]
#[allow(dead_code)]
pub enum IncludeErrorKind {
    #[error("Circular include")]
    CircularInclude,
    #[error("At the top of the stack!")]
    CantPop,
}

#[allow(dead_code)]
impl IncludeStack {
    pub fn new() -> Self {
        Default::default()
    }

    pub fn top(&self) -> Option<PathBuf> {
        self.include_stack.top().cloned()
    }

    pub fn push(&mut self, p: &PathBuf) -> Result<(), IncludeErrorKind> {
        if self.include_stack.get_deque().contains(p) {
            Err(IncludeErrorKind::CircularInclude)
        } else {
            self.include_stack.push(p);
            Ok(())
        }
    }

    pub fn pop(&mut self) -> Result<(), IncludeErrorKind> {
        if self.include_stack.is_empty() {
            Err(IncludeErrorKind::CantPop)
        } else {
            self.include_stack.pop();
            Ok(())
        }
    }

    fn is_circular(&self, full_path: &PathBuf) -> bool {
        self.include_stack.get_deque().contains(full_path)
    }
}
////////////////////////////////////////////////////////////////////////////////
impl Assembler {
    fn cached_tokens(&self, path: &Path) -> Option<&TokenizeResult> {
        self.get_tokens_from_full_path(path).filter(|cached| {
            let previous = &cached.request.opts;
            let snapshot = &cached.request.source_file;
            let grl_sources::AsmSource::FileId(id) = snapshot.file_id else {
                return false;
            };
            self.sources()
                .get_source_file_from_id(id)
                .is_ok_and(|current| {
                    current.file == snapshot.file
                        && (std::ptr::eq(current.get_text(), snapshot.get_text())
                            || current.get_entire_source() == snapshot.get_entire_source())
                })
                && !cached.has_errors()
                && previous.cpu == self.opts.cpu
                && previous.vars == self.opts.vars
                && previous.madmac_compat == self.opts.madmac_compat
        })
    }
}

enum Input {
    Snapshot(SourceFile),
    Read { id: u64, bytes: u64 },
}

struct FileJob {
    path: PathBuf,
    parent: Option<PathBuf>,
    site: Position,
    input: Input,
}

impl FileJob {
    fn size_hint(&self) -> u64 {
        match &self.input {
            Input::Snapshot(source) => source.get_entire_source().len() as u64,
            Input::Read { bytes, .. } => *bytes,
        }
    }

    fn run(
        self,
        loader: &SourceFileLoader,
        opts: &Opts,
        parallel: bool,
        names: &super::LabelNames,
        cache: Option<&super::disk_cache::Cache>,
    ) -> Result<(Option<PreparedSource>, TokenizeResult, bool), FrontEndError> {
        let (source_file, pending) = match self.input {
            Input::Snapshot(source) => (source, None),
            Input::Read { id, .. } => {
                #[cfg(not(feature = "frontend-profile"))]
                let prepared = loader.prepare_source(&self.path, id);
                #[cfg(feature = "frontend-profile")]
                let prepared = {
                    use grl_sources::fileloader::SourceStep;
                    let mut start = std::time::Instant::now();
                    loader.prepare_source_observed(&self.path, id, |step| {
                        let ns = super::profile::elapsed(start);
                        super::profile::record(|p| match step {
                            SourceStep::BytesReady => p.read_ns = ns,
                            SourceStep::Utf8Validated => p.utf8_ns = ns,
                            SourceStep::SourceReady => p.source_ns = ns,
                        });
                        start = std::time::Instant::now();
                    })
                };
                let prepared =
                    prepared.map_err(|error| FrontEndError::error_pos(self.site, error))?;
                (prepared.source().clone(), Some(prepared))
            }
        };
        let mut request = TokenizeRequest {
            source_file,
            names: names.clone(),
            requested_file: self.path,
            parent: self.parent,
            opts: opts.clone(),
            include_stack: Default::default(),
            opt_pos: Some(self.site),
        };
        request.opts.no_async |= !parallel;
        let (tokens, hit) = match cache {
            Some(cache) => cache.parse(request),
            None => (request.to_result(), false),
        };
        Ok((pending, tokens, hit))
    }
}

/// Sorting small or balanced batches costs more than it saves. Use the
/// first worker-sized group as a baseline for the remaining ready files.
fn prioritize_large_files(jobs: &[FileJob], workers: usize) -> bool {
    if workers < 2 || jobs.len() <= workers {
        return false;
    }
    // Prioritise a late file only when it is both unusually large relative
    // to the initial jobs and big enough to dominate one worker's share.
    let (first, pending) = jobs.split_at(workers);
    let largest = pending.iter().map(FileJob::size_hint).max().unwrap_or(0);
    let bytes = |group: &[FileJob]| {
        group
            .iter()
            .map(|job| u128::from(job.size_hint()))
            .sum::<u128>()
    };
    let first_bytes = bytes(first);
    let scaled = u128::from(largest) * workers as u128;
    scaled > 2 * first_bytes && scaled > first_bytes + bytes(pending)
}

fn run_parallel<T: Send>(jobs: Vec<FileJob>, run: impl Fn(FileJob) -> T + Sync + Send) -> Vec<T> {
    use rayon::prelude::*;
    if !prioritize_large_files(&jobs, rayon::current_num_threads()) {
        return jobs.into_par_iter().map(run).collect();
    }

    // A file's ID was assigned before scheduling. Keep its result in the
    // original slot so errors and the next level of includes stay ordered.
    let mut slots = Vec::with_capacity(jobs.len());
    slots.resize_with(jobs.len(), || None);
    let mut queue: Vec<_> = jobs.into_iter().zip(&mut slots).collect();
    queue.sort_by_key(|(job, _)| std::cmp::Reverse(job.size_hint()));
    rayon::scope_fifo(|scope| {
        for (job, slot) in queue {
            let run = &run;
            scope.spawn_fifo(move |_| *slot = Some(run(job)));
        }
    });
    slots.into_iter().flatten().collect()
}

pub fn tokenize_serial(ctx: &mut Assembler) -> Result<(), NewErrorCollector<FrontEndError>> {
    tokenize_project(ctx, false)
}

pub fn tokenize_parallel(ctx: &mut Assembler) -> Result<(), NewErrorCollector<FrontEndError>> {
    tokenize_project(ctx, true)
}

fn tokenize_project(
    ctx: &mut Assembler,
    parallel: bool,
) -> Result<(), NewErrorCollector<FrontEndError>> {
    let mut errors: NewErrorCollector<FrontEndError> = NewErrorCollector::new(ctx.opts.max_errors);

    let cache = super::disk_cache::Cache::new(&ctx.opts);
    // seed the files to process vec with the project file
    let project_file = match ctx.get_project_file() {
        Ok(file) => file,
        Err(e) => {
            errors.add(FrontEndError::error_pos(
                Position::default(),
                FrontEndErrorKind::from(e),
            ));
            return errors.to_result();
        }
    };

    // Discover dependencies once per file. The AST builder handles individual
    // include sites and reports cycles with their source locations.
    let mut project_nodes = 0;
    let mut discovered = HashSet::from([project_file.clone()]);
    let mut paths = std::collections::HashMap::new();

    // Only newly discovered includes need a size hint. The root runs alone
    // and revisits of parsed files only discover more dependencies.
    let mut files_to_tokenize = vec![(Position::default(), project_file, None, 0)];
    // Only the coordinator assigns IDs. A failed read may leave a gap,
    // but worker completion order never changes another file's ID.
    let mut next_id = ctx.sources().get_next_id();
    while !files_to_tokenize.is_empty() {
        let mut jobs = Vec::new();
        let mut next = Vec::new();
        for (site, path, parent, bytes) in files_to_tokenize {
            if let Some(cached) = ctx.cached_tokens(&path) {
                project_nodes += cached.tree.ids().len();
                crate::messages::record_token_cache_hit();
                debug_mess!("TOKES: Got {:?}", path);
                for (site, name) in cached.get_includes() {
                    if paths.contains_key(&name) {
                        continue;
                    }
                    match ctx
                        .source_file_loader
                        .source_search_paths
                        .resolve_with_size(&name)
                    {
                        Ok((path, size)) => {
                            if discovered.insert(path.clone()) {
                                next.push((site, path.clone(), parent.clone(), size));
                            }
                            paths.insert(name, path);
                        }
                        Err(error) => errors.add(FrontEndError::error_pos(site, error)),
                    }
                }
                continue;
            }

            crate::messages::record_token_cache_miss();
            // A token miss may be an editor update. Always prefer its snapshot.
            let input = match ctx.sources().get_source(&path) {
                Ok((_, source)) => Input::Snapshot(source.clone()),
                Err(_) => {
                    let id = next_id;
                    next_id += 1;
                    Input::Read { id, bytes }
                }
            };
            jobs.push(FileJob {
                path,
                parent,
                site,
                input,
            });
        }

        if errors.is_over_max_errors() {
            return errors.to_result();
        }

        #[cfg(feature = "frontend-profile")]
        let start = std::time::Instant::now();
        let run = |job: FileJob| {
            job.run(
                &ctx.source_file_loader,
                &ctx.opts,
                parallel,
                &ctx.token_store.names,
                cache.as_ref(),
            )
        };
        #[cfg(feature = "frontend-profile")]
        let run = |job: FileJob| super::profile::track(start, &job.path.clone(), || run(job));
        let results: Vec<_> = crate::messages::phase("load_lex_parse", || {
            if parallel && jobs.len() > 1 {
                run_parallel(jobs, run)
            } else {
                jobs.into_iter().map(run).collect()
            }
        });
        #[cfg(feature = "frontend-profile")]
        let results = {
            let wall_ns = super::profile::elapsed(start);
            let (results, files): (Vec<_>, Vec<_>) = results.into_iter().unzip();
            if !files.is_empty() {
                crate::messages::record_batch(super::profile::Batch { wall_ns, files });
            }
            results
        };
        for result in results {
            let (pending, tokens, hit) = match result {
                Ok(value) => value,
                Err(error) => {
                    errors.add(error);
                    continue;
                }
            };
            if hit {
                crate::messages::record_disk_cache_hit(ctx.opts.ir_cache);
            }
            let request = &tokens.request;
            let site = request.opt_pos.unwrap_or_default();
            // Even a failed parse needs its source available for diagnostics.
            if let Some(prepared) = pending {
                if let Err(error) = ctx.source_file_loader.register_source(prepared) {
                    errors.add(FrontEndError::error_pos(site, error));
                    continue;
                }
            }
            if tokens.has_errors() {
                errors.add_errors(tokens.errors.clone());
            } else {
                next.push((
                    site,
                    request.requested_file.clone(),
                    request.parent.clone(),
                    0,
                ));
            }
            ctx.get_token_store_mut().add_tokens(tokens);
        }
        files_to_tokenize = next;
    }
    ctx.token_store.project_nodes = project_nodes;
    ctx.token_store.include_paths = paths;
    errors.to_result()
}

#[allow(unused_imports)]
#[allow(dead_code)]
#[cfg(test)]
mod test {
    use grl_utils::PathSearcher;
    use std::path;
    use std::{thread::current, time::Instant};

    use crate::{assembler::Assembler, cli::TomlConfig, messages::Verbosity};

    use super::*;
    #[allow(unused_imports)]
    use pretty_assertions::{assert_eq, assert_ne};

    fn mk_ctx(config: &TomlConfig) -> Assembler {
        let mut dir = config.file.clone();
        dir.pop();
        let mut ctx = Assembler::try_from(config.opts.clone()).expect("Can't make context");
        ctx.get_source_file_loader_mut().add_search_path(&dir);
        ctx.get_source_file_loader_mut()
            .add_search_path(format!("{}/src", dir.to_string_lossy()));
        ctx
    }
}
