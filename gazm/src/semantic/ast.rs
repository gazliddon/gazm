#![forbid(unused_imports)]
mod functions;
use grl_eval::GetPriority;
use grl_sources::Position;
use std::collections::{HashMap, VecDeque};
use thin_vec::{thin_vec, ThinVec};

use super::{EvalError, EvalErrorEnum};

use crate::{
    assembler::{Assembler, ScopeTracker},
    astformat::as_string,
    debug_mess,
    error::{AstError, Diagnostic, GResult, GazmErrorKind},
    frontend::{AstNodeKind, LabelDefinition, Node, TokenizeResult},
    gazmsymbols::{
        ScopedName, SymbolError, SymbolScopeId, SymbolTree, SymbolTreeReader, SymbolTreeWriter,
    },
    interesting_mess,
    messages::*,
};

use grl_symbols::prelude::{ScopeNav, ScopeNavTrait};

pub type AstTree<T = ItemWithPos> = crate::frontend::IndexedTree<T>;
pub type AstNodeRef<'a, T = ItemWithPos> = crate::frontend::NodeRef<'a, T>;
pub type AstNodeId = crate::frontend::NodeId;

fn similar_names<'a, I>(name: &str, candidates: I) -> Vec<String>
where
    I: IntoIterator<Item = &'a str>,
{
    let needle = name.to_ascii_lowercase();
    let mut matches: Vec<(usize, &str)> = candidates
        .into_iter()
        .filter_map(|candidate| {
            let distance = edit_distance(&needle, &candidate.to_ascii_lowercase());
            let limit = 2.max(needle.len() / 3);
            (distance <= limit).then_some((distance, candidate))
        })
        .collect();
    matches.sort_by_key(|(distance, candidate)| (*distance, candidate.to_ascii_lowercase()));
    matches
        .into_iter()
        .take(3)
        .map(|(_, candidate)| candidate.to_owned())
        .collect()
}

fn edit_distance(left: &str, right: &str) -> usize {
    let mut row: Vec<usize> = (0..=right.chars().count()).collect();
    for (i, left_char) in left.chars().enumerate() {
        let mut next = vec![i + 1];
        for (j, right_char) in right.chars().enumerate() {
            let substitution = row[j] + usize::from(left_char != right_char);
            next.push((next[j] + 1).min(row[j + 1] + 1).min(substitution));
        }
        row = next;
    }
    row[right.chars().count()]
}

#[derive(Debug, PartialEq, Clone)]

pub struct ItemWithPos {
    pub item: AstNodeKind,
    pub pos: Position,
}

impl ItemWithPos {
    pub fn new(n: &Node) -> Self {
        Self {
            item: n.item.clone(),
            pos: n.ctx,
        }
    }
}

/// Ast
#[derive(Debug, Clone)]
pub struct Ast<T = ItemWithPos> {
    pub tree: AstTree<T>,
}

impl std::fmt::Display for Ast {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let txt = as_string(self.tree.root());
        write!(f, "{txt}")
    }
}

impl Ast {
    pub fn from_node(node: &Node) -> Self {
        Self {
            tree: node.indexed(ItemWithPos::new),
        }
    }

    fn index_file(&mut self, file: &Node, root: AstNodeId, pending: &mut VecDeque<AstNodeId>) {
        file.index_children(&mut self.tree, root, ItemWithPos::new, &mut |child, id| {
            if matches!(child.item, AstNodeKind::Include(_)) {
                pending.push_back(id);
            }
        });
    }

    // Index a whole file before any nested files. rename_locals relies on
    // contiguous file contents in insertion order. Tree links retain source order.
    fn resolve_includes(
        &mut self,
        ctx: &mut Assembler,
        mut pending: VecDeque<AstNodeId>,
    ) -> GResult<()> {
        while let Some(id) = pending.pop_front() {
            let site = self.tree.get(id).unwrap();
            let AstNodeKind::Include(path) = &site.value().item else {
                unreachable!()
            };
            let resolved;
            let path = match ctx.token_store.include_paths.get(path) {
                Some(full) => full,
                None => {
                    resolved = ctx.get_full_path(path)?;
                    &resolved
                }
            };
            let tokens = ctx.get_tokens_from_full_path(path).ok_or_else(|| {
                ctx.make_user_error(format!("Missing include {}", path.display()), site, true)
            })?;
            let file = &tokens.request.source_file;
            let mut ancestor = site.parent();
            while let Some(node) = ancestor {
                if matches!(&node.value().item, AstNodeKind::TokenizedFile(name,_) if name==&file.file)
                {
                    return Err(ctx
                        .make_user_error(
                            format!("Circular include of {}", path.display()),
                            site,
                            true,
                        )
                        .with_explanation(crate::help::ErrCode::CircularInclude)
                        .into());
                }
                ancestor = node.parent();
            }

            let root = self.tree.attach_file(&tokens.tree);
            pending.extend(tokens.includes.iter().map(|id| id.in_instance(root)));
            if let Some(facts) = &mut ctx.asm_out.source_facts {
                if let Some(site) = self.tree.get(id) {
                    facts.attach(root, site);
                }
            }
            self.replace_node(id, root);
        }
        Ok(())
    }

    pub fn create_ast_node(&mut self, node: &Node) -> AstNodeId {
        node.index_subtree(&mut self.tree, ItemWithPos::new)
    }

    pub fn create_orphan(&mut self, item: AstNodeKind, pos: Position) -> AstNodeId {
        self.as_mut().orphan(ItemWithPos { item, pos })
    }

    fn set_item(&mut self, id: AstNodeId, item: AstNodeKind) {
        let pos = self.tree.value(id).pos;
        self.tree.set_value(id, ItemWithPos { item, pos });
    }

    pub fn alter_node<F>(&mut self, node_id: AstNodeId, f: F)
    where
        F: Fn(&mut ItemWithPos),
    {
        f(self.tree.value_mut(node_id))
    }
}

impl<T> Ast<T> {
    pub fn new(tree: AstTree<T>) -> Self {
        Self { tree }
    }

    pub fn get_children_ids(&self, id: AstNodeId) -> ThinVec<AstNodeId> {
        self.as_ref()
            .get(id)
            .unwrap()
            .children()
            .map(|child| child.id())
            .collect()
    }

    pub fn replace_node(&mut self, old_node_id: AstNodeId, new_node_id: AstNodeId) {
        self.tree.replace(old_node_id, new_node_id, false);
    }

    pub fn replace_node_take_children(&mut self, old_node_id: AstNodeId, new_node_id: AstNodeId) {
        self.tree.replace(old_node_id, new_node_id, true);
    }

