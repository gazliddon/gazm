#![deny(unused_imports)]

use super::{
    from_item_child_tspan, from_item_children_tspan, from_item_tspan, get_text, parse_block,
    parse_expr, AstNodeKind, CommandKind, GazmParser, NodeId, PResult, StructMemberType, TSpan,
    TokenKind::{CloseSquareBracket, Colon, Comma, Identifier, Label, OpenSquareBracket},
};

use unraveler::{
    alt, kind, map, match_span as ms, opt, pair, preceded, sep_list0, succeeded, tuple,
};

use CommandKind::Struct;

impl GazmParser {
    pub fn parse_array_def(input: TSpan) -> PResult<NodeId> {
        let (rest, (_, matched, _)) =
            tuple((OpenSquareBracket, parse_expr, CloseSquareBracket))(input)?;

        Ok((rest, matched))
    }

    pub fn parse_struct_entry(input: TSpan) -> PResult<NodeId> {
        let (rest, (name, _, (entry_span, entry_type), (array_def_sp, array))) = tuple((
            alt((Label, Identifier)),
            Colon,
            parse_struct_arg_type,
            ms(opt(Self::parse_array_def)),
        ))(input)?;

        let size = entry_type.size_item_with(|text| entry_span.extra().intern(text));

        let children = [
            array.unwrap_or_else(|| Self::from_num_tspan(1, array_def_sp)),
            from_item_tspan(size, entry_span),
            from_item_tspan(AstNodeKind::Mul, array_def_sp),
        ];

        let name = get_text(name).to_owned();

        let expr = from_item_children_tspan(AstNodeKind::PostFixExpr, &children, entry_span);
        let node = from_item_child_tspan(AstNodeKind::StructEntry(name), expr, input);

        Ok((rest, node))
    }

    pub fn parse_struct(input: TSpan) -> PResult<NodeId> {
        let (rest, (sp, (label, entries))) = ms(pair(
            preceded(Struct, alt((Label, Identifier))),
            parse_block(succeeded(
                // One entry per line (`name : type`), with commas accepted
                // for back-compat with existing sources.
                sep_list0(Self::parse_struct_entry, opt(Comma)),
                opt(Comma),
            )),
        ))(input)?;

        let text = get_text(label);

        let node = from_item_children_tspan(AstNodeKind::StructDef(text), &entries, sp);

        Ok((rest, node))
    }
}

fn parse_struct_arg_type(input: TSpan) -> PResult<(TSpan, StructMemberType)> {
    let as_arg_type =
        |i| -> StructMemberType { get_text(i).to_string().parse::<StructMemberType>().unwrap() };
    ms(map(alt((kind(Label), kind(Identifier))), as_arg_type))(input)
}

// Always compile so I get IDE errors
#[allow(unused_imports)]
mod test {
    use super::*;
    use crate::{frontend::*, opts::Opts};

    use grl_eval::OperatorTraits;
    // Only include dev deps if test cfg
    #[cfg(test)]
    use pretty_assertions::{assert_eq, assert_ne, assert_str_eq};

    use grl_sources::SourceFile;
    use thin_vec::thin_vec;
    use unraveler::Collection;
    use LabelDefinition::Text;

    #[test]
    fn test_struct() {
        use AstNodeKind::*;

        let text = r#"
        struct my_struct 
        { test : byte, spanner : byte,
        book  : word
        }"#;

        let opts = Opts::default();

        let sf = create_source_file(text);
        let tokens = to_tokens_no_comment(&sf);

        let ts: Vec<_> = tokens.iter().map(|t| t.kind).collect();
        println!("{:?}", ts);

        let arena = crate::frontend::ParseArena::default();
        let inputs = ParseInputs::new(&sf, &opts, &arena);
        let span = inputs.span(&tokens);

        let (rest, matched) = GazmParser::parse_struct(span).unwrap();

        assert!(rest.is_empty());
        arena.commit(matched);
        let tree = arena.finish();
        let entry = tree.root().children().next().unwrap();
        let items = (
            entry.value().item.clone(),
            entry
                .children()
                .map(|child| child.value().item.clone())
                .collect::<thin_vec::ThinVec<_>>(),
        );
        let desired = (
            StructDef("my_struct".to_owned()),
            thin_vec![
                StructEntry("test".into()),
                StructEntry("spanner".into()),
                StructEntry("book".into()),
            ],
        );

        assert_eq!(items, desired);
    }
}
