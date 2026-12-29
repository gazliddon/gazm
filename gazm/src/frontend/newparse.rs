use super::{
    err_kind_nomatch, from_item_children_tspan, from_item_tspan, get_identifier, get_label_string,
    get_quoted_string, keyword, parse_block, parse_expr, AstNodeKind, CommandKind, GazmParser,
    MsgPart, NodeId, PResult, TSpan, TokenKind,
};
use unraveler::{
    alt, delimited_kind, many0, map, match_span as ms, opt, preceded, tuple, Collection, Parser,
};

use crate::{cpukind::CpuKind, frontend::FrontEndErrorKind};

impl GazmParser {
    /// Consume the label terminator: MadMac `name::` (global) or `name:`.
    fn consume_label_colon(input: TSpan) -> PResult<TSpan> {
        alt((TokenKind::Colon, TokenKind::DoubleColon)).parse(input)
    }

    // Parse a single assembly statement
    pub fn parse_assembly(cpu_kind: CpuKind, input: TSpan) -> PResult<NodeId> {
        cpu_dispatch!(parse_opcode, cpu_kind, input)
    }

    pub fn parse_command_args(k: CommandKind, args: TSpan) -> PResult<NodeId> {
        use CommandKind::*;
        match k {
            Scope => Self::parse_scope(args),
            Put => Self::parse_put(args),
            WriteBin => Self::parse_writebin(args),
            IncBin => Self::parse_incbin(args),
            IncBinRef => Self::parse_incbin_ref(args),
            ZeroFill => Self::parse_zero_fills(args),
            Fill => Self::parse_fill(args),
            // `dcb.<size> count,value` — the Fill node's children are
            // [count, value] in MadMac order; the count is scaled to
            // bytes by the size.
            DcbB | DcbW | DcbL => Self::parse_dcb(k, args),
            EmitBytes => Self::parse_emit_bytes(args),
            EmitWords => Self::parse_emit_words(args),
            EmitLongs => Self::parse_emit_longs(args),
            EmitQuads => Self::parse_emit_quads(args),
            EmitString => Self::parse_emit_string(args),
            EmitMessage => Self::parse_emit_message(args),
            ZeroWords => Self::parse_zero_words(args),
            ReserveBytes => Self::parse_reserve_bytes(args),
            ReserveWords => Self::parse_reserve_words(args),
            ReserveLongs => Self::parse_reserve_longs(args),
            Org => Self::parse_org(args),
            Include => Self::parse_include(args),
            Exec => Self::parse_exec(args),
            Require => Self::parse_require(args),
            Import => Self::parse_import(args),
            GrabMem => Self::parse_grabmem(args),
            Section => Self::parse_section(args),
            Text | Data | Bss => Self::parse_section_kind(k, args),
            Extern => Self::parse_extern(args),
            Phrase | DPhrase | QPhrase | Even => Self::parse_align(k, args),
            SetDp => crate::cpu6809::frontend::parse_set_dp(args),
            // `name REGEQU rN` is parsed via the label path
            // (parse_label_statement), like `equ`.
            RegEqu => Err(crate::frontend::error::FrontEndError::error(
                args,
                crate::frontend::FrontEndErrorKind::Unexpected,
            )),
            Target | Macro | Struct | Equ => Err(crate::frontend::error::FrontEndError::error(
                args,
                crate::frontend::FrontEndErrorKind::Unexpected,
            )),
        }
    }

    /// `repeat <count> [, <index>] { body }`
    ///
    /// Count is an expression evaluated at assembly time; body children are
    /// assembled that many times. The optional `<index>` binds a loop
    /// variable (0-based) usable inside the body.
    ///
    /// New control-flow keywords (if/while/for/...) should follow this
    /// pattern: match by text via [`keyword`] from the statement-level
    /// alternatives in `parse_next_source_chunk`. Keywords are never
    /// reserved tokens, so they cannot collide with existing symbol names.
    pub fn parse_repeat(input: TSpan) -> PResult<NodeId> {
        // A line that starts with `repeat` but is not a valid repeat
        // construct (e.g. `REPEAT equ $C0`, `repeat:` as a label) must fall
        // through to the normal statement parser. The alternative machinery
        // aborts on fatal errors, so any failure here becomes a clean
        // NoMatch. This parser is only reached from the statement-level
        // alternatives, so that is always the right thing to do.
        let result = ms(preceded(
            keyword("repeat"),
            tuple((
                parse_expr,
                opt(preceded(TokenKind::Comma, get_label_string)),
                parse_block(many0(Self::parse_next_source_chunk)),
            )),
        ))(input);

        let (rest, (sp, (count, index, body))) = result.map_err(|_| err_kind_nomatch(input))?;

        // First child is the count expression; the rest is the loop body.
        let mut children = Vec::with_capacity(1 + body.len());
        children.push(count);
        children.extend(body);

        let node = from_item_children_tspan(AstNodeKind::Repeat { index }, &children, sp);
        Ok((rest, node))
    }