    pub fn detach_nodes_filter<I, F>(&mut self, i: I, f: F) -> ThinVec<AstNodeId>
    where
        I: Iterator<Item = AstNodeId>,
        F: Fn(AstNodeRef<'_, T>) -> bool,
    {
        i.filter(|id| {
            let node = self.as_ref().get(*id).unwrap();
            if f(node) {
                self.as_mut().detach(*id);
                true
            } else {
                false
            }
        })
        .collect()
    }

    /// Iterate over the root node and all descendants in depth-first order.
    ///
    /// Use a cursor for value edits and snapshot IDs for structural edits.
    pub fn descendants(&self) -> impl Iterator<Item = AstNodeRef<'_, T>> {
        self.tree.root().descendants()
    }

    /// Collect node IDs in depth-first order for passes that need to mutate
    /// or detach nodes while iterating.
    pub fn descendant_ids(&self) -> ThinVec<AstNodeId> {
        self.descendants().map(|node| node.id()).collect()
    }

    /// Find the first node whose value matches `predicate`.
    pub fn find_node<F>(&self, mut predicate: F) -> Option<AstNodeRef<'_, T>>
    where
        F: FnMut(&T) -> bool,
    {
        self.descendants().find(|node| predicate(node.value()))
    }
}

impl<T> AsRef<AstTree<T>> for Ast<T> {
    fn as_ref(&self) -> &AstTree<T> {
        &self.tree
    }
}
impl<T> AsMut<AstTree<T>> for Ast<T> {
    fn as_mut(&mut self) -> &mut AstTree<T> {
        &mut self.tree
    }
}

/// Sparse work lists in source order. Macro bodies are still attached when
/// scopes are created, but must be excluded from top-level symbol processing.
#[derive(Default)]
struct Definitions {
    functions: Vec<(AstNodeId, Option<AstNodeId>)>,
    scopes: Vec<AstNodeId>,
    macros: Vec<AstNodeId>,
    has_locals: bool,
    local_sites: Vec<AstNodeId>,
    work: SymbolWork,
}

#[derive(Default)]
struct SymbolWork {
    macro_sites: Vec<(usize, AstNodeId)>,
    structs: Vec<AstNodeId>,
    assignments: Vec<AstNodeId>,
    imports: Vec<AstNodeId>,
    labels: Vec<AstNodeId>,
}

impl SymbolWork {
    // Before lowering, locals and scopes still have their textual forms.
    #[inline]
    fn record(&mut self, node: AstNodeRef, ordinal: usize) {
        match &node.value().item {
            AstNodeKind::Scope(_) | AstNodeKind::ScopeId(_) => {
                self.macro_sites.push((ordinal, node.id()));
                self.assignments.push(node.id());
                self.imports.push(node.id());
                self.labels.push(node.id());
            }
            AstNodeKind::LocalAssignment(_)
            | AstNodeKind::LocalAssignmentFromPc(_)
            | AstNodeKind::Assignment(_)
            | AstNodeKind::AssignmentFromPc(_) => {
                self.assignments.push(node.id());
            }
            // Loop variables become visible at the loop, so replay
            // their declarations in order with the references.
            AstNodeKind::Repeat { index: Some(_) } | AstNodeKind::For { .. } => {
                self.labels.push(node.id());
            }
            AstNodeKind::LocalLabel(_) | AstNodeKind::Label(_) => {
                // Imports are resolved separately. sizeof takes a
                // struct name that must stay textual for evaluation.
                match node.parent().map(|parent| &parent.value().item) {
                    Some(AstNodeKind::Import) => {}
                    Some(AstNodeKind::Call(name)) if name == "sizeof" => {}
                    _ => self.labels.push(node.id()),
                }
            }
            AstNodeKind::MacroCall(_) => self.macro_sites.push((ordinal, node.id())),
            AstNodeKind::Import => self.imports.push(node.id()),
            AstNodeKind::StructDef(_) => self.structs.push(node.id()),

            _ => {}
        }
    }
}

/// AstCtx
/// Does semantic analysis and ast lowering
pub struct AstCtx<'a> {
    pub ast_tree: Ast,
    pub macro_defs: ThinVec<AstNodeId>,
    pub ctx: &'a mut Assembler,
    pub docs: HashMap<AstNodeId, String>,
}

/// Snapshot IDs in depth-first order before structural edits.
pub fn iter_ids_recursive(node: AstNodeRef<'_>) -> impl Iterator<Item = AstNodeId> {
    let ids: ThinVec<_> = node.descendants().map(|node| node.id()).collect();
    ids.into_iter()
}

pub fn iter_refs_recursive<'a>(node: AstNodeRef<'a>) -> impl Iterator<Item = AstNodeRef<'a>> + 'a {
    node.descendants()
}

#[allow(dead_code)]
fn iter_values_recursive(node: AstNodeRef<'_>) -> impl Iterator<Item = (AstNodeId, &ItemWithPos)> {
    node.descendants().map(|node| (node.id(), node.value()))
}

impl<'a> AstCtx<'a> {
    pub fn new(mut tree: Ast, ctx: &'a mut Assembler) -> GResult<Self> {
        let pending = tree
            .descendants()
            .filter(|node| matches!(node.value().item, AstNodeKind::Include(_)))
            .map(|node| node.id())
            .collect();
        tree.resolve_includes(ctx, pending)?;
        Self::process_tree(tree, ctx)
    }

    pub(crate) fn from_file(ctx: &'a mut Assembler, file: &std::path::Path) -> GResult<Self> {
        let tree = status("AST conversion", |_| {
            let tokens: &TokenizeResult = ctx
                .get_tokens_from_full_path(file)
                .expect("project file was tokenized");
            let mut tree = Ast::new(AstTree::from_file(
                &tokens.tree,
                ctx.token_store.project_nodes,
            ));
            let pending = tokens.includes.iter().copied().collect();
            tree.resolve_includes(ctx, pending)?;
            Ok::<_, GazmErrorKind>(tree)
        })?;
        Self::process_tree(tree, ctx)
    }

    pub fn from_nodes(ctx: &'a mut Assembler, node: &Node) -> GResult<Self> {
        status("AST conversion", |_| {
            let mut tree = Ast::new(AstTree::new(ItemWithPos::new(node)));
            let root = tree.tree.root().id();
            let mut pending = VecDeque::new();
            tree.index_file(node, root, &mut pending);
            tree.resolve_includes(ctx, pending)?;
            Ok::<_, GazmErrorKind>(tree)
        })
        .and_then(|tree| Self::process_tree(tree, ctx))
    }

    fn process_tree(tree: Ast, ctx: &'a mut Assembler) -> GResult<Self> {
        let mut ret = Self::base(tree, ctx);
        ret.process()?;
        Ok(ret)
    }

