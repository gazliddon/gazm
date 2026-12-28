use std::{borrow::Cow, collections::HashMap, sync::LazyLock};

use unraveler::{kind, Collection};

use crate::{
    cpu6800::frontend::lex_identifier as lex6800,
    cpu6809::frontend::lex_identifier as lex6809,
    cpukind::CpuKind,
    frontend::{directives::directives_for, err_nomatch, get_str},
};

use super::{CommandKind, PResult, TSpan, TokenKind};

/// Per-CPU assembler directive vocabularies, indexed by
/// `(cpu, lowercase name)`. Built once from [`directives_for`]: each CPU's
/// table maps its directive spellings (`db`, `.byte`, ...) to the shared
/// semantic [`CommandKind`]s.
pub static DIRECTIVES: LazyLock<HashMap<CpuKind, HashMap<String, CommandKind>>> =
    LazyLock::new(|| {
        let mut by_cpu: HashMap<CpuKind, HashMap<String, CommandKind>> = HashMap::new();
        for cpu in [
            CpuKind::Cpu6809,
            CpuKind::Cpu6800,
            CpuKind::Cpu6502,
            CpuKind::Cpu65c02,
            CpuKind::CpuZ80,
            CpuKind::Cpu68000,
            CpuKind::CpuJagrisc,
        ] {
            by_cpu.insert(
                cpu,
                directives_for(cpu)
                    .iter()
                    .map(|(name, kind)| (name.to_string(), *kind))
                    .collect(),
            );
        }
        by_cpu
    });

/// Lowercase ASCII text without allocating when it is already lowercase.
pub fn ascii_lowercase(text: &str) -> Cow<'_, str> {
    if text.bytes().any(|byte| byte.is_ascii_uppercase()) {
        Cow::Owned(text.to_ascii_lowercase())
    } else {
        Cow::Borrowed(text)
    }
}

pub fn command_kind(cpu: CpuKind, text: &str) -> Option<CommandKind> {
    let lowered = ascii_lowercase(text);
    DIRECTIVES
        .get(&cpu)
        .and_then(|table| table.get(lowered.as_ref()))
        .copied()
}

/// Match a single identifier token whose text equals `kw` (case-insensitive)
/// and return the consumed span.
///
/// Keywords are only special where a parser chooses to match them — at
/// statement level, or after a label colon for `equ` — never in the token
/// stream itself. So user symbols with the same spelling (`REPEAT`,
/// `LOOP`, ...) keep working everywhere else, and new keywords can never
/// collide with existing code.
pub fn keyword(kw: &str) -> impl FnMut(TSpan) -> PResult<TSpan> + '_ {
    move |input| {
        let (rest, matched) = kind(TokenKind::Identifier)(input)?;
        if get_str(&matched).eq_ignore_ascii_case(kw) {
            Ok((rest, matched))
        } else {
            err_nomatch(input)
        }
    }
}

/// Returns either
/// TokenKind::CpuOpcode
/// TokenKind::Label
/// TokenKind::Command
pub fn lex_identifier(c: CpuKind, text: &str) -> TokenKind {
    cpu_dispatch!(lex, c, text)
}

/// Match an identifier, joining a trailing `.b`/`.w`/`.l` suffix token
/// (MadMac `dc.w`, `move.l`) so classification and command matching see
/// the full word. Returns (rest, span-of-the-word, lowercased text).
pub fn ident_and_suffix(input: TSpan) -> PResult<(TSpan, String)> {
    with_identifier(input, str::to_owned)
}

/// Classify a word while its normalized spelling is borrowed. Only join
/// MadMac suffixes that the parser actually consumes.
pub(crate) fn with_identifier<T>(
    input: TSpan,
    classify: impl FnOnce(&str) -> T,
) -> PResult<(TSpan, T)> {
    let (mut rest, matched) = kind(TokenKind::Identifier)(input)?;
    let text = get_str(&matched);
    let suffix = match rest.first() {
        Some(token) if matches!(token.kind, TokenKind::Label | TokenKind::Identifier) => {
            match token.extra.get_text().as_bytes() {
                [b'.', b'b' | b'B'] => ".b",
                [b'.', b'w' | b'W'] => ".w",
                [b'.', b'l' | b'L'] => ".l",
                _ => "",
            }
        }
        _ => "",
    };
    if !suffix.is_empty() {
        rest = rest.drop(1).expect("suffix token is present");
    }

    let value = if suffix.is_empty() && !text.bytes().any(|b| b.is_ascii_uppercase()) {
        classify(text)
    } else {
        // Ordinary mnemonics stay inline. Longer user labels remain valid.
        let mut word = smallvec::SmallVec::<[u8; 32]>::from_slice(text.as_bytes());
        word.make_ascii_lowercase();
        word.extend_from_slice(suffix.as_bytes());
        classify(std::str::from_utf8(&word).expect("ASCII folding preserves UTF-8"))
    };
    Ok((rest, (matched, value)))
}

/// Classify an identifier after the raw Logos pass. Directives come from
/// the selected CPU's vocabulary table; opcode lookup is delegated to the
/// selected CPU backend.
pub fn classify_identifier(cpu: Option<CpuKind>, text: &str) -> TokenKind {
    if let Some(command) = command_kind(cpu.unwrap_or_default(), text) {
        return TokenKind::Command(command);
    }

    match cpu {
        Some(cpu) => lex_identifier(cpu, text),
        None => TokenKind::Identifier,
    }
}

/// Returns either
/// TokenKind::CpuOpcode
/// TokenKind::Label
/// TokenKind::Command
pub fn get_identifier(input: TSpan) -> PResult<TokenKind> {
    // todo needs to handle local labels as well

    use CpuKind::*;

    use TokenKind::{Command, Identifier, Label};

    let c = input.extra().cpu_kind;

    let (rest, (_, kind)) = with_identifier(input, |text| classify_identifier(c, text))?;

    match kind {
        TokenKind::Command(command) => Ok((rest, Command(command))),
        TokenKind::Identifier | TokenKind::CpuOpcode(_) | TokenKind::Label => Ok((rest, kind)),
        _ => err_nomatch(input),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::{create_source_file, to_tokens_no_comment, ParseInputs};
    use crate::opts::Opts;

    #[test]
    fn only_size_suffixes_are_consumed() {
        let opts = Opts {
            cpu: CpuKind::Cpu68000,
            ..Default::default()
        };
        for (input, expected) in [("DC.B", "dc.b"), ("dc.W", "dc.w"), ("MoVe.L", "move.l")] {
            let source = create_source_file(input);
            let tokens = to_tokens_no_comment(&source);
            let arena = crate::frontend::ParseArena::default();
            let inputs = ParseInputs::new(&source, &opts, &arena);
            let span = inputs.span(&tokens);
            let (rest, (_, text)) = ident_and_suffix(span).unwrap();
            assert_eq!(text, expected);
            assert!(rest.is_empty());
        }
        let source = create_source_file("LDA PaRaM");
        let tokens = to_tokens_no_comment(&source);
        let arena = crate::frontend::ParseArena::default();
        let inputs = ParseInputs::new(&source, &opts, &arena);
        let span = inputs.span(&tokens);
        let (rest, (_, text)) = ident_and_suffix(span).unwrap();
        assert_eq!(text, "lda");
        assert_eq!(rest.first().unwrap().extra.get_text(), "PaRaM");
    }
}
