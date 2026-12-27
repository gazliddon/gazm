#![forbid(unused_imports)]
use crate::frontend::LabelDefinition;
use std::str::FromStr;

use super::{AstNodeKind, ParsedFrom};

#[derive(Debug, PartialEq, Clone)]
pub enum StructMemberType {
    Byte,
    Word,
    DWord,
    QWord,
    UserType(String),
}

impl FromStr for StructMemberType {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let ret = match s {
            "byte" => StructMemberType::Byte,
            "word" => StructMemberType::Word,
            "dword" => StructMemberType::DWord,
            "qword" => StructMemberType::QWord,
            _ => StructMemberType::UserType(s.to_string()),
        };

        Ok(ret)
    }
}

impl StructMemberType {
    pub fn to_size_item(&self) -> AstNodeKind {
        self.size_item_with(|text| text.into())
    }

    pub(crate) fn size_item_with(
        &self,
        intern: impl FnOnce(&str) -> std::sync::Arc<str>,
    ) -> AstNodeKind {
        use AstNodeKind::*;
        use ParsedFrom::Expression;
        match self {
            Self::Byte => Num(1, Expression),
            Self::Word => Num(2, Expression),
            Self::DWord => Num(4, Expression),
            Self::QWord => Num(8, Expression),
            Self::UserType(name) => Label(LabelDefinition::Text(intern(&format!("{name}.size")))),
        }
    }
}

#[derive(Debug, PartialEq, Clone)]
pub struct StructEntry {
    pub name: String,
    pub item_type: StructMemberType,
}