    fn process(&mut self) -> GResult<()> {
        status("Semantic analysis", |_| {
            let defs = crate::messages::phase("collect_definitions", || self.collect_definitions());
            crate::messages::phase("create_scopes", || self.create_scopes(&defs.scopes))?;
            if !defs.functions.is_empty() {
                self.bind_functions(&defs.functions)?;
            }
            // Estimate the slots needed for resolved symbols and macro calls.
            // Local renaming reuses the same slots during scoping.
            self.ast_tree.tree.reserve_replacements(
                defs.work.assignments.len() + defs.work.labels.len() + defs.work.macro_sites.len(),
            );
            if defs.has_locals {
                crate::messages::phase("rename_locals", || self.rename_locals(defs.local_sites));
            }
            let work = defs.work;
            crate::messages::phase("process_macros_definitions", || {
                self.process_macros_definitions(&defs.macros, &work.macro_sites)
            })?;
            crate::messages::phase("generate_struct_symbols", || {
                self.generate_struct_symbols(&work.structs)
            })?;
            crate::messages::phase("scope_assignments", || {
                if defs.scopes.is_empty() && !work.assignments.is_empty() {
                    let symbols = self.ctx.get_symbols_mut();
                    // With no scope changes the entire work list belongs to root.
                    symbols
                        .reserve_symbols(symbols.get_root_scope_id(), work.assignments.len())
                        .map_err(|err| {
                            crate::error::InternalCompilerError::symbol(
                                "reserving root symbols",
                                err,
                            )
                        })?;
                }
                self.scope_assignments(&work.assignments)?;
                Ok::<(), GazmErrorKind>(())
            })?;
            crate::messages::phase("process_imports", || self.process_imports(&work.imports))?;
            crate::messages::phase("scope_labels", || self.scope_labels(&work.labels))?;
            crate::messages::phase("evaluate_assignments", || {
                self.evaluate_assignments(&work.assignments)
            })?;

            if self.ctx.asm_out.errors.has_errors() {
                return Err(GazmErrorKind::Diagnostics(self.ctx.asm_out.errors.clone()));
            }

            Ok(())
        })
    }

    pub fn get_tree(&self) -> &AstTree {
        self.ast_tree.as_ref()
    }

    pub fn get_tree_mut(&mut self) -> &mut AstTree {
        self.ast_tree.as_mut()
    }

    /// Bring all of the imports needed into the correct namespaces
    fn process_imports(&mut self, ids: &[AstNodeId]) -> Result<(), Diagnostic> {
        use AstNodeKind::*;

        info("Processing imports", |_| {
            interesting_mess!("Import labels");

            let mut scopes = self.get_root_scope_tracker();

            for &node_id in ids {
                let node = self.get_tree().get(node_id).unwrap();

                match &node.value().item {
                    ScopeId(scope_id) => scopes.set_scope(*scope_id),

                    Import => {
                        let ids: Vec<_> = node.children().map(|n| n.id()).collect();

                        self.scope_labels_in(&ids, scopes.clone())?;

                        for child_id in ids {
                            let item = self
                                .get_tree()
                                .get(child_id)
                                .expect("Internal error")
                                .value()
                                .item
                                .clone();

                            if let Label(LabelDefinition::Scoped(symbol_id)) = item {
                                if let Ok(sym_info) =
                                    self.ctx.get_symbols().get_symbol_info_from_id(symbol_id)
                                {
                                    let name = sym_info.name().to_owned();
                                    let _ = self.ctx.get_symbols_mut().add_reference_symbol(
                                        &name,
                                        scopes.scope(),
                                        symbol_id,
                                    );
                                }
                            }
                        }
                    }

                    _ => (),
                }
            }

            Ok(())
        })
    }

    fn collect_definitions(&mut self) -> Definitions {
        let mut defs = Definitions::default();
        let mut docs = ThinVec::new();
        let tree = &self.ast_tree.tree;
        let cursor = tree.root().cursor();
        let mut attached = true;
        let mut resume = None;
        let mut ordinal = 0;
        for node in self.ast_tree.descendants() {
            if resume == Some(node.id()) {
                attached = true;
            }
            match &node.value().item {
                AstNodeKind::Doc(text) => {
                    if let Some(parent) = node.parent() {
                        self.docs.insert(parent.id(), text.clone());
                        docs.push(node.id());
                        continue;
                    }
                }
                AstNodeKind::Scope(_) => defs.scopes.push(node.id()),
                AstNodeKind::Function(..) | AstNodeKind::FileSize(_) => defs
                    .functions
                    .push((node.id(), defs.scopes.last().copied())),
                AstNodeKind::Call(name)
                    if name != "sizeof" && gazm_ir::Builtin::lookup(name).is_none() =>
                {
                    defs.functions
                        .push((node.id(), defs.scopes.last().copied()))
                }
                AstNodeKind::MacroDef(..) => {
                    defs.macros.push(node.id());
                    // Still collect scopes, docs and locals inside macro bodies.
                    // Only the outermost detached subtree sets the resume point.
                    if attached {
                        resume = cursor.after_subtree(tree, node.id());
                        attached = false;
                    }
                }
                AstNodeKind::AssignmentFromPc(LabelDefinition::Text(_))
                | AstNodeKind::TokenizedFile(..) => defs.local_sites.push(node.id()),
                AstNodeKind::LocalAssignment(_)
                | AstNodeKind::LocalAssignmentFromPc(_)
                | AstNodeKind::LocalLabel(_) => {
                    defs.has_locals = true;
                    defs.local_sites.push(node.id());
                }
                _ => {}
            }
            if attached {
                // Preserve the preorder number used in macro scope names after detachment.
                defs.work.record(node, ordinal);
                ordinal += 1;
                // Macro scope names must be independent of operand compaction.
                if let AstNodeKind::FileOp { folded, .. } = node.value().item {
                    ordinal += folded as usize;
                }
            }
        }
        for id in docs {
            self.get_tree_mut().detach(id);
        }
        defs
    }

    fn base(tree: Ast, ctx: &'a mut Assembler) -> Self {
        Self {
            ast_tree: tree,
            ctx,
            macro_defs: thin_vec![],
            docs: Default::default(),
        }
    }

