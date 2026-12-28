use crate::{frontend::AstNodeKind, gazmsymbols::SymbolScopeId, semantic::AstNodeId};
use std::num::NonZeroUsize;
use thin_vec::ThinVec;

/// Statements in emission order. Most keep their AST encoding. Store only
/// replacements (e.g. Org -> SetPc or extended -> direct) in a separate arena.
/// Fixups belong to individual visits, since two iterations can size the
/// same AST node differently.
#[derive(Debug, Default, Clone)]
pub struct AssemblyPlan {
    entries: Vec<PlanEntry>,
    fixups: Vec<AstNodeKind>,
}

/// One statement after expanding macros and loops.
#[derive(Debug, Clone)]
pub struct PlanEntry {
    pub scope_id: u64,
    pub node_id: AstNodeId,
    /// Emission checks this logical address before writing any bytes.
    pub pc: usize,
    /// Loop indices in application order, empty outside indexed loops.
    pub bindings: ThinVec<(SymbolScopeId, i64)>,
    // One-based so statements without a fixup need no separate tag.
    fixup: Option<NonZeroUsize>,
}

impl AssemblyPlan {
    pub fn entries(&self) -> &[PlanEntry] {
        &self.entries
    }

    /// Pair each statement with its optional replacement in emission order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&PlanEntry, Option<&AstNodeKind>)> {
        self.entries.iter().map(|entry| {
            (
                entry,
                entry.fixup.map(|index| &self.fixups[index.get() - 1]),
            )
        })
    }

    pub(super) fn push(
        &mut self,
        scope_id: u64,
        node_id: AstNodeId,
        pc: usize,
        fixup: Option<AstNodeKind>,
        bindings: &[(SymbolScopeId, i64)],
    ) {
        let fixup = fixup.and_then(|kind| {
            self.fixups.push(kind);
            NonZeroUsize::new(self.fixups.len())
        });
        self.entries.push(PlanEntry {
            scope_id,
            node_id,
            pc,
            fixup,
            bindings: bindings.into(),
        });
    }
}
