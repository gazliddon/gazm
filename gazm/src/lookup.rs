#![forbid(unused_imports)]
use std::{collections::HashMap, sync::Arc};

use crate::{
    frontend::{AstNodeKind, LabelDefinition},
    gazmsymbols::{SymbolScopeId, SymbolTree},
    semantic::{iter_refs_recursive, Ast, AstNodeId},
};

use grl_sources::Position;

#[derive(Clone, Debug)]
pub struct LabelUsageAndDefintions {
    reference_pos_and_id: Vec<(Position, SymbolScopeId)>,
    pub symbols: Arc<SymbolTree>,
    symbol_id_to_definition_pos: HashMap<SymbolScopeId, Position>,
    pos_node_id: Vec<(Position, AstNodeId)>,
    docs: HashMap<AstNodeId, String>,
}

impl LabelUsageAndDefintions {
    pub fn new(tree: &Ast, symbols: &SymbolTree, docs: HashMap<AstNodeId, String>) -> Self {
        Self::from_shared(tree, Arc::new(symbols.clone()), docs)
    }

    pub(crate) fn from_shared(
        tree: &Ast,
        symbols: Arc<SymbolTree>,
        docs: HashMap<AstNodeId, String>,
    ) -> Self {
        use AstNodeKind::*;

        let mut reference_pos_and_id: Vec<(Position, SymbolScopeId)> = vec![];
        let mut symbol_id_to_definition: HashMap<SymbolScopeId, Position> = HashMap::new();

        // The arena count includes detached nodes, so it bounds the reachable count.
        let mut pos_node_id = Vec::with_capacity(tree.as_ref().nodes().len());
        for n in iter_refs_recursive(tree.as_ref().root()) {
            let v = n.value();
            pos_node_id.push((v.pos, n.id()));

            match &v.item {
                Label(LabelDefinition::Scoped(id)) | LocalLabel(LabelDefinition::Scoped(id)) => {
                    reference_pos_and_id.push((v.pos, *id))
                }

                LocalAssignment(LabelDefinition::Scoped(id))
                | Assignment(LabelDefinition::Scoped(id))
                | AssignmentFromPc(LabelDefinition::Scoped(id)) => {
                    symbol_id_to_definition.insert(*id, v.pos);
                }

                _ => (),
            }
        }

        // Keep traversal order for equally sized spans.
        pos_node_id.sort_by_key(|(a, _)| a.range().len());

        Self {
            reference_pos_and_id,
            symbols,
            symbol_id_to_definition_pos: symbol_id_to_definition,
            pos_node_id,
            docs,
        }
    }

    pub fn find_symbol_docs(&self, symbol_id: SymbolScopeId) -> Option<String> {
        self.symbol_id_to_definition_pos
            .get(&symbol_id)
            .and_then(|p| self.find_docs(p))
    }

    /// Find nodes that overlaps with this position
    pub fn find_nodes_from_pos(&self, pos: &Position) -> Vec<AstNodeId> {
        let ret = self
            .pos_node_id
            .iter()
            .filter_map(|(p, id)| if p.overlaps(pos) { Some(*id) } else { None })
            .collect();
        ret
    }

    /// Find node that contains this position
    /// will return the smallest node that intersects with this position
    pub fn find_node_from_pos(&self, pos: &Position) -> Option<AstNodeId> {
        self.pos_node_id
            .iter()
            .find(|(p, _)| p.overlaps(pos))
            .map(|(_p, id)| *id)
    }

    pub fn find_docs(&self, pos: &Position) -> Option<String> {
        self.find_node_from_pos(pos)
            .and_then(|id| self.docs.get(&id))
            .cloned()
    }

    /// Find all references to this symbol
    pub fn find_references(&self, id: SymbolScopeId) -> Vec<(Position, SymbolScopeId)> {
        self.reference_pos_and_id
            .iter()
            .filter(|(_, ths_id)| *ths_id == id)
            .cloned()
            .collect()
    }

    /// Find all to this posiiton
    pub fn find_references_from_pos(&self, pos: &Position) -> Vec<(Position, SymbolScopeId)> {
        if let Some(id) = self.find_symbol_id_at_pos(pos) {
            self.find_references(id)
        } else {
            vec![]
        }
    }

    pub fn find_symbol_referenced_at_pos(&self, pos: &Position) -> Option<SymbolScopeId> {
        self.reference_pos_and_id
            .iter()
            .find(|(p, _)| p.overlaps(pos))
            .map(|(_, id)| *id)
    }