    fn process_macros_definitions(
        &mut self,
        detached: &[AstNodeId],
        sites: &[(usize, AstNodeId)],
    ) -> Result<(), Diagnostic> {
        info("Processing macro definitions", |_| {
            // TODO: should be written in a way that can detect
            // redefinitions of a macro
            use AstNodeKind::{MacroCall, MacroCallProcessed, ScopeId};

            // Detach all of the MacroDef nodes
            for &id in detached {
                if let Some(facts) = &mut self.ctx.asm_out.source_facts {
                    if let Some(node) = self.ast_tree.tree.get(id) {
                        facts.inherit(id, node);
                    }
                }
                self.get_tree_mut().detach(id);
            }

            struct MacroInfo {
                id: AstNodeId,
                params: ThinVec<String>,
                has_paths: bool,
                loop_indexes: ThinVec<String>,
            }

            // A definition can have many callers. Discover its loop bindings
            // once, after nested macro definitions have been detached.
            let mut mdefs = HashMap::with_capacity(detached.len());
            for &id in detached {
                let body = self.ast_tree.tree.get(id).unwrap();
                let AstNodeKind::MacroDef(name, params) = &body.value().item else {
                    continue;
                };
                let loop_indexes = body
                    .descendants()
                    .filter_map(|node| match &node.value().item {
                        AstNodeKind::Repeat { index: Some(name) }
                        | AstNodeKind::For { index: name } => Some(name.clone()),
                        _ => None,
                    })
                    .collect();
                mdefs.insert(
                    name.clone(),
                    MacroInfo {
                        has_paths: body.descendants().any(|node| {
                            matches!(
                                node.value().item,
                                AstNodeKind::BinaryParameter(_) | AstNodeKind::FileSizeParameter(_)
                            )
                        }),
                        id,
                        params: params.clone(),
                        loop_indexes,
                    },
                );
            }

            let mut mcalls = vec![];
            let mut scopes = self.get_root_scope_tracker();

            for &(i, id) in sites {
                let val = self.ast_tree.tree.value(id);
                match &val.item {
                    ScopeId(scope_id) => scopes.set_scope(*scope_id),
                    MacroCall(name) => {
                        let syms = self.ctx.get_symbols_mut();
                        // Create a unique name for this macro application scope
                        let caller_scope_name = format!("%MACRO%_{name}_{i}");

                        // Create the scope
                        let macro_caller_scope_id = syms
                            .create_or_get_scope_for_parent(&caller_scope_name, scopes.scope())
                            .map_err(|error| self.sym_to_user_error(error, id))?;

                        if let Some(definition) = mdefs.get(name) {
                            mcalls.push((definition, macro_caller_scope_id, id, val.pos));
                        } else {
                            let suggestions = similar_names(name, mdefs.keys().map(String::as_str));
                            let message = if suggestions.is_empty() {
                                format!("Can't find macro '{name}'")
                            } else {
                                format!(
                                    "Can't find macro '{name}'. Did you mean {}?",
                                    suggestions
                                        .into_iter()
                                        .map(|suggestion| format!("'{suggestion}'"))
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                )
                            };
                            let diag = self.node_error(message, id, false);
                            if self.ctx.asm_out.errors.push(diag) {
                                return Ok(());
                            }
                        }
                    }
                    _ => (),
                }
            }

            // Create new nodes to replace the current macro call nodes
            for (definition, scope_id, caller_node_id, pos) in mcalls {
                let caller_scope = ScopeTracker::new(scope_id);
                let specialized;
                let (macro_id, params) = if definition.has_paths
                    || self
                        .get_tree()
                        .get(caller_node_id)
                        .unwrap()
                        .children()
                        .any(|n| matches!(n.value().item, AstNodeKind::PathArgument(_)))
                {
                    specialized =
                        self.specialize_paths(definition.id, caller_node_id, &definition.params)?;
                    (specialized.0, specialized.1.as_slice())
                } else {
                    (definition.id, definition.params.as_slice())
                };
                let params_vec_of_id: Result<ThinVec<_>, _> = params
                    .iter()
                    .map(|p| self.create_symbol(p, caller_node_id, &caller_scope))
                    .collect();

                // Loop variables (repeat index, for index) are created in
                // the caller scope too, exactly like macro params, so body
                // references resolve by name at eval time. The sizer then
                // sets the value per iteration.
                for name in &definition.loop_indexes {
                    let _ = self.create_symbol(name, caller_node_id, &caller_scope);
                }

                let item = MacroCallProcessed {
                    macro_id,
                    scope_id,
                    params_vec_of_id: params_vec_of_id?,
                };

                let replacement_id = self.ast_tree.create_orphan(item, pos);

                self.ast_tree
                    .replace_node_take_children(caller_node_id, replacement_id);
            }

            self.macro_defs = mdefs.values().map(|definition| definition.id).collect();

            Ok(())
        })
    }

    fn rename_locals(&mut self, mut sites: Vec<AstNodeId>) {
        info("Renaming locals into globals", |_x| {
            use AstNodeKind::*;
            use LabelDefinition::*;

            // A global replaces the preceding global, and a file boundary
            // resets it. Reuse the prefix buffer for /global/local or /local.
            let names = &self.ctx.token_store.names;
            let mut prefix = String::new();
            // Includes are visited inline, but each file owns a contiguous
            // range of IDs. Restore file order so a child file cannot change
            // the parent's prefix when the parent resumes after an include.
            sites.sort_unstable();
            for &id in &sites {
                let v = self.ast_tree.tree.value(id);
                let mut qualify = |label: &LabelDefinition| {
                    label.map_string(|name| {
                        let len = prefix.len();
                        prefix.push('/');
                        prefix.push_str(name);
                        let qualified = names.intern(&prefix);
                        prefix.truncate(len);
                        qualified
                    })
                };
                let replacement = match &v.item {
                    AssignmentFromPc(Text(name)) => {
                        prefix.clear();
                        prefix.push('/');
                        prefix.push_str(name);
                        continue;
                    }
                    LocalAssignmentFromPc(label) => AssignmentFromPc(qualify(label)),
                    LocalAssignment(label) => Assignment(qualify(label)),
                    LocalLabel(label) => Label(qualify(label)),
                    TokenizedFile(..) => {
                        prefix.clear();
                        continue;
                    }
                    _ => continue,
                };
                self.ast_tree.set_item(id, replacement);
            }
        });
    }

    fn convert_error(&self, e: AstError) -> Diagnostic {
        self.ctx.ast_error(self.get_tree(), e)
    }

    fn node_error<S>(&self, msg: S, id: AstNodeId, is_failure: bool) -> Diagnostic
    where
        S: Into<String>,
    {
        match self.get_tree().get(id) {
            Some(node) => self.ctx.make_user_error(msg, node, is_failure),
            None => Diagnostic::without_position(msg, is_failure),
        }
    }

    fn eval_node(&self, id: AstNodeId, current_scope_id: u64) -> Result<i64, Diagnostic> {
        use super::gazmeval::eval;
        let node = self.get_tree().get(id).unwrap();
        let item = &node.value().item;
        let err = |m| self.node_error(m, id, true);

        if let AstNodeKind::PostFixExpr = item {
            let reader = self.ctx.asm_out.symbols.get_reader(current_scope_id);
            let struct_sizes = &self.ctx.asm_out.struct_sizes;
            eval(&reader, struct_sizes, node).map_err(|e| self.convert_error(e.into()))
        } else {
            Err(err(&format!(
                "Incorrect item type for evalulation : {item:?}"
            )))
        }
    }

    fn eval_node_child(&self, id: AstNodeId, current_scope_id: u64) -> Result<i64, Diagnostic> {
        let err = |m| self.node_error(m, id, true);
        let node = self.get_tree().get(id).unwrap();
        let first_child = node
            .first_child()
            .ok_or_else(|| err("Can't find a child node"))?;

        self.eval_node(first_child.id(), current_scope_id)
    }

    fn get_root_scope_tracker(&self) -> ScopeTracker {
        ScopeTracker::new(self.ctx.asm_out.symbols.get_root_scope_id())
    }

