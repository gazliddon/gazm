#![deny(unused_imports)]

use super::{basetoken::Token as BaseToken, ParseText};
use logos::{Lexer, Logos};
use std::ops::Range;

use crate::cpukind::CpuKind;

pub type Token<'a> = BaseToken<ParseText<'a>>;

#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum NumberKind {
    Hex,
    Dec,
    Bin,
    Char,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LexErrorKind {
    InvalidCharacter,
    InvalidNumber,
    InvalidString,
    InvalidCharacterLiteral,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LexError {
    pub span: Range<usize>,
    pub kind: LexErrorKind,
}

impl Default for LexError {
    fn default() -> Self {
        Self {
            span: 0..0,
            kind: LexErrorKind::InvalidCharacter,
        }
    }
}

impl LexError {
    fn at(span: Range<usize>, kind: LexErrorKind) -> Self {
        Self { span, kind }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum CommandKind {
    Scope,
    GrabMem,
    Put,
    IncBin,
    IncBinRef,
    WriteBin,
    SetDp,
    ZeroFill,
    Fill,
    EmitWords,
    EmitString,
    EmitMessage,
    EmitBytes,
    EmitLongs,
    EmitQuads,
    ZeroWords,
    ReserveBytes,
    ReserveWords,
    ReserveLongs,
    Org,
    Include,
    Exec,
    Require,
    Import,
    Struct,
    Macro,
    Equ,
    Target,
    Section,
    /// `.extern name` — declare a symbol defined elsewhere (MadMac).
    Extern,
    /// `.phrase` / `.dphrase` / `.qphrase` / `.even` — align the
    /// location counter (8/16/32/2 bytes; MadMac).
    Phrase,
    DPhrase,
    QPhrase,
    Even,
    /// `.text` / `.data` / `.bss` — section switches (MadMac).
    Text,
    Data,
    Bss,
    /// `dcb.b` / `dcb.w` / `dcb.l` — fill count copies of a value
    /// (MadMac; count comes first).
    DcbB,
    DcbW,
    DcbL,
    /// `name REGEQU rN` — equate a name to a JRISC register (rmac).
    RegEqu,
}

////////////////////////////////////////////////////////////////////////////////
fn parse_integer(txt: &str, radix: u8) -> Option<i64> {
    let mut value = 0i64;
    let mut found_digit = false;
    let mut previous_was_separator = false;
    for byte in txt.bytes() {
        if byte == b'_' {
            if !found_digit || previous_was_separator {
                return None;
            }
            previous_was_separator = true;
            continue;
        }
        let digit = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            b'A'..=b'F' => byte - b'A' + 10,
            _ => return None,
        };
        if digit >= radix {
            return None;
        }
        value = value.checked_mul(i64::from(radix))?;
        value = value.checked_add(i64::from(digit))?;
        found_digit = true;
        previous_was_separator = false;
    }
    (found_digit && !previous_was_separator).then_some(value)
}

fn from_bin(lex: &mut Lexer<TokenKind>) -> Result<(i64, NumberKind), LexError> {
    let text = lex.slice();
    let digits = text
        .strip_prefix('%')
        .or_else(|| text.get(2..))
        .ok_or_else(|| LexError::at(lex.span(), LexErrorKind::InvalidNumber))?;
    parse_integer(digits, 2)
        .map(|num| (num, NumberKind::Bin))
        .ok_or_else(|| LexError::at(lex.span(), LexErrorKind::InvalidNumber))
}

fn from_hex(lex: &mut Lexer<TokenKind>) -> Result<(i64, NumberKind), LexError> {
    let text = lex.slice();
    let digits = text
        .strip_prefix('$')
        .or_else(|| text.get(2..))
        .ok_or_else(|| LexError::at(lex.span(), LexErrorKind::InvalidNumber))?;
    parse_integer(digits, 16)
        .map(|num| (num, NumberKind::Hex))
        .ok_or_else(|| LexError::at(lex.span(), LexErrorKind::InvalidNumber))
}

fn from_char(lex: &mut Lexer<TokenKind>) -> Option<(i64, NumberKind)> {
    lex.slice()
        .chars()
        .nth(1)
        .map(|c| (c as i64, NumberKind::Char))
}

fn from_dec(lex: &mut Lexer<TokenKind>) -> Result<(i64, NumberKind), LexError> {
    parse_integer(lex.slice(), 10)
        .map(|num| (num, NumberKind::Dec))
        .ok_or_else(|| LexError::at(lex.span(), LexErrorKind::InvalidNumber))
}

fn from_float(lex: &mut Lexer<TokenKind>) -> Result<f64, LexError> {
    lex.slice()
        .parse::<f64>()
        .map_err(|_| LexError::at(lex.span(), LexErrorKind::InvalidNumber))
}

fn lex_error(lex: &mut Lexer<TokenKind>) -> LexError {
    let kind = match lex.slice().as_bytes().first() {
        Some(b'"') => LexErrorKind::InvalidString,
        Some(b'\'') => LexErrorKind::InvalidCharacterLiteral,
        _ => LexErrorKind::InvalidCharacter,
    };
    LexError::at(lex.span(), kind)
}

// `Float(f64)` makes TokenKind PartialEq-only (f64 is not Eq).
#[derive(Logos, Copy, Clone, Debug, PartialEq)]
#[logos(error(LexError, callback = lex_error))]
#[logos(skip r"[ \t\f\r\n]+")]
// Identifiers: a letter/underscore start, then word chars — no dots.
// A run of dots can never be an identifier, so `..` stays free as the
// range operator; labels starting with a dot (.COAST, .OPTR, .IF) get
// their own rule below, and a trailing `.w`/`.l` (e.g. `$f14000.l`,
// `d0.w`) lexes as one of those dot-labels, which the 68000 backend
// matches as a size suffix.
#[logos(subpattern id_al = r"[a-zA-Z_]")]
#[logos(subpattern id_body = r"[a-zA-Z0-9_]")]
#[logos(subpattern id = r"(?&id_al)(?&id_body)*")]
#[logos(subpattern pre_hex = r"(0[xX]|\$)")]
#[logos(subpattern pre_bin = r"(0[bB]|%)")]
pub enum TokenKind {
    Error,
    // Assigned by the CPU-specific parser after the Logos pass. Keeping this
    // distinct from Identifier makes the parser's classification explicit.
    CpuOpcode(CpuKind),
    Command(CommandKind),
    Label,

    #[regex("!(?&id)")]
    LocalIdentifier,

    // #[regex(r"\[\[[^\]]*\]\]", priority=10)]
    #[regex(r"```[^`]*```", priority = 10)]
    BigDocText,

    // Identifiers are dot-free so `..` can be a range operator; labels
    // starting with a dot (.COAST, .OPTR, .IF) get their own rule.
    #[regex("(?&id)")]
    #[regex(r"\.[a-zA-Z_][a-zA-Z0-9_]*")]
    Identifier,

    // Range operator for `for i in 0..N`.
    #[token("..")]
    DoubleDot,

    // Consume identifier-like suffixes as part of a number so inputs such as
    // `123abc` and `$12G` produce one useful invalid-number diagnostic rather
    // than silently becoming two unrelated tokens.
    // Logos needs the same explicit priority on two distinct prefix rules.
    #[allow(clippy::duplicated_attributes)]
    #[regex(r"[0-9][0-9a-zA-Z_]*", from_dec)]
    #[regex(r"(?&pre_hex)[0-9a-zA-Z_]*", from_hex, priority = 3)]
    #[regex(r"(?&pre_bin)[0-9a-zA-Z_]*", from_bin, priority = 3)]
    #[regex(r"'.'", from_char)]
    Number((i64, NumberKind)),

    // Float literal. The `..` range operator can't be confused with it:
    // a dot is only part of a float when digits follow it, and `0..256`
    // has a dot followed by a dot. Floats exist at assembly time only;
    // emitting one requires an explicit conversion like `round()`.
    #[regex(r"[0-9]+\.[0-9]+", from_float, priority = 4)]
    Float(f64),

    #[token("[")]
    OpenSquareBracket,

    #[token("]")]
    CloseSquareBracket,

    #[token("{")]
    OpenBrace,

    #[token("}")]
    CloseBrace,

    #[token("'")]
    Apostrophe,

    // Consume the suffix before a later quote can turn two exchanges
    // into a single multiline MadMac string.
    #[regex("[aA][fF]'")]
    AfPrime,

    #[token("(")]
    OpenBracket,

    #[token(")")]
    CloseBracket,

    #[token("*")]
    Star,
    #[token("+")]
    Plus,
    #[token("-")]
    Minus,
    #[token("/")]
    Slash,

    // #[token("\\")]
    // BackSlash,
    #[regex(r";;;.*?(\n|$)")]
    DocComment,

    #[regex(r"(;|//).*?(\n|$)")]
    Comment,

    #[token("&")]
    Ampersand,

    // Scoped names: `::core::SLEEP` (imports, absolute) or
    // `proc::time` (struct fields, relative) — one or more `::` segments.
    #[regex(r"(?:::(?&id)|(?&id))(::(?&id))+")]
    FqnIdentifier,

    #[regex(r#""([^"\\]|\\t|\\u|\\n|\\")*""#)]
    QuotedString,

    /// MadMac single-quoted filenames: `include 'jaguar.inc'`.
    #[regex(r"'[^']*'")]
    SingleQuotedString,

    #[token(",")]
    Comma,

    #[token("::")]
    DoubleColon,

    #[token(":")]
    Colon,

    #[token(">>")]
    DoubleGreaterThan,

    #[token("<<")]
    DoubleLessThan,

    #[token(">=")]
    GreaterThanEqual,

    #[token("<=")]
    LessThanEqual,

    #[token(">")]
    GreaterThan,

    #[token("<")]
    LessThan,

    #[token("==")]
    DoubleEquals,

    #[token("!=")]
    NotEquals,

    #[token("&&")]
    DoubleAmpersand,

    #[token("||")]
    DoubleBar,

    #[token("|")]
    Bar,

    #[token("^")]
    Caret,

    #[token("~")]
    Tilde,

    #[token("#")]
    Hash,

    #[token("!")]
    Pling,

    #[token("@")]
    At,

    #[token("=")]
    Equals,
}

pub fn to_tokens_no_comment(source_file: &grl_sources::SourceFile) -> Vec<Token<'_>> {
    use TokenKind::*;
    let not_comment = |k: &TokenKind| k != &DocComment && k != &Comment;
    let tokens = to_tokens_filter(source_file, not_comment);
    tokens
}

/// Tokenize a source file while retaining lexer failures and their source
/// ranges. Invalid lexemes are omitted from the parser stream; callers should
/// report the returned errors to the user.
pub fn to_tokens_no_comment_with_errors(
    source_file: &grl_sources::SourceFile,
) -> (Vec<Token<'_>>, Vec<LexError>) {
    lex_range(
        source_file,
        0..source_file.get_text().line_offsets.len(),
        parser_token,
    )
}

fn parser_token(kind: &TokenKind) -> bool {
    !matches!(
        kind,
        TokenKind::Comment | TokenKind::DocComment | TokenKind::Error
    )
}

/// MadMac treats a line whose first character is `*` as a comment
/// (`*------- fixed data`). Logos cannot express the line-start anchor, so
/// blank such lines out before lexing: byte offsets stay identical, the
/// parser simply sees no tokens on those lines, and no lexer errors leak
/// from inside the comment text.
fn mask_madmac_comment_lines(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.starts_with('*') && !text.contains("\n*") {
        return text.into();
    }

    let mut masked = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        if line.starts_with('*') {
            // Match byte lengths even for multibyte characters in comments.
            let body = line.strip_suffix('\n').unwrap_or(line);
            masked.extend(std::iter::repeat_n(' ', body.len()));
            masked.push_str(&line[body.len()..]);
        } else {
            masked.push_str(line);
        }
    }
    masked.into()
}