    /// `if <condition> { body } [else { body }]` — assembly-time
    /// conditional. The condition is evaluated during sizing; non-zero
    /// assembles the then-branch, zero the else-branch (if any).
    ///
    /// Children: condition expression, then-branch statements, and — when
    /// an `else` is present — an `Else` node holding the else-branch
    /// statements. `else if` chains parse as an `Else` node whose single
    /// child is a nested `If` node.
    pub fn parse_if(input: TSpan) -> PResult<NodeId> {
        let result = ms(preceded(
            keyword("if"),
            tuple((
                parse_expr,
                parse_block(many0(Self::parse_next_source_chunk)),
                opt(preceded(
                    keyword("else"),
                    alt((
                        parse_block(many0(Self::parse_next_source_chunk)),
                        map(Self::parse_if, |n| vec![n]),
                    )),
                )),
            )),
        ))(input);

        let (rest, (sp, (cond, then_body, else_part))) =
            result.map_err(|_| err_kind_nomatch(input))?;

        let then = then_body;
        let mut children = Vec::with_capacity(1 + then.len() + 1);
        children.push(cond);
        children.extend(then);

        if let Some(else_body) = else_part {
            children.push(from_item_children_tspan(AstNodeKind::Else, &else_body, sp));
        }

        let node = from_item_children_tspan(AstNodeKind::If, &children, sp);
        Ok((rest, node))
    }

    /// `while <condition> { body }` — assembly-time loop. The condition is
    /// re-evaluated each iteration; the body assembles while it is
    /// non-zero. Children: condition expression, then the body statements.
    pub fn parse_while(input: TSpan) -> PResult<NodeId> {
        let result = ms(preceded(
            keyword("while"),
            tuple((
                parse_expr,
                parse_block(many0(Self::parse_next_source_chunk)),
            )),
        ))(input);

        let (rest, (sp, (cond, body))) = result.map_err(|_| err_kind_nomatch(input))?;

        let mut children = Vec::with_capacity(1 + body.len());
        children.push(cond);
        children.extend(body);

        let node = from_item_children_tspan(AstNodeKind::While, &children, sp);
        Ok((rest, node))
    }

    /// `for <index> in <start>..<end> { body }` — assembly-time range loop.
    /// The index runs `start..end` (end exclusive), bound per iteration
    /// like a `repeat` index. Children: start expression, end expression,
    /// then the body statements.
    pub fn parse_for(input: TSpan) -> PResult<NodeId> {
        let result = ms(preceded(
            keyword("for"),
            tuple((
                get_label_string,
                keyword("in"),
                parse_expr,
                TokenKind::DoubleDot,
                parse_expr,
                parse_block(many0(Self::parse_next_source_chunk)),
            )),
        ))(input);

        let (rest, (sp, (index, _, start, _, end, body))) =
            result.map_err(|_| err_kind_nomatch(input))?;

        let mut children = Vec::with_capacity(2 + body.len());
        children.push(start);
        children.push(end);
        children.extend(body);

        let node = from_item_children_tspan(AstNodeKind::For { index }, &children, sp);
        Ok((rest, node))
    }

    /// Parse an interpolated message: a sequence of adjacent quoted
    /// strings and `{expr}` value parts, e.g.
    /// `log "table: " {sizeof(Proc)} " bytes"`. Returns the message parts
    /// (with `Value(i)` indexing the returned expression nodes in order).
    fn parse_msg_parts(input: TSpan) -> PResult<(Vec<MsgPart>, Vec<NodeId>)> {
        let mut parts: Vec<MsgPart> = vec![];
        let mut exprs: Vec<NodeId> = vec![];
        let mut rest = input;
        loop {
            if let Ok((next, text)) = get_quoted_string(rest) {
                parts.push(MsgPart::Text(text));
                rest = next;
            } else if let Ok((next, (_, expr))) = ms(delimited_kind(
                TokenKind::OpenBrace,
                parse_expr,
                TokenKind::CloseBrace,
            ))(rest)
            {
                parts.push(MsgPart::Value(exprs.len()));
                exprs.push(expr);
                rest = next;
            } else {
                break;
            }
        }
        if parts.is_empty() {
            return Err(crate::frontend::error::FrontEndError::error(
                input,
                FrontEndErrorKind::Unexpected,
            ));
        }
        Ok((rest, (parts, exprs)))
    }

