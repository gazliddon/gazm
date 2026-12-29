//! Parse large token streams in independent arenas, then publish one file tree.
//! The serial parser remains authoritative for recovery and ambiguous boundaries.
use super::lexer::{LexWindow, MIN_PARALLEL_BYTES};
use super::{AstNodeKind, GazmParser, ParseArena, ParseInputs, Token, TokenKind, TokenizeRequest};
use crate::semantic::{AstTree, ItemWithPos};
use grl_sources::{Position, SourceFile};
use rayon::prelude::*;
use std::ops::Range;

// Smaller jobs saved little on T2K and compete with parallel includes.
const MIN_BATCH_TOKENS: usize = 8192;

fn boundaries(tokens: &[Token], count: usize) -> Vec<usize> {
    let mut cuts = Vec::with_capacity(count + 1);
    cuts.push(0);
    // Only cut between whole lines outside braces. The parser checks the
    // remaining cases (including a block whose opening brace is on a new line).
    let mut depth = 0usize;
    let step = tokens.len().div_ceil(count);
    let mut next = step;
    for (i, token) in tokens.iter().enumerate() {
        if i >= next && depth == 0 && token.extra.pos.line() != tokens[i - 1].extra.pos.line() {
            cuts.push(i);
            next = i + step;
        }
        match token.kind {
            TokenKind::OpenBrace => depth += 1,
            TokenKind::CloseBrace => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    cuts.push(tokens.len());
    cuts
}

fn finish_chunk(request: &TokenizeRequest, arena: ParseArena) -> AstTree {
    let mut tree = arena.finish();
    if request.opts.uses_file_ir() {
        super::file_ir::lower(&mut tree, request.opts.cpu);
    }
    tree
}

fn parse_batch(
    request: &TokenizeRequest,
    source: &SourceFile,
    tokens: &[Token],
    range: Range<usize>,
) -> Option<AstTree> {
    let arena = ParseArena::new(AstNodeKind::Block, range.len());
    let inputs = ParseInputs {
        names: Some(&request.names),
        ..ParseInputs::new(source, &request.opts, &arena)
    };
    // Keep the full document for lookahead and empty-span positions. A line
    // break can still be inside a statement, e.g. a continued import list.
    let mut span = inputs.span(tokens).drop(range.start).ok()?;
    while span.offset() < range.end {
        let (rest, node) = GazmParser::parse_next_source_chunk(span).ok()?;
        if rest.offset() <= span.offset() || rest.offset() > range.end {
            return None;
        }
        arena.commit(node);
        span = rest;
    }
    Some(finish_chunk(request, arena))
}

fn run_jobs<T: Send>(
    count: usize,
    run: impl Fn(usize) -> Option<T> + Send + Sync,
) -> Option<Vec<T>> {
    #[cfg(not(feature = "frontend-profile"))]
    {
        (0..count).into_par_iter().map(run).collect()
    }

    #[cfg(feature = "frontend-profile")]
    {
        let results: Option<Vec<_>> = (0..count)
            .into_par_iter()
            .map(|i| {
                let (part, stats) = super::profile::isolated(|| run(i));
                Some((part?, stats))
            })
            .collect();
        Some(
            results?
                .into_iter()
                .map(|(part, stats)| {
                    super::profile::record(|p| {
                        p.tokens += stats.tokens;
                        p.node_adds += stats.node_adds;
                        p.intern_calls += stats.intern_calls;
                    });
                    part
                })
                .collect(),
        )
    }
}

// The extra token anchors empty spans at the end of the chunk, just as in
// the full document. Only the chunk itself is visible to statement parsers.
fn commit_chunk(inputs: &ParseInputs, tokens: &[Token], len: usize) -> Option<()> {
    let mut span = inputs.span(tokens).take(len).ok()?;
    // A complete repeat ends at its closing brace. Other multiline
    // statements may need further lookahead (e.g. an else clause).
    if tokens[len - 1].kind == TokenKind::CloseBrace {
        let (rest, node) = GazmParser::parse_repeat(span).ok()?;
        if rest.offset() != len {
            return None;
        }
        inputs.arena.commit(node);
        return Some(());
    }
    while span.offset() < len {
        if GazmParser::multiline_parser(span).is_some() {
            return None;
        }
        let (rest, node) = GazmParser::parse_statement(span).ok()?;
        if rest.offset() <= span.offset() {
            return None;
        }
        inputs.arena.commit(node);
        span = rest;
    }
    Some(())
}

fn stream_window(
    request: &TokenizeRequest,
    source: &SourceFile,
    range: Range<usize>,
) -> Option<(AstTree, Option<Position>)> {
    let end = range.end;
    let window = LexWindow::new(source, range);
    let arena = ParseArena::new(AstNodeKind::Block, window.token_hint());
    let inputs = ParseInputs {
        names: Some(&request.names),
        ..ParseInputs::new(source, &request.opts, &arena)
    };
    let mut errors = Vec::new();
    let mut chunk: Vec<Token> = Vec::with_capacity(32);
    #[cfg(feature = "frontend-profile")]
    let mut count = 0;
    // Buffer braced statements across lines. A brace crossing a window
    // boundary discards the speculative parse and retries with full tokens.
    let mut depth = 0usize;
    for token in window.parser_tokens(&mut errors) {
        // An unmatched quote at the end of a window can be part of a
        // multiline string. Other split tokens produce lexer errors.
        if token.kind == TokenKind::Apostrophe {
            return None;
        }
        #[cfg(feature = "frontend-profile")]
        {
            count += 1;
        }
        if depth == 0
            && chunk
                .last()
                .is_some_and(|t| t.extra.pos.line() != token.extra.pos.line())
        {
            chunk.push(token);
            commit_chunk(&inputs, &chunk, chunk.len() - 1)?;
            chunk.clear();
        }
        match token.kind {
            TokenKind::OpenBrace => {
                if depth == 0
                    && !chunk
                        .first()
                        .is_some_and(|t| t.extra.get_text().eq_ignore_ascii_case("repeat"))
                {
                    return None;
                }
                depth += 1;
            }
            TokenKind::CloseBrace => depth = depth.checked_sub(1)?,
            _ => {}
        }
        chunk.push(token);
    }
    if depth != 0 || !errors.is_empty() {
        return None;
    }
    #[cfg(feature = "frontend-profile")]
    super::profile::record(|p| p.tokens = count);
    let pos = chunk.last().map(|t| t.extra.pos);
    if pos.is_some() {
        let len = chunk.len();
        // The next window may start with blank lines or comments.
        for i in end..source.get_text().line_offsets.len() {
            let next = LexWindow::new(source, i..i + 1)
                .parser_tokens(&mut errors)
                .next();
            if !errors.is_empty() {
                return None;
            }
            if let Some(token) = next {
                chunk.push(token);
                break;
            }
        }
        commit_chunk(&inputs, &chunk, len)?;
    }
    Some((finish_chunk(request, arena), pos))
}

pub(super) fn parse_streaming(
    request: &TokenizeRequest,
    source: &SourceFile,
    item: &AstNodeKind,
) -> Option<AstTree> {
    let text = source.get_text();
    if request.opts.no_async || text.source.len() < MIN_PARALLEL_BYTES {
        return None;
    }
    let workers = rayon::current_num_threads();
    if workers < 2 {
        return None;
    }
    // Round byte budgets up to whole lines. A second job per worker lets
    // idle workers take the remaining work on files with uneven line costs.
    const BYTES_PER_JOB: usize = 12 * 1024;
    let count = (text.source.len() / BYTES_PER_JOB)
        .min(workers * 2)
        .min(text.line_offsets.len());
    if count < 2 {
        return None;
    }
    #[cfg(feature = "frontend-profile")]
    let started = std::time::Instant::now();
    let step = text.source.len().div_ceil(count);
    let cut = |i: usize| text.line_offsets.partition_point(|r| r.start < i * step);
    let parts = run_jobs(count, |i| {
        stream_window(request, source, cut(i)..cut(i + 1))
    });
    #[cfg(feature = "frontend-profile")]
    super::profile::record(|p| p.streaming_ns = super::profile::elapsed(started));
    let parts = parts?;
    let pos = parts.iter().rev().find_map(|(_, pos)| *pos)?;
    Some(finish(
        parts.into_iter().map(|(tree, _)| tree).collect(),
        item,
        pos,
    ))
}

pub(super) fn parse_batches(
    request: &TokenizeRequest,
    source: &SourceFile,
    tokens: &[Token],
    item: &AstNodeKind,
) -> Option<AstTree> {
    if request.opts.no_async || tokens.len() < 2 * MIN_BATCH_TOKENS {
        return None;
    }
    let count = (tokens.len() / MIN_BATCH_TOKENS).min(rayon::current_num_threads());
    if count < 2 {
        return None;
    }
    #[cfg(feature = "frontend-profile")]
    let started = std::time::Instant::now();
    let cuts = boundaries(tokens, count);
    if cuts.len() <= 2 {
        return None;
    }
    let parts = run_jobs(cuts.len() - 1, |i| {
        parse_batch(request, source, tokens, cuts[i]..cuts[i + 1])
    });
    // Discard speculative output on any failure. The caller retries serially
    // to get the original error ordering, error limit and partial tree.
    #[cfg(feature = "frontend-profile")]
    super::profile::record(|p| p.parse_ns = super::profile::elapsed(started));
    Some(finish(parts?, item, tokens.last()?.extra.pos))
}

fn finish(mut parts: Vec<AstTree>, item: &AstNodeKind, pos: Position) -> AstTree {
    #[cfg(feature = "frontend-profile")]
    let started = std::time::Instant::now();

    let size = 1 + parts.iter().map(|b| b.nodes().len() - 1).sum::<usize>();
    // As with an empty span at EOF, the last token anchors the file root.
    let mut tree = AstTree::with_capacity(
        ItemWithPos {
            item: item.clone(),
            pos,
        },
        size,
    );
    if parts.first().is_some_and(|part| part.program.is_some()) {
        tree.program = Some(Box::new(super::file_ir::merge(&mut parts)));
    }
    for part in parts {
        tree.append_batch(part);
    }
    #[cfg(feature = "frontend-profile")]
    super::profile::record(|p| p.arena_finish_ns = super::profile::elapsed(started));
    tree
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCollectorTrait;
    use crate::frontend::{create_source_file, to_tokens_no_comment};
    use crate::opts::Opts;

    #[test]
    fn streaming_matches_serial_nodes_and_positions() {
        let text = concat!(
            "  lda #1\r\n!here: ldb #2\n",
            "  fcb $01,$02,$03 ; é\n\n* ignored\n",
            "  include \"other.asm\"\n",
        )
        .repeat(2200)
            + "  nop\n; trailing comment";
        let source = create_source_file(&text);
        let mut req = TokenizeRequest::for_single_source_file(source.clone(), &Opts::default());
        let item = AstNodeKind::TokenizedFile(source.file.clone(), None);
        let tree = rayon::ThreadPoolBuilder::new()
            .num_threads(3)
            .build()
            .unwrap()
            .install(|| parse_streaming(&req, &source, &item))
            .unwrap();
        req.opts.no_async = true;
        let (expected, errors) = req.tokenize();
        assert!(!errors.has_errors());
        assert!(tree == expected);
    }

    #[test]
    fn streaming_nested_repeats_match_serial_nodes_and_positions() {
        let source = create_source_file(
            "  nop\n RePeAt 3, i {\n ; } ignored\n repeat 2, j {\n fcb i+j\n }\n }\n nop",
        );
        let mut req = TokenizeRequest::for_single_source_file(source.clone(), &Opts::default());
        let item = AstNodeKind::TokenizedFile(source.file.clone(), None);
        let lines = source.get_text().line_offsets.len();
        let (part, pos) = stream_window(&req, &source, 0..lines).unwrap();
        let streamed = finish(vec![part], &item, pos.unwrap());
        req.opts.no_async = true;
        let (serial, errors) = req.tokenize();
        assert!(!errors.has_errors());
        assert!(streamed == serial);
        assert!(stream_window(&req, &source, 0..4).is_none());
        assert!(stream_window(&req, &source, 4..lines).is_none());
    }

    #[test]
    fn streaming_retries_when_a_statement_needs_more_input() {
        for text in [
            " import alpha,\n beta\n nop",
            " if 1\n { nop }",
            " repeat 2\n { nop }",
            " if 1 { nop }\n else { nop }",
            " fcb \"one\ntwo\"",
        ] {
            let source = create_source_file(text);
            let req = TokenizeRequest::for_single_source_file(source.clone(), &Opts::default());
            assert!(stream_window(&req, &source, 0..1).is_none(), "{text:?}");
        }
    }

    #[test]
    fn batches_preserve_tree_and_positions() {
        let text = r#"
            macro emit_value(arg) {
                fcb arg
            }
            repeat 3, i {
                fcb i
            }
            lda #1
            !here: ldb #2
            include "other.asm"
        "#
        .repeat(900);
        let source = create_source_file(&text);
        let tokens = to_tokens_no_comment(&source);
        let request = TokenizeRequest::for_single_source_file(source.clone(), &Opts::default());
        let item = AstNodeKind::TokenizedFile(source.file.clone(), None);
        let parallel = rayon::ThreadPoolBuilder::new()
            .num_threads(3)
            .build()
            .unwrap()
            .install(|| parse_batches(&request, &source, &tokens, &item))
            .unwrap();
        let mut serial = request;
        serial.opts.no_async = true;
        let (tree, errors) = serial.tokenize();
        assert!(!errors.has_errors());
        assert!(parallel == tree, "file payloads or links differ");
    }

    #[test]
    fn continued_import_must_not_be_cut_at_a_line_break() {
        let source = create_source_file(" import alpha,\n beta\n nop");
        let tokens = to_tokens_no_comment(&source);
        let req = TokenizeRequest::for_single_source_file(source.clone(), &Opts::default());
        assert!(parse_batch(&req, &source, &tokens, 0..tokens.len()).is_some());
        assert!(parse_batch(&req, &source, &tokens, 0..3).is_none());
    }

    #[test]
    fn serial_retry_preserves_error_limit_and_last_line() {
        let mut text = " lda #1\n".repeat(17000);
        text.push_str("broken: equ (2\n nop\nlast: equ (3");
        let source = create_source_file(&text);
        let mut req = TokenizeRequest::for_single_source_file(source, &Opts::default());
        req.opts.max_errors = 2;
        let mut serial = req.clone();
        serial.opts.no_async = true;
        let (tree, errors) = rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .build()
            .unwrap()
            .install(|| req.tokenize());
        let (expected, reference) = serial.tokenize();
        assert!(tree == expected);
        assert_eq!(reference.num_of_errors(), errors.num_of_errors());
        assert_eq!(errors.num_of_errors(), 2);
        for (actual, wanted) in errors.to_vec().iter().zip(reference.to_vec()) {
            assert_eq!(actual.position, wanted.position);
            assert_eq!(actual.to_string(), wanted.to_string());
        }
    }
}
