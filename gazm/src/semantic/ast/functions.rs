//! Bind calls after include instances and lexical scopes are known. The
//! immutable file cache never contains symbol IDs or binary file sizes.
use super::*;
use grl_utils::{FileIo, PathSearcher};
use std::path::{Path, PathBuf};
use AstNodeKind::*;

impl AstCtx<'_> {
    fn file_length(&mut self, id: AstNodeId, path: &Path) -> Result<AstNodeKind, Diagnostic> {
        let size = self.ctx.get_file_size(path).map_err(|e| {
            self.node_error(format!("filesize '{}': {e}", path.display()), id, true)
        })?;
        let loader = self.ctx.get_source_file_loader_mut();
        if let Ok(full) = loader.get_full_path(path) {
            loader.add_to_files_read(full);
        }
        Ok(Num(size as i64, crate::frontend::ParsedFrom::Expression))
    }

    pub(super) fn bind_functions(
        &mut self,
        sites: &[(AstNodeId, Option<AstNodeId>)],
    ) -> Result<(), Diagnostic> {
        let mut functions = HashMap::new();
        let root = self.get_root_scope_tracker().scope();
        let scope_of =
            |tree: &AstTree, scope: Option<AstNodeId>| match scope.map(|id| &tree.value(id).item) {
                Some(ScopeId(id)) => *id,
                _ => root,
            };
        for &(id, scope) in sites {
            match self.get_tree().value(id).item.clone() {
                FileSize(path) => {
                    let item = self.file_length(id, &path)?;
                    self.ast_tree.set_item(id, item);
                }
                Function(name, params) => {
                    let scope = scope_of(self.get_tree(), scope);
                    if matches!(name.as_str(), "sizeof" | "filesize")
                        || gazm_ir::Builtin::lookup(&name).is_some()
                    {
                        return Err(self.node_error(
                            format!("Cannot redefine builtin function '{name}'"),
                            id,
                            true,
                        ));
                    }
                    if functions
                        .insert((scope, name.clone()), (id, params.len()))
                        .is_some()
                    {
                        return Err(self.node_error(
                            format!("Duplicate function '{name}'"),
                            id,
                            true,
                        ));
                    }
                    for (i, p) in params.iter().enumerate() {
                        if params[..i].contains(p) {
                            return Err(self.node_error(
                                format!("Duplicate parameter '{p}' in {name}"),
                                id,
                                true,
                            ));
                        }
                    }
                    // Parameter names are local to this expression. Free names
                    // remain in the normal label pass at the declaration site.
                    let mut cursor = self.get_tree().get(id).unwrap().cursor();
                    while let Some(child) = cursor.next(self.get_tree()) {
                        if let Label(LabelDefinition::Text(label)) =
                            &self.get_tree().value(child).item
                        {
                            if let Some(index) = params.iter().position(|p| p == label.as_ref()) {
                                self.ast_tree.set_item(child, Parameter(index));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        for &(id, scope) in sites {
            let Call(name) = &self.get_tree().value(id).item else {
                continue;
            };
            let scope = scope_of(self.get_tree(), scope);
            let Some(&(def, arity)) = functions
                .get(&(scope, name.clone()))
                .or_else(|| functions.get(&(root, name.clone())))
            else {
                return Err(self.node_error(format!("Unknown function {name}"), id, true));
            };
            let count = self.get_tree().get(id).unwrap().children().count();
            if count != arity {
                let pos = self.get_tree().value(def).pos;
                let location = self
                    .ctx
                    .get_source_info(&pos)
                    .map(|s| format!("{}:{}", s.file().display(), pos.line() + 1))
                    .unwrap_or_else(|_| pos.to_string());
                return Err(self.node_error(format!("Function {name} takes {arity} arguments, got {count} (defined at {location})"),id,true));
            }
            self.ast_tree.set_item(id, Invoke(def));
        }
        let mut done = std::collections::HashSet::new();
        for &(def, _) in functions.values() {
            self.check_calls(def, &mut Vec::new(), &mut done)?;
        }
        Ok(())
    }

    fn check_calls(
        &self,
        id: AstNodeId,
        active: &mut Vec<AstNodeId>,
        done: &mut std::collections::HashSet<AstNodeId>,
    ) -> Result<(), Diagnostic> {
        if done.contains(&id) {
            return Ok(());
        }
        active.push(id);
        for node in self.get_tree().get(id).unwrap().descendants() {
            if let Invoke(def) = node.value().item {
                if active.contains(&def) || active.len() >= 64 {
                    let decl = self.get_tree().value(def);
                    let Function(name, _) = &decl.item else {
                        unreachable!()
                    };
                    return Err(self.node_error(format!("Recursive or excessively nested function '{name}' (defined at line {})",decl.pos.line()+1),node.id(),true));
                }
                self.check_calls(def, active, done)?;
            }
        }
        active.pop();
        done.insert(id);
        Ok(())
    }

    // Macro parameters normally occupy numeric symbol slots. Bind quoted
    // arguments separately so no path ever masquerades as an integer.
    pub(super) fn specialize_paths(
        &mut self,
        def: AstNodeId,
        call: AstNodeId,
        params: &[String],
    ) -> Result<(AstNodeId, Vec<String>), Diagnostic> {
        let args: Vec<_> = self
            .get_tree()
            .get(call)
            .unwrap()
            .children()
            .map(|n| n.id())
            .collect();
        if params.len() != args.len() {
            return Err(self.node_error(
                format!("Macro takes {} arguments, got {}", params.len(), args.len()),
                call,
                true,
            ));
        }
        let mut paths = HashMap::new();
        let mut numeric = Vec::new();
        for (name, arg) in params.iter().zip(args) {
            if let PathArgument(path) = self.get_tree().value(arg).item.clone() {
                paths.insert(name.as_str(), path);
                self.get_tree_mut().detach(arg);
            } else {
                numeric.push(name.clone());
            }
        }
        let copy = self.copy_body(def, &paths, call)?;
        if let Some(facts) = &mut self.ctx.asm_out.source_facts {
            if let Some(node) = self.ast_tree.tree.get(def) {
                facts.inherit(copy, node);
            }
        }
        Ok((copy, numeric))
    }

    fn copy_body(
        &mut self,
        id: AstNodeId,
        paths: &HashMap<&str, PathBuf>,
        call: AstNodeId,
    ) -> Result<AstNodeId, Diagnostic> {
        let mut value = self.get_tree().value(id).clone();
        let path = |name: &str| {
            paths.get(name).ok_or_else(|| {
                self.node_error(format!("Expected a quoted path for '{name}'"), call, true)
            })
        };
        match &value.item {
            BinaryParameter(name) => value.item = IncBin(path(name)?.clone()),
            FileSizeParameter(name) => value.item = self.file_length(call, path(name)?)?,
            FileOp { .. } => return Ok(self.ast_tree.create_orphan(SharedOp(id), value.pos)),
            _ => {}
        }
        let copy = self.get_tree_mut().orphan(value);
        let children: ThinVec<_> = self
            .get_tree()
            .get(id)
            .unwrap()
            .children()
            .map(|n| n.id())
            .collect();
        for child in children {
            let child = self.copy_body(child, paths, call)?;
            self.get_tree_mut().append_detached(copy, child);
        }
        Ok(copy)
    }
}