    /// `assert <condition> [, message]` — compile-time check. The
    /// condition is evaluated during sizing; a zero (false) result fails
    /// the assembly with the message, if any. Children: the condition
    /// expression, then the message's value expressions.
    pub fn parse_assert(input: TSpan) -> PResult<NodeId> {
        let result = ms(preceded(
            keyword("assert"),
            tuple((
                parse_expr,
                opt(preceded(TokenKind::Comma, |i| Self::parse_msg_parts(i))),
            )),
        ))(input);

        let (rest, (sp, (cond, msg))) = result.map_err(|_| err_kind_nomatch(input))?;
        let mut children = vec![cond];
        let parts = match msg {
            Some((parts, exprs)) => {
                children.extend(exprs);
                parts
            }
            None => vec![],
        };
        let node = from_item_children_tspan(AstNodeKind::Assert(parts), &children, sp);
        Ok((rest, node))
    }

    /// `log <message>` — print during assembly. A message is a sequence
    /// of quoted strings and `{expr}` value parts, e.g.
    /// `log "table: " {sizeof(Proc)} " bytes"`. Children: the value
    /// expressions.
    pub fn parse_log(input: TSpan) -> PResult<NodeId> {
        let result = ms(preceded(keyword("log"), |i| Self::parse_msg_parts(i)))(input);

        let (rest, (sp, (parts, exprs))) = result.map_err(|_| err_kind_nomatch(input))?;
        let node = from_item_children_tspan(AstNodeKind::Log(parts), &exprs, sp);
        Ok((rest, node))
    }

    /// Only bare keywords control a loop. A trailing colon defines a label.
    fn loop_control(input: TSpan) -> Option<AstNodeKind> {
        let token = input.first()?;
        if token.kind != TokenKind::Identifier
            || matches!(
                input.at(1).map(|t| t.kind),
                Some(TokenKind::Colon | TokenKind::DoubleColon)
            )
        {
            return None;
        }
        let word = token.extra.get_text();
        if word.eq_ignore_ascii_case("break") {
            Some(AstNodeKind::Break)
        } else if word.eq_ignore_ascii_case("continue") {
            Some(AstNodeKind::Continue)
        } else {
            None
        }
    }

    pub fn parse_statement(input: TSpan) -> PResult<NodeId> {
        use TokenKind::*;

        if let Some(kind) = Self::loop_control(input) {
            let (rest, sp) = Identifier.parse(input)?;
            return Ok((rest, from_item_tspan(kind, sp)));
        }

        if matches!(
            input.first().map(|token| token.kind),
            Some(LocalIdentifier | Pling | At)
        ) {
            let (rest, node) = Self::parse_local_label(input)?;
            let (rest, _) = Self::consume_label_colon(rest)?;
            if keyword("equ")(rest).is_ok() {
                return Self::parse_equate(input);
            }
            return Ok((rest, Self::assign_label(node, input, None)?));
        }

        // Keep fn: and fn equ ... valid as ordinary symbol definitions.
        if input
            .first()
            .is_some_and(|t| t.extra.get_text().eq_ignore_ascii_case("fn"))
            && matches!(input.at(2).map(|t| t.kind), Some(OpenBracket))
        {
            return Self::parse_function(input);
        }
        let (rest, x) = get_identifier(input)?;

        match x {
            // A command word is only a command when it is not immediately
            // followed by a label colon: `FDB: equ 1` defines a label named
            // FDB. Same for plain labels.
            Command(_) if matches!(rest.first().map(|token| token.kind), Some(Colon)) => {
                Self::parse_label_statement(input, rest)
            }
            Command(cmd_kind) => Self::parse_command_args(cmd_kind, input),
            CpuOpcode(cpu_kind) => Self::parse_assembly(cpu_kind, input),
            Label => Self::parse_label_statement(input, rest),
            _ => Err(crate::frontend::error::FrontEndError::error(
                input,
                crate::frontend::FrontEndErrorKind::Unexpected,
            )),
        }
    }