    pub fn find_scope_at_pos(&self, _p: &Position) -> u64 {
        panic!()
    }

    pub fn find_symbol_defined_at_pos(&self, pos: &Position) -> Option<SymbolScopeId> {
        self.symbol_id_to_definition_pos
            .iter()
            .find(|(_, p)| p.overlaps(pos))
            .map(|(id, _)| *id)
    }

    /// Finds a symbol id at Pos
    /// Searches both references and definitions
    pub fn find_symbol_id_at_pos(&self, p: &Position) -> Option<SymbolScopeId> {
        self.find_symbol_referenced_at_pos(p)
            .or_else(|| self.find_symbol_defined_at_pos(p))
    }

    pub fn find_definition(&self, id: SymbolScopeId) -> Option<&Position> {
        self.symbol_id_to_definition_pos.get(&id)
    }

    /// Return the resolved symbol names and their definition positions.
    ///
    /// Labels are converted from textual definitions to scoped symbol IDs
    /// during semantic analysis, so consumers must use the symbol table here
    /// rather than inspecting the post-analysis AST for label text.
    pub fn definitions(&self) -> impl Iterator<Item = (String, Position)> + '_ {
        self.symbol_id_to_definition_pos
            .iter()
            .filter_map(|(id, pos)| {
                self.symbols
                    .get_symbol_info_from_id(*id)
                    .ok()
                    .map(|info| (info.name().to_owned(), *pos))
            })
    }

    pub fn references(&self) -> impl Iterator<Item = (String, Position)> + '_ {
        self.reference_pos_and_id
            .iter()
            .filter_map(|(position, id)| {
                self.symbols
                    .get_symbol_info_from_id(*id)
                    .ok()
                    .map(|info| (info.name().to_owned(), *position))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{assembler::Assembler, opts::Opts};

    #[test]
    fn batch_reassembly_skips_only_the_editor_index() {
        let path = std::env::temp_dir().join(format!("gazm_batch_{}.gazm", std::process::id()));
        std::fs::write(&path, "    org $1000\nstart:\n    jmp start\n").unwrap();
        let mut asm = Assembler::new(Opts {
            project_file: path.clone(),
            ..Default::default()
        })
        .unwrap();
        asm.assemble().unwrap();
        assert!(asm.asm_out.lookup.is_some());
        asm.opts.skip_lookup = true;
        asm.reassemble().unwrap();
        assert!(asm.asm_out.lookup.is_none());
        assert!(asm.asm_out.ast.is_some());
        assert!(asm
            .get_symbols()
            .get_root_reader()
            .get_symbol_info("start")
            .is_ok());
        asm.opts.skip_lookup = false;
        asm.reassemble().unwrap();
        assert!(asm
            .asm_out
            .lookup
            .unwrap()
            .references()
            .any(|(name, _)| name == "start"));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn lookup_shares_symbols_until_the_assembler_mutates_them() {
        let path = std::env::temp_dir().join(format!("gazm_lookup_{}.gazm", std::process::id()));
        std::fs::write(&path, "    org $1000\nstart:\n    jmp start\n").unwrap();
        let mut asm = Assembler::new(Opts {
            project_file: path.clone(),
            assemble_dir: Some(std::env::temp_dir()),
            ..Default::default()
        })
        .unwrap();
        let result = asm.assemble();
        std::fs::remove_file(path).unwrap();
        result.unwrap();

        let lookup = asm.asm_out.lookup.as_ref().unwrap();
        assert!(Arc::ptr_eq(&asm.asm_out.symbols, &lookup.symbols));
        let (_, reference) = lookup
            .references()
            .find(|(name, _)| name == "start")
            .unwrap();
        let id = lookup.find_symbol_referenced_at_pos(&reference).unwrap();
        assert_eq!(lookup.find_definition(id).unwrap().line(), 1);
        assert!(lookup.find_node_from_pos(&reference).is_some());

        asm.get_symbols_mut()
            .get_root_writer()
            .create_symbol("later")
            .unwrap();
        let snapshot = &asm.asm_out.lookup.as_ref().unwrap().symbols;
        assert!(snapshot.get_root_reader().get_symbol_info("later").is_err());
        assert!(asm
            .get_symbols()
            .get_root_reader()
            .get_symbol_info("later")
            .is_ok());
    }
}