    fn generate_struct_symbols(&mut self, ids: &[AstNodeId]) -> Result<(), Diagnostic> {
        let scopes = self.get_root_scope_tracker();

        info("Generating symbols for struct definitions", |_| {
            use AstNodeKind::*;

            for &id in ids {
                let item = &self.get_tree().get(id).unwrap().value().item;

                if let StructDef(name) = item {
                    let name = name.clone();
                    let mut current = 0;
                    interesting_mess!("Generating symbols for {name}");

                    // Create a named scope for the struct so fields resolve
                    // as `StructName::field` — the same scope machinery as
                    // `scope` directives and `::` imports.
                    let struct_scope_id = self
                        .get_writer(&scopes)
                        .create_or_set_scope(name.as_str())
                        .map_err(|error| self.sym_to_user_error(error, id))?;
                    let struct_scopes = ScopeTracker::new(struct_scope_id);

                    let children_ids = self.ast_tree.get_children_ids(id);

                    for c_id in children_ids {
                        let i = self.get_tree().get(c_id).unwrap().value().item.clone();

                        if let StructEntry(entry_name) = &i {
                            debug_mess!("Generating struct entry: {name} {entry_name}");
                            let value = match self.eval_node_child(c_id, scopes.scope()) {
                                Ok(v) => v,
                                Err(diag) => {
                                    if self.ctx.asm_out.errors.push(diag) {
                                        return Ok(());
                                    }
                                    0
                                }
                            };

                            // Scoped form: `StructName::field` (the new
                            // syntax). `size` is also a scoped member.
                            match self.create_and_set_symbol(
                                current,
                                entry_name,
                                c_id,
                                &struct_scopes,
                            ) {
                                Ok(_) => {
                                    debug_mess!("Struct: Set {name}::{entry_name} to {current}")
                                }
                                Err(diag) => {
                                    if self.ctx.asm_out.errors.push(diag) {
                                        return Ok(());
                                    }
                                }
                            }
                            current += value;
                        }
                    }

                    // No auto-created `Name::size` symbol: the total size
                    // lives in the struct-size registry and is read by
                    // `sizeof(Name)`.
                    self.ctx
                        .asm_out
                        .struct_sizes
                        .insert(struct_scope_id, current as usize);
                }
            }

            Ok(())
        })
    }

    /// Traverse all nodes and create scopes from Scope(name)
    /// and change node from Scope(name) -> ScopeId(scope_id)
    fn create_scopes(&mut self, ids: &[AstNodeId]) -> Result<(), Diagnostic> {
        use AstNodeKind::*;

        let scopes = self.get_root_scope_tracker();

        for &node_id in ids {
            let item = &self.ast_tree.as_ref().get(node_id).unwrap().value().item;

            if let Scope(scope) = item {
                let id = if scope == "root" || scope.is_empty() {
                    self.ctx.asm_out.symbols.get_root_scope_id()
                } else {
                    self.ctx
                        .get_symbols_mut()
                        .get_writer(scopes.scope())
                        .create_or_set_scope(scope.as_str())
                        .map_err(|error| self.sym_to_user_error(error, node_id))?
                };
                self.ast_tree
                    .alter_node(node_id, |ipos| ipos.item = ScopeId(id));
            }
        }

        Ok(())
    }