/// Converts a source file into a vector of tokens.
///
/// # Arguments
/// * `source_file`: The source file to convert.
/// * `predicate`: A predicate that determines which token kinds to include in the output.
///
/// # Returns
/// A vector of tokens, where each token is created by calling the `Token::new` constructor with the given token kind and parse text.
///
/// # Examples
/// ```
/// use gazm::frontend::{create_source_file, to_tokens_filter, TokenKind};
///
/// let source_file = create_source_file("Hello, world!");
/// let tokens = to_tokens_filter(&source_file, |tk| *tk == TokenKind::Identifier);
/// assert_eq!(tokens.len(), 2);
/// ```
pub fn to_tokens_filter<P>(source_file: &grl_sources::SourceFile, predicate: P) -> Vec<Token<'_>>
where
    P: Fn(&TokenKind) -> bool,
{
    lex_range(
        source_file,
        0..source_file.get_text().line_offsets.len(),
        predicate,
    )
    .0
}

// Keep small files on their existing worker. The parts and the final token
// buffer briefly coexist, so only split files large enough to amortise the copy.
pub(super) const MIN_PARALLEL_BYTES: usize = 128 * 1024;
const BYTES_PER_JOB: usize = 32 * 1024;

pub(super) fn lex_for_parser(
    source: &grl_sources::SourceFile,
    parallel: bool,
) -> (Vec<Token<'_>>, Vec<LexError>) {
    let text = source.get_text();
    if !parallel || text.source.len() < MIN_PARALLEL_BYTES {
        return to_tokens_no_comment_with_errors(source);
    }

    let count = (text.source.len() / BYTES_PER_JOB)
        .min(text.line_offsets.len())
        .min(rayon::current_num_threads());
    if count >= 2 {
        if let Some(tokens) = lex_parts(source, count) {
            return (tokens, Vec::new());
        }
    }
    to_tokens_no_comment_with_errors(source)
}

