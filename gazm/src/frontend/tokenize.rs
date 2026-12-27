#![deny(unused_imports)]

use super::{from_item_tspan, AstNodeKind, FrontEndError, FrontEndErrorKind, GazmParser, Node};

use crate::{
    assembler::Assembler,
    debug_mess,
    error::{ErrorCollectorTrait, NewErrorCollector},
    opts::Opts,
};

use grl_sources::{Position, SourceFile};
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
        let (node, errors) = self.tokenize();
        // Consume parser output on this worker. Only the indexed form survives.
        fn children(
            tree: &mut AstTree,
            parent: AstNodeId,
            nodes: impl IntoIterator<Item = Node>,
            includes: &mut Vec<AstNodeId>,
        ) {
            for child in nodes {
                let is_include = matches!(child.item, AstNodeKind::Include(_));
                let id = tree.append(
                    parent,
                    ItemWithPos {
                        item: child.item,
                        pos: child.ctx,
                    },
                );
                if is_include {
                    includes.push(id);
                }
                children(tree, id, child.children, includes);
            }
        }
        // Count before moving the parser nodes so both long-lived arenas
        // can be allocated once without retaining geometric spare capacity.
        fn count(node: &Node) -> usize {
            1 + node.children.iter().map(count).sum::<usize>()
        }
        let capacity = count(&node);
        let mut tree = AstTree::with_capacity(
            ItemWithPos {
                item: node.item,
                pos: node.ctx,
            },
            capacity,
        );
        let root = tree.root().id();
        let mut includes = Vec::new();
        children(&mut tree, root, node.children, &mut includes);
        TokenizeResult {
            tree: Arc::new(tree),
            includes,
            errors,
            request: self,
        }
    }

    pub fn tokenize(&mut self) -> (Node, NewErrorCollector<FrontEndError>) {
        use crate::frontend::{make_tspan, to_tokens_no_comment_with_errors, LexErrorKind};

        // The JRISC backend uses rmac-style text macros (`MACRO name` /
        // `ENDM` with `\1`..`\N` parameters and `\~label` local labels),
        // which no token-level grammar can express. Expand them on the
        // source text first; the lexer never sees a backslash.
        // Retain the original snapshot on the request for cache validation.
        let mut source = &self.source_file;
        let expanded_file;
        if self.opts.cpu == crate::cpukind::CpuKind::CpuJagrisc {
            let expanded =
                crate::cpujrisc::preprocess::expand_jrisc_macros(source.get_entire_source());
            if expanded != source.get_entire_source() {
                expanded_file = SourceFile::new(&source.file, &expanded, source.file_id);
                source = &expanded_file;
            }
        }

        let (tokens, lex_errors) = to_tokens_no_comment_with_errors(source);
        let mut final_nodes = vec![];
        let mut errors: NewErrorCollector<FrontEndError> =
            NewErrorCollector::new(self.opts.max_errors);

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

        let item = AstNodeKind::TokenizedFile(source.file.clone(), self.parent.clone());
        if tokens.is_empty() {
            let position = source.get_position(0..0);
            return (Node::new(item, position), errors);
        }

        let mut span =
            make_tspan(&tokens, source, &self.opts).lift_extra(|extra| super::ParseContext {
                names: Some(&self.names),
                ..extra
            });

        let result = GazmParser::parse_all_with_resume(span);

        match result {
            Err(e) => errors.add_errors(e),

            Ok((rest, nodes)) => {
                final_nodes = nodes;
                span = rest;
            }
        }

        let node = from_item_tspan(item, span).with_children_vec(final_nodes);
        (node, errors)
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
pub enum GetTokensResult<'a> {
    Tokens(&'a TokenizeResult),
    Request(Box<TokenizeRequest>),
}

impl Assembler {
    fn get_tokens<P: AsRef<Path>>(
        &mut self,
        requested_file: P,
        parent: Option<PathBuf>,
        opt_pos: Option<Position>,
    ) -> Result<GetTokensResult<'_>, FrontEndErrorKind> {
        // The queue contains paths resolved by get_project_file or get_full_path.
        let expanded_file = requested_file.as_ref();

        if self
            .get_tokens_from_full_path(expanded_file)
            .is_some_and(|cached| {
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
        {
            // Keep the cached result borrowed.  Cloning it here duplicates the
            // complete token and parser tree on every cache hit.
            let tokes = self.get_tokens_from_full_path(expanded_file).unwrap();
            return Ok(GetTokensResult::Tokens(tokes));
        }

        let sf = crate::messages::phase("read_source", || self.read_source(&requested_file))?;

        let toke_req = TokenizeRequest {
            source_file: sf.clone(),
            names: self.token_store.names.clone(),
            requested_file: requested_file.as_ref().to_path_buf(),
            parent,
            opts: self.opts.clone(),
            include_stack: Default::default(),
            opt_pos,
        };

        Ok(GetTokensResult::Request(toke_req.into()))
    }
}

pub fn tokenize_no_async(ctx: &mut Assembler) -> Result<(), NewErrorCollector<FrontEndError>> {
    tokenize_project(ctx, |to_tokenize| {
        to_tokenize.into_iter().map(|req| req.try_into()).collect()
    })
}

pub fn tokenize_async(ctx: &mut Assembler) -> Result<(), NewErrorCollector<FrontEndError>> {
    tokenize_project(ctx, |to_tokenize| {
        use rayon::prelude::*;
        to_tokenize
            .into_par_iter()
            .map(|req| req.try_into())
            .collect()
    })
}

/// Tokenize the entire project
/// f = handler for tokenize request
///     allows me to pass async or synchronous versions of this routine
fn tokenize_project<F>(
    ctx: &mut Assembler,
    tokenize_fn: F,
) -> Result<(), NewErrorCollector<FrontEndError>>
where
    F: Fn(Vec<TokenizeRequest>) -> Vec<Result<TokenizeResult, FrontEndError>>,
{
    let mut errors: NewErrorCollector<FrontEndError> = NewErrorCollector::new(ctx.opts.max_errors);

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
    let mut discovered = HashSet::from([project_file.clone()]);
    let mut paths = std::collections::HashMap::new();

    let mut files_to_tokenize = vec![(Position::default(), project_file, None)];
    // while we have files to tokenize, tokenize those files
    // and add any includes found in a source file to the list of
    // files to tokenize (if we haven't tokenized them before)
    while !files_to_tokenize.is_empty() {
        let (to_tokenize, mut incs_to_process) = files_to_tokenize.into_iter().fold(
            (vec![], vec![]),
            |(mut to_tok, mut incs), (pos, req_file, parent)| {
                use GetTokensResult::*;

                let tokes_res = ctx.get_tokens(req_file, parent.clone(), Some(pos));

                match tokes_res {
                    Err(e) => {
                        errors.add(FrontEndError::error_pos(pos, e));
                    }

                    Ok(tokes) => {
                        match tokes {
                            Tokens(tokes) => {
                                crate::messages::record_token_cache_hit();
                                debug_mess!("TOKES: Got {:?}", tokes.request.get_file_name());

                                for (site, name) in tokes.get_includes() {
                                    if paths.contains_key(&name) {
                                        continue;
                                    }
                                    match ctx.get_full_path(&name) {
                                        Ok(path) => {
                                            if discovered.insert(path.clone()) {
                                                incs.push((site, path.clone(), parent.clone()));
                                            }
                                            paths.insert(name, path);
                                        }
                                        Err(error) => {
                                            errors.add(FrontEndError::error_pos(site, error))
                                        }
                                    }
                                }
                            }

                            // If I don't have tokens then add it to a q of requestes
                            Request(req) => {
                                crate::messages::record_token_cache_miss();
                                debug_mess!("TOKES:Requesting {:?}", req.get_file_name());
                                to_tok.push(*req)
                            }
                        };
                    }
                }

                (to_tok, incs)
            },
        );

        if errors.is_over_max_errors() {
            return errors.to_result();
        }

        // Let's tokenize!
        let tokenized = crate::messages::phase("lex_parse", || tokenize_fn(to_tokenize));

        // And lets check the results
        for tokes in tokenized.into_iter() {
            match tokes {
                Ok(tokenize_result) => {
                    let file = tokenize_result.request.get_file_name_string();

                    if tokenize_result.has_errors() {
                        // if we have errors copy them
                        errors.add_errors(tokenize_result.errors.clone());
                    } else {
                        // Otherwise scan for includes to process and add them to the q
                        debug_mess!("Tokenized! {}", file);
                        let request = &tokenize_result.request;

                        incs_to_process.push((
                            request.opt_pos.unwrap_or(Position::default()),
                            request.requested_file.clone(),
                            request.parent.clone(),
                        ));
                    }

                    ctx.get_token_store_mut().add_tokens(tokenize_result);
                }

                Err(_e) => {
                    errors.add(_e);
                }
            }
        }

        files_to_tokenize = incs_to_process;
    }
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