    fn get_writer(&mut self, scopes: &ScopeTracker) -> SymbolTreeWriter<'_> {
        self.ctx.get_symbols_mut().get_writer(scopes.scope())
    }

    fn get_reader(&self, scopes: &ScopeTracker) -> SymbolTreeReader<'_> {
        self.ctx.asm_out.symbols.get_reader(scopes.scope())
    }

    /// Resolve a `a::b` scoped name: scope path, chain-first.
    fn resolve_scoped_text(
        &self,
        name: &str,
        current_scope_id: u64,
        node_id: AstNodeId,
    ) -> Result<SymbolScopeId, Diagnostic> {
        let symbols = self.ctx.get_symbols();
        let scoped = ScopedName::parse(name, symbols.syntax());
        let parts = scoped.path();
        let root = symbols.get_root_scope_id();

        // Locate the first path segment: anchored at root for absolute
        // names, otherwise chain-first with a top-level fallback. Note the
        // crate's `get_sub_scope_id` treats the last segment as a symbol,
        // so a single-segment lookup would be a no-op — use the navigator's
        // child-scope lookup instead.
        let current = if parts.is_empty() {
            // An absolute name such as `::label` has no child scope.
            Some(root)
        } else if scoped.is_abs() {
            find_child_scope(symbols, root, parts[0])
        } else {
            find_visible_scope(symbols, current_scope_id, parts[0])
        };

        let Some(mut current) = current else {
            return Err(self
                .node_error(format!("Scope not found: {name}"), node_id, false)
                .with_explanation(crate::help::ErrCode::ScopeNotFound));
        };

        for part in parts.iter().skip(1) {
            match find_child_scope(symbols, current, part) {
                Some(next) => current = next,
                None => {
                    return Err(self
                        .node_error(format!("Scope not found: {name}"), node_id, false)
                        .with_explanation(crate::help::ErrCode::ScopeNotFound))
                }
            }
        }

        symbols
            .get_symbol_info(scoped.symbol(), current)
            .map(|si| si.symbol_id)
            .map_err(|_| {
                self.node_error(format!("Symbol not found: {name}"), node_id, false)
                    .with_explanation(crate::help::ErrCode::SymbolNotFound)
            })
    }

    /// Resolve a bare name as a symbol: chain first, then top-level.
    fn resolve_symbol_text(
        &self,
        name: &str,
        scopes: &ScopeTracker,
        node_id: AstNodeId,
    ) -> Result<SymbolScopeId, Diagnostic> {
        // Chain first: current scope and its ancestors.
        if let Ok(id) =
            self.ctx
                .get_symbols()
                .resolve_label(name, scopes.scope(), Default::default())
        {
            return Ok(id);
        }

        // Top-level fallback: symbols whose scope is a root child.
        let symbols = self.ctx.get_symbols();
        let root = symbols.get_root_scope_id();
        let mut matches = symbols.top_level_definitions(name);
        match (matches.next(), matches.next()) {
            (None, _) => {
                let msg = match self.scope_name_hint(name, scopes, root) {
                    Some(scope) => format!(
                        "Symbol not found: {name} — did you mean the scope `{scope}`? \
                         Use `{scope}::...` to reference its members."
                    ),
                    None => format!("Symbol not found: {name}"),
                };
                Err(self
                    .node_error(msg, node_id, false)
                    .with_explanation(crate::help::ErrCode::SymbolNotFound))
            }
            (Some((id, _)), None) => Ok(id),
            (Some(first), Some(second)) => {
                let list: Vec<_> = [first, second]
                    .into_iter()
                    .chain(matches)
                    .map(|(_, scope)| format!("`{scope}`"))
                    .collect();
                Err(self
                    .node_error(
                        format!(
                            "Ambiguous symbol {name}: defined in top-level scopes {}. \
                         Use `scope::name` to disambiguate.",
                            list.join(", ")
                        ),
                        node_id,
                        false,
                    )
                    .with_explanation(crate::help::ErrCode::AmbiguousSymbol))
            }
        }
    }

    /// If a scope of this name is visible (on the chain, or a top-level
    /// scope), return it for a "did you mean a scope?" hint.
    fn scope_name_hint(&self, name: &str, scopes: &ScopeTracker, root: u64) -> Option<String> {
        let mut scope = Some(scopes.scope());
        while let Some(s) = scope {
            let info = self.ctx.get_symbols().get_scope_info_from_id(s)?;
            if info.name == name {
                return Some(info.name);
            }
            scope = info.parent_id;
        }

        find_child_scope(self.ctx.get_symbols(), root, name).map(|_| name.to_owned())
    }

    fn scope_labels_in(
        &mut self,
        ids: &[AstNodeId],
        mut scopes: ScopeTracker,
    ) -> Result<(), Diagnostic> {
        use AstNodeKind::*;

        for &node_id in ids {
            let value = self.get_tree().value(node_id);
            match &value.item {
                ScopeId(scope_id) => scopes.set_scope(*scope_id),

                // A loop variable (repeat/for index) is a per-scope
                // temporary: several loops in one scope may reuse the same
                // index name (`repeat 4, i` twice), so create-or-reuse
                // rather than failing on a second definition. The sizer
                // rebinds the symbol's value per iteration from the plan's
                // bindings.
                Repeat { index: Some(name) } | For { index: name } => {
                    let name = name.clone();
                    if let Err(diag) = self.create_symbol(&name, node_id, &scopes) {
                        if self.get_reader(&scopes).get_symbol_info(&name).is_err()
                            && self.ctx.asm_out.errors.push(diag)
                        {
                            return Ok(());
                        }
                    }
                }

                Label(label) => {
                    // The parser already distinguishes paths from bare names.
                    let result = match label {
                        LabelDefinition::Text(name) => {
                            self.resolve_symbol_text(name, &scopes, node_id)
                        }
                        LabelDefinition::TextScoped(path) => {
                            self.resolve_scoped_text(path, scopes.scope(), node_id)
                        }
                        LabelDefinition::Scoped(_) => continue,
                    };
                    match result {
                        Ok(symbol_id) => {
                            self.ast_tree.set_item(node_id, Label(symbol_id.into()));
                        }
                        Err(diag) => {
                            if self.ctx.asm_out.errors.push(diag) {
                                return Ok(());
                            }
                        }
                    }
                }

                _ => (),
            }
        }
        Ok(())
    }

    fn scope_labels(&mut self, ids: &[AstNodeId]) -> Result<(), Diagnostic> {
        info("Scoping labels", |_| {
            let scopes = self.get_root_scope_tracker();

            interesting_mess!("Scoping AST labels");
            self.scope_labels_in(ids, scopes)?;

            use AstNodeKind::*;

            interesting_mess!("Scoping macro labels");

            for mac_nodes in self.macro_defs.clone().into_iter() {
                let mut cursor = self.get_tree().get(mac_nodes).unwrap().cursor();
                while let Some(node_id) = cursor.next(self.get_tree()) {
                    let value = self.get_tree().get(node_id).unwrap().value();

                    if let Label(LabelDefinition::TextScoped(name)) = &value.item {
                        // Macro bodies are detached from the tree; resolve
                        // from root (top-level scopes are the fallback).
                        let root = self.ctx.get_symbols().get_root_scope_id();
                        match self.resolve_scoped_text(name, root, node_id) {
                            Ok(symbol_id) => {
                                self.ast_tree.set_item(node_id, Label(symbol_id.into()));
                            }
                            Err(diag) => {
                                if self.ctx.asm_out.errors.push(diag) {
                                    return Ok(());
                                }
                            }
                        }
                    }
                }
            }
            Ok(())
        })
    }

    /// Traverse through all assignments and reserve a label for them at the correct scope
    fn scope_assignments(&mut self, ids: &[AstNodeId]) -> Result<(), Diagnostic> {
        info("Scoping assignments", |_| {
            use AstNodeKind::*;
            let mut scopes = self.get_root_scope_tracker();

            for &node_id in ids {
                let value = self.ast_tree.as_ref().get(node_id).unwrap().value();
                match &value.item {
                    ScopeId(scope_id) => scopes.set_scope(*scope_id),

                    AssignmentFromPc(LabelDefinition::Text(name))
                    | Assignment(LabelDefinition::Text(name)) => {
                        let from_pc = matches!(value.item, AssignmentFromPc(_));
                        debug_mess!(
                            "Assignment{}: {name}",
                            if from_pc { " from PC" } else { "" }
                        );
                        let result = self
                            .ctx
                            .get_symbols_mut()
                            .get_writer(scopes.scope())
                            .create_shared_symbol(name.clone());
                        match result {
                            Ok(sym_id) => {
                                let item = if from_pc {
                                    AssignmentFromPc(sym_id.into())
                                } else {
                                    Assignment(sym_id.into())
                                };
                                self.ast_tree.set_item(node_id, item);
                            }
                            Err(error) => {
                                let diag = self.sym_to_user_error(error, node_id);
                                if self.ctx.asm_out.errors.push(diag) {
                                    return Ok(());
                                }
                            }
                        }
                    }
                    _ => (),
                }
            }

            Ok(())
        })
    }

    fn evaluate_assignments(&mut self, ids: &[AstNodeId]) -> Result<(), Diagnostic> {
        info("Evaluating assignments", |_| {
            use super::gazmeval::eval;
            use AstNodeKind::*;

            let mut scopes = self.get_root_scope_tracker();

            for &node_id in ids {
                match &self.get_tree().get(node_id).unwrap().value().item {
                    ScopeId(scope_id) => scopes.set_scope(*scope_id),

                    Assignment(LabelDefinition::Scoped(label_id)) => {
                        let label_id = *label_id;
                        let expr = self.get_tree().get(node_id).unwrap().first_child().unwrap();
                        let reader = self.ctx.get_symbols().get_reader(scopes.scope());
                        let struct_sizes = &self.ctx.asm_out.struct_sizes;
                        let res = eval(&reader, struct_sizes, expr);

                        match res {
                            Ok(value) => {
                                let _ = self.set_symbol(label_id, node_id, value);
                            }

                            Err(EvalError {
                                source: EvalErrorEnum::CotainsPcReference,
                                ..
                            }) => {
                                self.ast_tree.alter_node(node_id, |ipos| {
                                    ipos.item = AstNodeKind::AssignmentFromPc(label_id.into())
                                });
                            }

                            Err(e) => {
                                let diag = self.convert_error(e.into());
                                if self.ctx.asm_out.errors.push(diag) {
                                    return Ok(());
                                }
                            }
                        }
                    }
                    _ => (),
                }
            }

            Ok(())
        })
    }
}