fn lex_parts(source: &grl_sources::SourceFile, count: usize) -> Option<Vec<Token<'_>>> {
    use rayon::prelude::*;
    let lines = source.get_text().line_offsets.len();
    let parts: Option<Vec<_>> = (0..count)
        .into_par_iter()
        .map(|i| {
            let range = i * lines / count..(i + 1) * lines / count;
            let (tokens, errors) = lex_range(source, range, parser_token);
            // A newline can split a quoted string or a fenced doc block. Logos
            // reports an unfinished token as an error, except that a lone single
            // quote is itself a token. Retry the whole file for either case so
            // diagnostics and multiline tokens always come from the serial lexer.
            if !errors.is_empty() || tokens.iter().any(|t| t.kind == TokenKind::Apostrophe) {
                return None;
            }
            Some(tokens)
        })
        .collect();
    let parts = parts?;
    let mut tokens = Vec::with_capacity(parts.iter().map(Vec::len).sum());
    for part in parts {
        tokens.extend(part);
    }
    Some(tokens)
}

/// A line-aligned window. Only the lexer borrows the masked text. Tokens
/// retain positions in the original file and can outlive this window.
pub(super) struct LexWindow<'a> {
    source: &'a grl_sources::SourceFile,
    masked: std::borrow::Cow<'a, str>,
    lines: Range<usize>,
    base: usize,
}

