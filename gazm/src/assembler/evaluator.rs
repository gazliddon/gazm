#![forbid(unused_imports)]

use crate::{
    error::GResult,
    frontend::AstNodeKind::*,
    semantic::{eval, Ast, AstNodeId, AstNodeRef, EvalError, EvalErrorEnum},
};

use super::Assembler;

impl Assembler {
    /// Evaluate all macro args
    /// if all arguments were evaluated returns true
    pub fn eval_macro_args_node(
        &mut self,
        scope_id: u64,
        caller_id: AstNodeId,
        tree: &Ast,
    ) -> bool {
        tree.as_ref()
            .get(caller_id)
            .is_some_and(|node| self.eval_macro_args(scope_id, node))
    }

    pub fn eval_macro_args(&mut self, eval_scope_id: u64, caller_node: AstNodeRef) -> bool {
        let MacroCallProcessed {
            params_vec_of_id, ..
        } = &caller_node.value().item
        else {
            return false;
        };
        // A call site may be visited repeatedly with a new loop index or PC.
        // Rebind on every visit, including replay after forward labels resolve.
        // Even if one argument is unresolved, bind the rest for sizing.
        let mut resolved = 0;
        for (&id, arg) in params_vec_of_id.iter().zip(caller_node.children()) {
            if let Ok(value) = self.try_eval_node(arg, eval_scope_id) {
                if self.get_symbols_mut().set_value_for_id(id, value).is_ok() {
                    resolved += 1;
                }
            }
        }
        resolved == params_vec_of_id.len()
    }

    pub fn get_node_children(&self, node: AstNodeRef) -> Vec<AstNodeId> {
        node.children().map(|n| n.id()).collect()
    }

    /// Evaluate without constructing a diagnostic. Sizing may encounter
    /// forward references that will resolve during emission.
    pub(crate) fn try_eval_node(
        &self,
        node: AstNodeRef,
        current_scope_id: u64,
    ) -> Result<i64, EvalError> {
        let reader = self.asm_out.symbols.get_reader(current_scope_id);
        eval(&reader, &self.asm_out.struct_sizes, node)
    }

    pub(crate) fn try_eval_first_arg(
        &self,
        node: AstNodeRef,
        current_scope_id: u64,
    ) -> Option<i64> {
        self.try_eval_node(node.first_child()?, current_scope_id)
            .ok()
    }

    pub fn eval_node(&self, node: AstNodeRef, current_scope_id: u64) -> GResult<i64> {
        self.try_eval_node(node, current_scope_id)
            .map_err(|mut err| {
                if let EvalErrorEnum::SymbolNotFoud(name) = &mut err.source {
                    let scope = self
                        .get_symbols()
                        .get_fqn_from_id(current_scope_id)
                        .unwrap_or_default();
                    *name = format!("{scope}::{name}");
                }

                self.ast_error(node.tree(), err.into()).into()
            })
    }

    pub fn eval_first_arg_n<'a>(
        &self,
        node: AstNodeRef<'a>,
        current_scope_id: u64,
    ) -> GResult<(i64, AstNodeRef<'a>)> {
        let c = node
            .first_child()
            .ok_or_else(|| self.make_user_error("Missing argument", node, true))?;
        let v = self.eval_node(c, current_scope_id)?;
        Ok((v, c))
    }

    pub fn eval_first_arg(
        &self,
        node: AstNodeRef,
        current_scope_id: u64,
    ) -> GResult<(i64, AstNodeId)> {
        let c = node
            .first_child()
            .ok_or_else(|| self.make_user_error("Missing argument", node, true))?;
        let v = self.eval_node(c, current_scope_id)?;
        Ok((v, c.id()))
    }

    pub fn eval_two_args(&self, node: AstNodeRef, current_scope_id: u64) -> GResult<(i64, i64)> {
        let args = self.eval_n_args(node, 2, current_scope_id)?;
        assert!(args.len() == 2);
        Ok((args[0], args[1]))
    }

    pub fn eval_all_args(&self, node: AstNodeRef, current_scope_id: u64) -> GResult<Vec<i64>> {
        node.children()
            .map(|node| self.eval_node(node, current_scope_id))
            .collect()
    }

    pub fn eval_n_args(
        &self,
        node: AstNodeRef,
        n: usize,
        current_scope_id: u64,
    ) -> GResult<Vec<i64>> {
        node.children()
            .take(n)
            .map(|node| self.eval_node(node, current_scope_id))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        error::GazmErrorKind,
        frontend::ParsedFrom,
        semantic::{AstTree, ItemWithPos},
    };
    use grl_sources::{AsmSource, Position};

    #[test]
    fn evaluation_errors_keep_the_source_path_or_fall_back_for_unmapped_text() {
        let mut asm = Assembler::default();
        let id = asm.sources_mut().add_source_file("test.asm", "1.5");
        let scope = asm.get_symbols().get_root_scope_id();
        let evaluate = |range| {
            let tree = AstTree::new(ItemWithPos {
                item: Fnum(1.5, ParsedFrom::Expression),
                pos: Position::new(0, 0, range, AsmSource::FileId(id)),
            });
            let Err(GazmErrorKind::Diagnostic(diagnostic)) = asm.eval_node(tree.root(), scope)
            else {
                panic!("expected a diagnostic for an unconverted float");
            };
            diagnostic
        };
        let mapped = evaluate(0..3);
        assert_eq!(
            mapped.file,
            asm.sources().get_source_file_from_id(id).unwrap().file
        );
        assert_eq!(mapped.position.range(), 0..3);

        let unmapped = evaluate(50..53);
        assert_eq!(unmapped.file, std::path::Path::new("<unknown>"));
        assert_eq!(unmapped.message, mapped.message);
    }

    #[test]
    fn diagnostics_use_the_nearest_mapped_ancestor_without_changing_exact_lookups() {
        let mut asm = Assembler::default();
        let id = asm.sources_mut().add_source_file("test.asm", "1.5 + 2");
        let item = |range: std::ops::Range<usize>| ItemWithPos {
            item: Fnum(1.5, ParsedFrom::Expression),
            pos: Position::new(0, range.start, range, AsmSource::FileId(id)),
        };
        let mut tree = AstTree::new(item(0..7));
        let parent = tree.append(tree.root().id(), item(0..3));
        let generated = tree.append(parent, item(50..53));
        let leaf = tree.append(generated, item(60..63));
        let node = tree.get(leaf).unwrap();
        assert!(asm.get_source_info(&node.value().pos).is_err());
        let scope = asm.get_symbols().get_root_scope_id();
        let Err(GazmErrorKind::Diagnostic(diagnostic)) = asm.eval_node(node, scope) else {
            panic!("expected a diagnostic for an unconverted float");
        };
        assert_eq!(diagnostic.position.range(), 0..3);
        assert_eq!(
            diagnostic.file,
            asm.sources().get_source_file_from_id(id).unwrap().file
        );
    }
}
