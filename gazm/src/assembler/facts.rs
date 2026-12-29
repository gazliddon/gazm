//! Opt-in compiler facts for tooling. Position file IDs and symbol IDs are
//! local to the returned assembly. No project-wide or cross-target index here.
use super::Assembler;
pub use crate::gazmsymbols::SymbolScopeId;
use crate::{
    cpukind::CpuKind,
    error::{GResult, GazmErrorKind},
    frontend::{AstNodeKind, LabelDefinition},
    opts::Opts,
    semantic::{Ast, AstNodeId, AstNodeRef},
};
pub use grl_sources::Position;
use std::{collections::HashMap, ops::Range};

#[derive(Debug, Clone)]
pub struct Origin {
    pub position: Position,
    /// Include directives, from the entry file to the immediate parent.
    pub includes: Vec<Position>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolRole {
    Label,
    Assignment,
    Reference,
}
#[derive(Debug, Clone)]
pub struct SymbolSite {
    pub id: SymbolScopeId,
    /// A PC label can share its value with a constant (for example G_RAM).
    pub role: SymbolRole,
    /// For a use in a detached body, identifies this particular expansion.
    pub expansion: Option<usize>,
    pub origin: Origin,
}
#[derive(Debug, Clone)]
pub struct Expansion {
    pub call: Origin,
    pub declaration: Origin,
    pub scope_id: u64,
}
#[derive(Debug, Clone)]
pub struct EmittedRange {
    pub logical: Range<usize>,
    pub physical: Range<usize>,
    pub origin: Origin,
    /// Indices into SourceFacts::expansions, outermost first.
    pub macros: Vec<usize>,
    pub instruction: bool,
}
#[derive(Debug, Clone)]
pub struct SourceFacts {
    pub target: Option<String>,
    pub cpu: CpuKind,
    pub symbols: Vec<SymbolSite>,
    pub expansions: Vec<Expansion>,
    pub writes: Vec<EmittedRange>,
    ancestors: HashMap<AstNodeId, Vec<Position>>,
}
impl SourceFacts {
    pub(crate) fn origin(&self, node: AstNodeRef) -> Origin {
        let mut current = Some(node);
        while let Some(parent) = current {
            if let Some(chain) = self.ancestors.get(&parent.id()) {
                return Origin {
                    position: node.value().pos,
                    includes: chain.clone(),
                };
            }
            current = parent.parent();
        }
        Origin {
            position: node.value().pos,
            includes: Vec::new(),
        }
    }
    pub(crate) fn attach(&mut self, root: AstNodeId, site: AstNodeRef) {
        let mut chain = self.origin(site).includes;
        chain.push(site.value().pos);
        self.ancestors.insert(root, chain);
    }
    // Macro definitions are detached during binding. Keep their original
    // include path even when a filename argument creates a specialized copy.
    pub(crate) fn inherit(&mut self, root: AstNodeId, node: AstNodeRef) {
        self.ancestors.insert(root, self.origin(node).includes);
    }
    pub(super) fn collect_macro(
        &mut self,
        body: AstNodeRef,
        scope: u64,
        symbols: &crate::gazmsymbols::SymbolTree,
        site: usize,
    ) {
        let reader = symbols.get_reader(scope);
        for node in body.descendants() {
            let (AstNodeKind::Label(def) | AstNodeKind::LocalLabel(def)) = &node.value().item
            else {
                continue;
            };
            let id = match def {
                LabelDefinition::Scoped(id) => *id,
                LabelDefinition::Text(name) | LabelDefinition::TextScoped(name) => {
                    let Ok(info) = reader.get_symbol_info(name) else {
                        continue;
                    };
                    info.symbol_id
                }
            };
            self.symbols.push(SymbolSite {
                id,
                role: SymbolRole::Reference,
                expansion: Some(site),
                origin: self.origin(node),
            });
        }
    }
    pub(super) fn collect(&mut self, ast: &Ast) {
        use AstNodeKind::*;
        use LabelDefinition::Scoped;
        for node in ast.descendants() {
            let (id, role) = match &node.value().item {
                Label(Scoped(id)) | LocalLabel(Scoped(id)) => (*id, SymbolRole::Reference),
                Assignment(Scoped(id)) | LocalAssignment(Scoped(id)) => {
                    (*id, SymbolRole::Assignment)
                }
                AssignmentFromPc(Scoped(id)) | LocalAssignmentFromPc(Scoped(id)) => {
                    (*id, SymbolRole::Label)
                }
                _ => continue,
            };
            self.symbols.push(SymbolSite {
                id,
                role,
                expansion: None,
                origin: self.origin(node),
            });
        }
        self.ancestors.clear();
    }
}

impl Assembler {
    /// Assemble one target and keep the source provenance of individual
    /// writes. No project outputs are written. Use a separate result per target.
    pub fn assemble_with_facts(mut opts: Opts) -> GResult<Self> {
        opts.skip_lookup = false;
        opts.skip_source_map = false;
        opts.file_ir = false;
        opts.ir_cache = false;
        if !super::supports_file_ir(opts.cpu) {
            return Err("Source facts require the assembly IR backend"
                .to_string()
                .into());
        }
        let facts = SourceFacts {
            target: opts.target_name.clone(),
            cpu: opts.cpu,
            symbols: vec![],
            expansions: vec![],
            writes: vec![],
            ancestors: HashMap::new(),
        };
        let mut asm = Self::new_for_assembly(opts).map_err(GazmErrorKind::Misc)?;
        asm.asm_out.source_facts = Some(Box::new(facts));
        asm.assemble_project()?;
        Ok(asm)
    }
}