impl<'a> LexWindow<'a> {
    pub(super) fn new(source: &'a grl_sources::SourceFile, range: Range<usize>) -> Self {
        let text = source.get_text();
        let offset = |i: usize| {
            text.line_offsets
                .get(i)
                .map_or(text.source.len(), |r| r.start)
        };
        let base = offset(range.start);
        let masked = mask_madmac_comment_lines(&text.source[base..offset(range.end)]);
        Self {
            source,
            masked,
            lines: range,
            base,
        }
    }

    // Assembly averages about five tokens per line. Limit the reservation
    // for files with many short lines or long stretches of comments.
    pub(super) fn token_hint(&self) -> usize {
        (self.masked.len() / 3).min(self.lines.len().saturating_mul(5))
    }

    pub(super) fn parser_tokens<'b>(
        &'b self,
        errors: &'b mut Vec<LexError>,
    ) -> impl Iterator<Item = Token<'a>> + 'b {
        self.tokens(parser_token, errors)
    }

    fn tokens<'b>(
        &'b self,
        keep: impl Fn(&TokenKind) -> bool + 'b,
        errors: &'b mut Vec<LexError>,
    ) -> impl Iterator<Item = Token<'a>> + 'b {
        let source_file = self.source;
        let lines = &source_file.get_text().line_offsets;
        let mut line = self.lines.start;
        let base = self.base;
        TokenKind::lexer(&self.masked)
            .spanned()
            .filter_map(move |(result, range)| {
                let kind = result.unwrap_or_else(|error| {
                    errors.push(LexError::at(
                        error.span.start + base..error.span.end + base,
                        error.kind,
                    ));
                    TokenKind::Error
                });
                if !keep(&kind) {
                    return None;
                }
                let range = range.start + base..range.end + base;
                // Logos yields ordered byte ranges and skips line endings. Advance
                // by token start, since comments and doc blocks can span lines.
                while lines[line].end <= range.start {
                    line += 1;
                }
                debug_assert!(lines[line].contains(&range.start));
                let col = range.start - lines[line].start;
                let pos = grl_sources::Position::new(line, col, range, source_file.file_id);
                Some(Token::new(
                    kind,
                    ParseText {
                        source_file,
                        pos,
                        state: Default::default(),
                    },
                ))
            })
    }
}