////////////////////////////////////////////////////////////////////////////////
// Node management stuff
impl<'a> AstCtx<'a> {
    fn set_symbol(
        &mut self,
        symbol_id: SymbolScopeId,
        node_id: AstNodeId,
        val: i64,
    ) -> Result<(), Diagnostic> {
        self.ctx
            .get_symbols_mut()
            .set_symbol_for_id(symbol_id, val)
            .map_err(|e| self.sym_to_user_error(e, node_id))
    }

    pub fn create_symbol(
        &mut self,
        name: &str,
        id: AstNodeId,
        scopes: &ScopeTracker,
    ) -> Result<SymbolScopeId, Diagnostic> {
        let mut writer = self.ctx.get_symbols_mut().get_writer(scopes.scope());
        writer
            .create_symbol(name)
            .map_err(|e| self.sym_to_user_error(e, id))

        // let syms = self.ctx.get_symbols_mut();
        // let sym_id = syms.create_symbol_in_scope(scopes.scope(), name)
        //     .map_err(|e| self.sym_to_user_error(e, id))?;

        // Ok(sym_id)
    }

    pub fn create_and_set_symbol(
        &mut self,
        value: i64,
        name: &str,
        id: AstNodeId,
        scopes: &ScopeTracker,
    ) -> Result<SymbolScopeId, Diagnostic> {
        let symbol_id = self.create_symbol(name, id, scopes)?;
        self.ctx
            .get_symbols_mut()
            .set_symbol_for_id(symbol_id, value)
            .map_err(|e| self.sym_to_user_error(e, id))?;
        Ok(symbol_id)
    }

    fn sym_to_user_error(&self, e: SymbolError, id: AstNodeId) -> Diagnostic {
        let msg = format!("Symbol error {e:?}");
        self.node_error(msg, id, false)
    }
}

////////////////////////////////////////////////////////////////////////////////

pub fn to_priority(i: &AstNodeKind) -> Option<usize> {
    // Single source of truth is `GetPriority for AstNodeKind` in gazmeval;
    // keeping a second table here is how operator tables drift.
    GetPriority::priority(i)
}

/// Find a child scope by name. The symbol crate's `get_sub_scope_id`
/// treats the last path segment as a *symbol*, so it cannot address a bare
/// scope name like `proc` — the crate's navigator `find_child` is the
/// correct primitive for that.
fn find_child_scope(symbols: &SymbolTree, parent: u64, name: &str) -> Option<u64> {
    let mut nav = ScopeNav::new(symbols);
    nav.set_scope(parent);
    nav.find_child(name)
}

/// Find a scope named `name` visible from `start_scope`: chain-first (the
/// scope and its ancestors, each searched for a child of that name),
/// falling back to the top-level (root-child) scopes. Shared by scoped
/// path resolution and `sizeof(Name)`.
pub(crate) fn find_visible_scope(
    symbols: &SymbolTree,
    start_scope: u64,
    name: &str,
) -> Option<u64> {
    let mut nav = ScopeNav::new(symbols);
    nav.set_scope(start_scope);
    loop {
        if let Some(child) = nav.find_child(name) {
            return Some(child);
        }
        // The root is the final ancestor and has already been searched.
        nav.up().ok()?;
    }
}

#[cfg(test)]
mod generic_tests {
    use super::{Ast, AstTree};

    #[test]
    fn ast_container_accepts_arbitrary_node_values() {
        let mut tree = AstTree::<String>::new("root".to_owned());
        tree.append(tree.root().id(), "child".to_owned());
        let ast = Ast::new(tree);

        assert_eq!(ast.descendants().count(), 2);
        assert!(ast.find_node(|value| value == "child").is_some());
    }

    #[test]
    fn local_spellings_are_shared_within_their_global_and_reset_at_file_boundaries() {
        use super::{Assembler, AstCtx, AstNodeKind::*, ItemWithPos, LabelDefinition::Text};
        use std::sync::Arc;

        let item = |item| ItemWithPos {
            item,
            pos: Default::default(),
        };
        let mut tree = AstTree::new(item(AssignmentFromPc(Text("first".into()))));
        let root = tree.root().id();
        let local = || Text("loop".into());
        tree.append(root, item(LocalAssignmentFromPc(local())));
        let include = tree.append(root, item(Include("child.asm".into())));
        tree.append(root, item(LocalLabel(local())));
        tree.append(root, item(AssignmentFromPc(Text("second".into()))));
        tree.append(root, item(LocalLabel(local())));
        tree.append(root, item(TokenizedFile("file.asm".into(), None)));
        tree.append(root, item(LocalLabel(local())));

        // Child files are attached after the parent is indexed, even when
        // the include is between a local definition and its use.
        let child = tree.orphan(item(TokenizedFile("child.asm".into(), None)));
        tree.append(child, item(AssignmentFromPc(Text("child".into()))));
        let child_local = tree.append(child, item(LocalLabel(local())));
        tree.replace(include, child, false);
        let mut asm = Assembler::default();
        let mut ctx = AstCtx::base(Ast::new(tree), &mut asm);
        let defs = ctx.collect_definitions();
        ctx.rename_locals(defs.local_sites);
        assert!(matches!(&ctx.get_tree().value(child_local).item,
            Label(Text(name)) if name.as_ref() == "/child/loop"));
        let labels: Vec<_> = ctx
            .get_tree()
            .root()
            .children()
            .filter_map(|node| match &node.value().item {
                Label(Text(name)) | AssignmentFromPc(Text(name)) => Some(name),
                _ => None,
            })
            .collect();
        assert!(Arc::ptr_eq(labels[0], labels[1]));
        assert_eq!(labels[0].as_ref(), "/first/loop");
        assert_eq!(labels[3].as_ref(), "/second/loop");
        assert_eq!(labels[4].as_ref(), "/loop");
    }

