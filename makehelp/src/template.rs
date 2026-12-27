pub const TEMPLATE: &str = r#"
#[derive(Copy, Clone, Debug, Hash, PartialEq, Eq)]
pub enum ErrCode {
    {{#each errors}}
    {{id}},
    {{/each}}
}

impl ErrCode {
    pub fn short(self) -> &'static str {
        match self {
            {{#each errors}}
            Self::{{id}} => {{{short}}},
            {{/each}}
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            {{#each errors}}
            Self::{{id}} => {{{body}}},
            {{/each}}
        }
    }
}

pub const ERRORS: &[(&str, ErrCode)] = &[
{{#each errors}}
    ("{{topic}}", ErrCode::{{id}}),
{{/each}}
];
pub const OPCODES: &[(&str, &str)] = &[
{{#each names}}
    {{{this}}}
{{/each}}
];

fn opcode_text(cpu: &str, mnemonic: &str) -> Option<&'static str> {
    match (cpu, mnemonic) {
        {{#each opcodes}}
        {{{this}}}
        {{/each}}
        _ => None,
    }
}
"#;