fn lex_range(
    source_file: &grl_sources::SourceFile,
    range: Range<usize>,
    keep: impl Fn(&TokenKind) -> bool,
) -> (Vec<Token<'_>>, Vec<LexError>) {
    let mut errors = Vec::new();
    let window = LexWindow::new(source_file, range);
    let mut tokens = Vec::with_capacity(window.token_hint());
    tokens.extend(window.tokens(keep, &mut errors));
    (tokens, errors)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_preserve_tokens_and_global_positions() {
        let source = crate::frontend::create_source_file(concat!(
            "*é masked\r\n\r\nfoo \"é\"\n",
            ";;; doc\n  * 2 ; comment\n\n",
            "  include 'jaguar.inc'\n  fcb 'A', $ff\nlast"
        ));
        let (expected, errors) = to_tokens_no_comment_with_errors(&source);
        assert!(errors.is_empty());
        for count in 2..=source.get_text().line_offsets.len() {
            let tokens = lex_parts(&source, count).unwrap();
            assert_eq!(tokens.len(), expected.len());
            for (a, b) in tokens.iter().zip(&expected) {
                assert_eq!(a.kind, b.kind);
                assert_eq!(a.extra.pos, b.extra.pos);
            }
        }
    }

    #[test]
    fn split_multiline_tokens_and_errors_retry_the_whole_file() {
        for text in [
            "\"one\ntwo\"",
            "'one\ntwo'",
            "```one\ntwo```",
            "first\n 123bad",
            "first\n \"unterminated",
        ] {
            let padded = format!("{}{text}", " ".repeat(MIN_PARALLEL_BYTES));
            let source = crate::frontend::create_source_file(&padded);
            assert!(lex_parts(&source, 2).is_none(), "{text:?}");
            assert_eq!(
                lex_for_parser(&source, true),
                lex_for_parser(&source, false)
            );
        }
    }

    #[test]
    fn ordered_positions_match_random_access() {
        let text = concat!(
            "\r\n*é masked\r\n\n;;; doc\n; comment\r\n",
            "  foo \"é\" bar\r\n",
            "```multi\nline``` tail\n",
            "  123abc \tlast",
        );
        let source =
            grl_sources::SourceFile::new("positions", text, grl_sources::AsmSource::FileId(42));
        let all = to_tokens_filter(&source, |_| true);
        let (parsed, errors) = to_tokens_no_comment_with_errors(&source);
        let ids = to_tokens_filter(&source, |kind| *kind == TokenKind::Identifier);
        assert_eq!(
            ids.iter().map(|t| t.extra.get_text()).collect::<Vec<_>>(),
            ["foo", "bar", "tail", "last"]
        );
        assert_eq!(errors.len(), 1);
        assert_eq!(&text[errors[0].span.clone()], "123abc");
        assert_eq!(parsed.last().unwrap().extra.get_text(), "last");
        for token in all.iter().chain(&parsed).chain(&ids) {
            assert_eq!(token.extra.pos, source.get_position(token.extra.as_range()));
        }
    }

    #[test]
    fn empty_and_skipped_input_need_no_position() {
        for text in ["", "\n\r\n", "*é", "; comment\n\n*last"] {
            let source = crate::frontend::create_source_file(text);
            let (tokens, errors) = to_tokens_no_comment_with_errors(&source);
            assert!(tokens.is_empty() && errors.is_empty());
        }
    }

    #[test]
    fn madmac_comments_keep_byte_offsets_and_only_match_column_one() {
        let text = "*é\r\n *\n*\nfoo\n*last";
        assert_eq!(mask_madmac_comment_lines(text), "    \n *\n \nfoo\n     ");
        assert!(matches!(
            mask_madmac_comment_lines("x * y\n *"),
            std::borrow::Cow::Borrowed(_)
        ));
    }

    #[test]
    fn final_line_comment_is_tokenized() {
        let source = crate::frontend::create_source_file("; final comment");
        let tokens = to_tokens_filter(&source, |_| true);
        assert_eq!(
            tokens.iter().map(|token| token.kind).collect::<Vec<_>>(),
            vec![TokenKind::Comment]
        );
    }

    #[test]
    fn overflowing_number_becomes_error_token() {
        let source = crate::frontend::create_source_file("999999999999999999999999999999");
        let tokens = to_tokens_filter(&source, |_| true);
        assert_eq!(
            tokens.iter().map(|token| token.kind).collect::<Vec<_>>(),
            vec![TokenKind::Error]
        );
    }

    #[test]
    fn numeric_separators_must_be_between_digits() {
        for text in ["1_", "1__2", "$__ff", "%101_"] {
            let source = crate::frontend::create_source_file(text);
            let (_, errors) = to_tokens_no_comment_with_errors(&source);
            assert_eq!(errors.len(), 1, "expected one lexer error for {text:?}");
            assert_eq!(errors[0].kind, LexErrorKind::InvalidNumber);
            assert_eq!(errors[0].span, 0..text.len());
        }
    }

    #[test]
    fn numeric_suffixes_are_not_silently_split_into_tokens() {
        for text in ["123abc", "$12G", "%102", "0x12Q"] {
            let source = crate::frontend::create_source_file(text);
            let (_, errors) = to_tokens_no_comment_with_errors(&source);
            assert_eq!(errors.len(), 1, "expected one lexer error for {text:?}");
            assert_eq!(errors[0].kind, LexErrorKind::InvalidNumber);
            assert_eq!(errors[0].span, 0..text.len());
        }
    }

    #[test]
    fn valid_numeric_separators_still_tokenize() {
        for (text, expected) in [
            ("1_000", NumberKind::Dec),
            ("$ab_cd", NumberKind::Hex),
            ("%1010_0011", NumberKind::Bin),
        ] {
            let source = crate::frontend::create_source_file(text);
            let (tokens, errors) = to_tokens_no_comment_with_errors(&source);
            assert!(errors.is_empty(), "unexpected lexer error for {text:?}");
            assert!(matches!(tokens[0].kind, TokenKind::Number((_, kind)) if kind == expected));
        }
    }

    #[test]
    fn float_literals_tokenize_as_floats() {
        for text in ["3.14", "0.5", "127.0"] {
            let source = crate::frontend::create_source_file(text);
            let (tokens, errors) = to_tokens_no_comment_with_errors(&source);
            assert!(errors.is_empty(), "unexpected lexer error for {text:?}");
            assert!(
                matches!(tokens[0].kind, TokenKind::Float(..)),
                "{text:?} -> {:?}",
                tokens[0].kind
            );
        }
    }

    #[test]
    fn range_operator_is_not_a_float() {
        // `0..256` must stay Number(0), DoubleDot, Number(256) — the float
        // rule requires digits after the dot.
        let source = crate::frontend::create_source_file("0..256");
        let (tokens, errors) = to_tokens_no_comment_with_errors(&source);
        assert!(errors.is_empty(), "unexpected lexer error");
        assert_eq!(tokens.len(), 3, "{tokens:?}");
        assert!(matches!(tokens[0].kind, TokenKind::Number((0, _))));
        assert!(matches!(tokens[1].kind, TokenKind::DoubleDot));
        assert!(matches!(tokens[2].kind, TokenKind::Number((256, _))));
    }

    #[test]
    fn malformed_literals_have_specific_errors() {
        let source = crate::frontend::create_source_file("\"unterminated");
        let (_, errors) = to_tokens_no_comment_with_errors(&source);
        assert_eq!(errors[0].kind, LexErrorKind::InvalidString);
    }

    #[test]
    fn apostrophe_is_a_token_not_a_char_literal_error() {
        // MadMac single-quoted strings: a balanced `'ab'` run is one
        // SingleQuotedString token (dc.b 'text'). The Z80 backend's
        // `EX AF,AF'` is unaffected — the register includes its suffix.
        let source = crate::frontend::create_source_file("'ab'");
        let (tokens, errors) = to_tokens_no_comment_with_errors(&source);
        assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
        assert_eq!(
            tokens.iter().map(|token| token.kind).collect::<Vec<_>>(),
            vec![TokenKind::SingleQuotedString]
        );

        let source = crate::frontend::create_source_file("'");
        let (tokens, errors) = to_tokens_no_comment_with_errors(&source);
        assert!(errors.is_empty());
        assert_eq!(tokens[0].kind, TokenKind::Apostrophe);

        let source = crate::frontend::create_source_file("AF'");
        let (tokens, errors) = to_tokens_no_comment_with_errors(&source);
        assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
        assert_eq!(
            tokens.iter().map(|token| token.kind).collect::<Vec<_>>(),
            vec![TokenKind::AfPrime]
        );
    }

    #[test]
    fn square_brackets_tokenize_as_indexing_delimiters() {
        let source_file = crate::frontend::create_source_file("ldx [CRPROC]");
        let (tokens, errors) = to_tokens_no_comment_with_errors(&source_file);

        assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
        assert_eq!(
            tokens.iter().map(|token| token.kind).collect::<Vec<_>>(),
            vec![
                TokenKind::Identifier,
                TokenKind::OpenSquareBracket,
                TokenKind::Identifier,
                TokenKind::CloseSquareBracket,
            ]
        );
    }
}