    /// Finish a statement that starts with a label definition: route to
    /// `parse_equate` when the label is followed by `equ`, to
    /// `parse_macro_call` when followed by an argument list, or produce a
    /// plain PC equate (label = current PC) otherwise.
    fn parse_label_statement<'a>(input: TSpan<'a>, rest: TSpan<'a>) -> PResult<'a, NodeId> {
        use TokenKind::*;

        // MadMac global labels use `name::`; plain labels use `name:`.
        let rest_after_label = if matches!(
            rest.first().map(|token| token.kind),
            Some(Colon | DoubleColon)
        ) {
            rest.drop(1).unwrap_or(rest)
        } else {
            rest
        };

        match rest_after_label.first().map(|token| token.kind) {
            Some(QuotedString | SingleQuotedString) => {
                let (_, name) = get_label_string(input)?;
                let (tail, arg) = Self::macro_argument(rest_after_label)?;
                Ok((
                    tail,
                    from_item_children_tspan(AstNodeKind::MacroCall(name), &[arg], input),
                ))
            }
            Some(OpenBracket) => Self::parse_macro_call(input),
            _ if keyword("equ")(rest_after_label).is_ok() => Self::parse_equate(input),
            _ if keyword("regequ")(rest_after_label).is_ok() => {
                crate::cpujrisc::frontend::parse_reg_equate(input)
            }
            _ => Self::parse_label(input).and_then(|(rest, node)| {
                let (rest, _) = Self::consume_label_colon(rest)?;
                Ok((rest, Self::assign_label(node, input, None)?))
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        frontend::{create_source_file, to_tokens_no_comment, AstNodeKind, ParseInputs},
        opts::Opts,
    };

    #[test]
    fn loop_keywords_can_still_name_labels() {
        for (text, kind) in [
            ("bReAk", AstNodeKind::Break),
            ("CONTINUE", AstNodeKind::Continue),
        ] {
            let opts = Opts::default();
            let arena = crate::frontend::ParseArena::default();
            for suffix in ["", ":", "::"] {
                let source = create_source_file(&format!("{text}{suffix}"));
                let tokens = to_tokens_no_comment(&source);
                let inputs = ParseInputs::new(&source, &opts, &arena);
                let input = inputs.span(&tokens);
                let (rest, id) = GazmParser::parse_statement(input).unwrap();
                assert!(rest.is_empty());
                arena.inspect(id, |item| {
                    if suffix.is_empty() {
                        assert_eq!(item, &kind);
                    } else {
                        assert!(matches!(item, AstNodeKind::AssignmentFromPc(_)));
                    }
                });
            }
        }
    }

    #[test]
    fn colon_labels_consume_colon() {
        let opts = Opts::default();
        let source = create_source_file("start: nop");
        let tokens = to_tokens_no_comment(&source);
        let arena = crate::frontend::ParseArena::default();
        let inputs = ParseInputs::new(&source, &opts, &arena);
        let span = inputs.span(&tokens);

        let (rest, label) = GazmParser::parse_statement(span).unwrap();
        assert!(arena.inspect(label, |kind| matches!(
            kind,
            AstNodeKind::AssignmentFromPc(_)
        )));
        let (rest, opcode) = GazmParser::parse_statement(rest).unwrap();
        assert!(arena.inspect(opcode, |kind| matches!(
            kind,
            AstNodeKind::TargetSpecific(_)
        )));
        assert!(rest.is_empty());
    }

    #[test]
    fn colon_labels_support_equates() {
        let opts = Opts::default();
        let source = create_source_file("value: equ 1");
        let tokens = to_tokens_no_comment(&source);
        let arena = crate::frontend::ParseArena::default();
        let inputs = ParseInputs::new(&source, &opts, &arena);
        let span = inputs.span(&tokens);

        let (rest, equate) = GazmParser::parse_statement(span).unwrap();
        assert!(arena.inspect(equate, |kind| matches!(kind, AstNodeKind::Assignment(_))));
        assert!(rest.is_empty());
    }

    #[test]
    fn opcodes_are_single_statement_lines() {
        let opts = Opts::default();
        let source = create_source_file("lda #1 : sta 0");
        let tokens = to_tokens_no_comment(&source);
        let arena = crate::frontend::ParseArena::default();
        let inputs = ParseInputs::new(&source, &opts, &arena);
        let span = inputs.span(&tokens);

        let (rest, opcode) = GazmParser::parse_statement(span).unwrap();
        assert!(arena.inspect(opcode, |kind| matches!(
            kind,
            AstNodeKind::TargetSpecific(_)
        )));
        assert!(matches!(
            rest.first().map(|token| token.kind),
            Some(TokenKind::Colon)
        ));
    }

    #[test]
    fn labels_require_colons() {
        let opts = Opts::default();
        let source = create_source_file("start nop");
        let tokens = to_tokens_no_comment(&source);
        let arena = crate::frontend::ParseArena::default();
        let inputs = ParseInputs::new(&source, &opts, &arena);
        let span = inputs.span(&tokens);

        assert!(GazmParser::parse_statement(span).is_err());
    }
}