    #[test]
    fn nested_includes_preserve_order_and_have_independent_scopes() {
        use crate::{assembler::Assembler, opts::Opts};
        let dir = std::env::temp_dir().join(format!("gazm-includes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.join("root.gazm");
        let outer = dir.join("outer.gazm");
        let inner = dir.join("inner.gazm");
        std::fs::write(
            &root,
            r#"
            org 0
            scope first
            include "outer.gazm"
            scope second
            include "outer.gazm"
        "#,
        )
        .unwrap();
        std::fs::write(
            &outer,
            r#"
            fcb 1
            include "inner.gazm"
            fcb 3
        "#,
        )
        .unwrap();
        std::fs::write(&inner, "HERE: fcb 2\n").unwrap();
        let mut asm = Assembler::new(Opts {
            project_file: root.clone(),
            assemble_dir: Some(dir.clone()),
            ..Default::default()
        })
        .unwrap();
        let verify = |asm: &Assembler| {
            assert_eq!(
                asm.get_binary().get_bytes(0, 6).unwrap(),
                &[1, 2, 3, 1, 2, 3]
            );
            for (name, expected) in [("::first::HERE", 1), ("::second::HERE", 4)] {
                assert_eq!(
                    asm.get_symbols()
                        .get_symbol_info_from_name(name)
                        .unwrap()
                        .value,
                    Some(expected)
                );
            }
        };
        let (result, _, report) = crate::messages::capture(|| asm.assemble());
        result.unwrap();
        assert_eq!(report.token_cache_misses, 3);
        verify(&asm);
        let snapshot = |asm: &Assembler, path: &std::path::Path| {
            std::sync::Arc::clone(&asm.token_store.get_tokens(path).unwrap().tree)
        };
        let original = snapshot(&asm, &inner);
        let parent = snapshot(&asm, &outer);
        asm.reassemble().unwrap();
        verify(&asm);
        assert!(std::sync::Arc::ptr_eq(&original, &snapshot(&asm, &inner)));
        asm.sources_mut()
            .replace_source_file(&inner, "HERE: fcb 7\n")
            .unwrap();
        let (result, _, report) = crate::messages::capture(|| asm.reassemble());
        result.unwrap();
        assert_eq!(report.token_cache_misses, 1);
        assert_eq!(
            asm.get_binary().get_bytes(0, 6).unwrap(),
            &[1, 7, 3, 1, 7, 3]
        );
        assert!(std::sync::Arc::ptr_eq(&parent, &snapshot(&asm, &outer)));
        assert!(!std::sync::Arc::ptr_eq(&original, &snapshot(&asm, &inner)));
        asm.opts.vars.set_var("PROJECT_CHANGE", "1");
        let (result, _, report) = crate::messages::capture(|| asm.reassemble());
        result.unwrap();
        assert_eq!(report.token_cache_misses, 3);
        for path in [root, outer, inner] {
            let _ = std::fs::remove_file(path);
        }
        let _ = std::fs::remove_dir(dir);
    }

    #[test]
    fn diamond_includes_share_the_leaf_and_reject_an_indirect_cycle() {
        use crate::{assembler::Assembler, messages, opts::Opts};
        let dir = std::env::temp_dir().join(format!("gazm-diamond-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.join("root.gazm");
        let leaf = dir.join("leaf.gazm");
        let mut files = vec![root.clone(), leaf.clone()];
        std::fs::write(
            &root,
            "    org 0\n    include \"left.gazm\"\n    include \"right.gazm\"\n",
        )
        .unwrap();
        for side in ["left", "right"] {
            let branch = dir.join(format!("{side}.gazm"));
            std::fs::write(&branch, "    include \"depth0.gazm\"\n").unwrap();
            files.push(branch);
        }
        for depth in 0..32 {
            let path = dir.join(format!("depth{depth}.gazm"));
            let next = if depth == 31 {
                "leaf.gazm".to_owned()
            } else {
                format!("depth{}.gazm", depth + 1)
            };
            std::fs::write(&path, format!("    include \"{next}\"\n")).unwrap();
            files.push(path);
        }
        std::fs::write(&leaf, "    fcb 9\n").unwrap();
        let mut asm = Assembler::new(Opts {
            project_file: root,
            assemble_dir: Some(dir.clone()),
            ..Default::default()
        })
        .unwrap();
        let (result, _, report) = messages::capture(|| asm.assemble());
        result.unwrap();
        assert_eq!(report.token_cache_misses as usize, files.len());
        assert_eq!(asm.get_binary().get_bytes(0, 2).unwrap(), &[9, 9]);
        asm.replace_file_contents(&leaf, "    include \"left.gazm\"\n")
            .unwrap();
        let error = asm.reassemble().unwrap_err();
        assert!(error.to_string().contains("Circular include"), "{error:?}");
        for file in files {
            let _ = std::fs::remove_file(file);
        }
        let _ = std::fs::remove_dir(dir);
    }

    #[test]
    fn reports_multiple_missing_symbols() {
        use crate::{assembler::Assembler, error::GazmErrorKind, opts::Opts};

        let source = "
start:
    jmp missing_one
    jmp missing_two
    jmp missing_three
";
        let path = std::env::temp_dir().join("gazm_missing_symbols_test.gazm");
        std::fs::write(&path, source).unwrap();

        let opts = Opts {
            project_file: path.clone(),
            assemble_dir: Some(std::env::temp_dir()),
            ..Default::default()
        };
        let mut asm = Assembler::new(opts).unwrap();
        let res = asm.assemble();
        let _ = std::fs::remove_file(&path);
        match res {
            Err(GazmErrorKind::Diagnostics(bag)) => {
                assert_eq!(
                    bag.error_count(),
                    3,
                    "Expected 3 missing symbol errors, got {}: {bag:?}",
                    bag.error_count()
                );
            }
            other => panic!("Expected GazmErrorKind::Diagnostics, got {other:?}"),
        }
    }
    #[test]
    fn reports_missing_import_and_downstream_symbols() {
        use crate::{assembler::Assembler, error::GazmErrorKind, opts::Opts};

        let source = "
    scope math
RANDO: equ 42

    scope main
    import ::math::RAND

start:
    lda RAND
    ldb RAND
";
        let path = std::env::temp_dir().join("gazm_missing_import_test.gazm");
        std::fs::write(&path, source).unwrap();

        let opts = Opts {
            project_file: path.clone(),
            assemble_dir: Some(std::env::temp_dir()),
            ..Default::default()
        };
        let mut asm = Assembler::new(opts).unwrap();
        let res = asm.assemble();
        let _ = std::fs::remove_file(&path);
        match res {
            Err(GazmErrorKind::Diagnostics(bag)) => {
                assert_eq!(
                    bag.error_count(),
                    3,
                    "Expected 3 errors (1 import + 2 usages), got {}: {bag:?}",
                    bag.error_count()
                );
            }
            other => panic!("Expected GazmErrorKind::Diagnostics, got {other:?}"),
        }
    }

    #[test]
    fn supports_rust_style_grouped_imports() {
        use crate::{assembler::Assembler, opts::Opts};

        let source = "
    scope core
SLEEP: equ $1000
GETOB: equ $2000
OFSHIT: equ $3000

    scope lorom
PICKUP: equ $4000
BGINIT: equ $5000

    scope main
    import ::core::{SLEEP, GETOB, OFSHIT}, ::lorom::{PICKUP, BGINIT}

start:
    lda SLEEP
    ldb GETOB
    ldx OFSHIT
    ldy PICKUP
    lda BGINIT
";
        let path = std::env::temp_dir().join("gazm_grouped_import_test.gazm");
        std::fs::write(&path, source).unwrap();

        let opts = Opts {
            project_file: path.clone(),
            assemble_dir: Some(std::env::temp_dir()),
            ..Default::default()
        };
        let mut asm = Assembler::new(opts).unwrap();
        let res = asm.assemble();
        let _ = std::fs::remove_file(&path);
        assert!(res.is_ok(), "Assembly failed: {res:?}");
    }
}
