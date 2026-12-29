//! Indexed form of a parsed tree. Slots never move logically or get reused.
//! A detached subtree remains addressable, e.g. through a macro definition ID.
use std::{num::NonZeroU32, sync::Arc};

/// IDs are local to a tree. The nonzero encoding keeps Option<NodeId> compact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(NonZeroU32);

impl NodeId {
    pub(super) fn at(index: usize) -> Self {
        Self(NonZeroU32::new((index + 1).try_into().expect("tree exceeds u32 capacity")).unwrap())
    }
    pub(crate) fn in_instance(self, root: Self) -> Self {
        Self::at(root.index() + self.index())
    }

    pub(super) fn index(self) -> usize {
        self.0.get() as usize - 1
    }
}

/// Links are stored separately so walks over IDs needn't load large payloads.
/// Each child list is doubly linked, with no allocation per parent.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Links {
    parent: Option<NodeId>,
    prev: Option<NodeId>,
    next: Option<NodeId>,
    first: Option<NodeId>,
    last: Option<NodeId>,
}

impl Links {
    fn shifted(self, base: u32) -> Self {
        // Every nonzero link is a one-based index within this file. The
        // caller checked the largest possible shifted ID once for the file.
        self.map_ids(|id| NonZeroU32::new(base + id.0.get()).map(NodeId))
    }

    fn map_ids(self, map: impl Fn(NodeId) -> Option<NodeId> + Copy) -> Self {
        Self {
            parent: self.parent.and_then(map),
            prev: self.prev.and_then(map),
            next: self.next.and_then(map),
            first: self.first.and_then(map),
            last: self.last.and_then(map),
        }
    }
}

// Plain trees use dense values. In an assembly view every occurrence has
// independent links and a slot pointing into a file or the local edit arena.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Slot {
    File(u32),
    Local(u32),
}

#[derive(Debug, Clone, PartialEq)]
struct Instance<T> {
    base: usize,
    file: Arc<IndexedTree<T>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IndexedTree<T> {
    values: Vec<T>,
    links: Vec<Links>,
    slots: Vec<Slot>,
    instances: Vec<Instance<T>>,
    pub(crate) program: Option<Box<super::file_ir::Program>>,
}

impl<T> IndexedTree<T> {
    pub fn new(root: T) -> Self {
        Self::with_capacity(root, 1)
    }

    pub(crate) fn with_capacity(root: T, nodes: usize) -> Self {
        let mut tree = Self {
            values: Vec::with_capacity(nodes),
            links: Vec::with_capacity(nodes),
            slots: Vec::new(),
            instances: Vec::new(),
            program: None,
        };
        tree.orphan(root);
        tree
    }

    pub(super) fn from_values(values: Vec<T>) -> Self {
        Self {
            links: vec![Links::default(); values.len()],
            values,
            slots: Vec::new(),
            instances: Vec::new(),
            program: None,
        }
    }

    pub fn root(&self) -> NodeRef<'_, T> {
        self.node(NodeId::at(0))
    }

    pub fn get(&self, id: NodeId) -> Option<NodeRef<'_, T>> {
        self.links.get(id.index()).map(|_| self.node(id))
    }

    fn node(&self, id: NodeId) -> NodeRef<'_, T> {
        NodeRef { tree: self, id }
    }

    pub fn nodes(&self) -> impl ExactSizeIterator<Item = NodeRef<'_, T>> {
        (0..self.links.len()).map(|i| self.node(NodeId::at(i)))
    }

    /// Heap capacity of this tree's arenas, excluding nested payloads and
    /// shared file trees. The heap benchmark counts each cached file once.
    pub fn arena_bytes(&self) -> usize {
        self.program.as_ref().map_or(0, |p| p.arena_bytes())
            + self.values.capacity() * std::mem::size_of::<T>()
            + self.links.capacity() * std::mem::size_of::<Links>()
            + self.slots.capacity() * std::mem::size_of::<Slot>()
            + self.instances.capacity() * std::mem::size_of::<Instance<T>>()
    }

    /// Includes detached nodes. File-local labels follow insertion order.
    pub(crate) fn ids(&self) -> impl ExactSizeIterator<Item = NodeId> + use<T> {
        (0..self.links.len()).map(NodeId::at)
    }

    pub(crate) fn from_file(file: &Arc<Self>, nodes: usize) -> Self {
        let mut tree = Self {
            values: Vec::new(),
            links: Vec::with_capacity(nodes),
            slots: Vec::with_capacity(nodes),
            instances: Vec::new(),
            program: None,
        };
        tree.attach_file(file);
        tree
    }

    /// Attach a new occurrence of a cached file. IDs remain dense and
    /// stable for all consumers including the emission plan and lookup.
    pub(crate) fn attach_file(&mut self, file: &Arc<Self>) -> NodeId {
        assert!(file.slots.is_empty(), "expected an unmodified file tree");
        let base = self.links.len();
        assert!(
            file.links.len() <= u32::MAX as usize - base,
            "tree exceeds u32 capacity"
        );
        if base != 0 && self.slots.is_empty() {
            self.slots
                .extend((0..base).map(|i| Slot::Local(i.try_into().unwrap())));
        }
        let instance = self.instances.len().try_into().unwrap();
        self.instances.push(Instance {
            base,
            file: Arc::clone(file),
        });
        self.slots
            .resize(base + file.links.len(), Slot::File(instance));
        self.links
            .extend(file.links.iter().map(|links| links.shifted(base as u32)));
        NodeId::at(base)
    }

    #[inline(always)]
    pub(crate) fn program_for(&self, id: NodeId) -> Option<&super::file_ir::Program> {
        match self.slots.get(id.index()) {
            Some(Slot::File(i)) => self.instances[*i as usize].file.program.as_deref(),
            _ => self.program.as_deref(),
        }
    }

    #[inline(always)]
    pub(crate) fn value(&self, id: NodeId) -> &T {
        match self.slots.get(id.index()) {
            None => &self.values[id.index()],
            Some(Slot::Local(i)) => &self.values[*i as usize],
            Some(Slot::File(i)) => {
                let instance = &self.instances[*i as usize];
                &instance.file.values[id.index() - instance.base]
            }
        }
    }

    pub(crate) fn value_mut(&mut self, id: NodeId) -> &mut T
    where
        T: Clone,
    {
        let i = match self.local_index(id) {
            Some(i) => i,
            None => self.make_local(id, self.value(id).clone()),
        };
        &mut self.values[i]
    }

    /// Reserve storage for replacements without copying shared file nodes.
    pub(crate) fn reserve_replacements(&mut self, count: usize) {
        if !self.instances.is_empty() {
            self.values.reserve(count);
        }
    }

    /// Replacing a file-backed value needs no copy of the old payload.
    pub(crate) fn set_value(&mut self, id: NodeId, value: T) {
        if let Some(i) = self.local_index(id) {
            self.values[i] = value;
        } else {
            self.make_local(id, value);
        }
    }

    fn local_index(&self, id: NodeId) -> Option<usize> {
        match self.slots.get(id.index()) {
            None => Some(id.index()),
            Some(Slot::Local(i)) => Some(*i as usize),
            Some(Slot::File(_)) => None,
        }
    }

    fn make_local(&mut self, id: NodeId, value: T) -> usize {
        let i = self.values.len();
        self.values.push(value);
        self.slots[id.index()] = Slot::Local(i.try_into().unwrap());
        i
    }

    /// Only an uncommitted suffix can be dropped. Earlier statements have
    /// already been linked to the file root and are never edited by a parser.
    pub(crate) fn truncate_parse(&mut self, len: usize) {
        debug_assert!(self.instances.is_empty() && len > 0);
        self.values.truncate(len);
        self.links.truncate(len);
    }

    /// A successful alternative may follow discarded speculative operands.
    /// Remove those disconnected subtrees before publishing any file IDs.
    pub(crate) fn finish_parse(&mut self) {
        debug_assert!(self.instances.is_empty());
        if self.links.iter().skip(1).any(|l| l.parent.is_none()) {
            let mut remap = vec![None; self.links.len()];
            for n in self.root().descendants() {
                remap[n.id().index()] = Some(n.id());
            }
            for (next, id) in remap.iter_mut().flatten().enumerate() {
                *id = NodeId::at(next);
            }
            let mut iter = remap.iter().copied();
            self.values.retain(|_| iter.next().flatten().is_some());
            let mut iter = remap.iter().copied();
            self.links.retain_mut(|links| {
                if iter.next().flatten().is_none() {
                    return false;
                }
                *links = links.map_ids(|id| remap[id.index()]);
                true
            });
        }
        self.values.shrink_to_fit();
        self.links.shrink_to_fit();
    }

    /// Join a finished batch without copying its temporary file root.
    pub(super) fn append_batch(&mut self, batch: Self) {
        debug_assert!(self.slots.is_empty() && batch.slots.is_empty());
        let root = NodeId::at(0);
        // Batch ID zero is a temporary root. Rebase other IDs by the
        // number of non-root nodes already in the destination. Top-level
        // statements stay parented to the single file root.
        let base = self.links.len() - 1;
        assert!(batch.links.len() <= u32::MAX as usize - base);
        let shifted = batch.links[0].shifted(base as u32);
        let Some(first) = shifted.first else { return };
        let prev = self.links[0].last;
        let mut values = batch.values.into_iter();
        values.next(); // Discard the temporary root and bulk-move the rest.
        self.values.extend(values);
        self.links
            .extend(batch.links.into_iter().skip(1).map(|links| {
                let mut new = links.shifted(base as u32);
                if links.parent == Some(root) {
                    new.parent = Some(root);
                }
                new
            }));
        self.links[first.index()].prev = prev;
        if let Some(left) = prev {
            self.links[left.index()].next = Some(first);
        } else {
            self.links[0].first = Some(first);
        }
        self.links[0].last = shifted.last;
    }

    pub(crate) fn orphan(&mut self, value: T) -> NodeId {
        let id = NodeId::at(self.links.len());
        if !self.slots.is_empty() {
            self.slots
                .push(Slot::Local(self.values.len().try_into().unwrap()));
        }
        self.values.push(value);
        self.links.push(Links::default());
        id
    }

    pub(crate) fn append(&mut self, parent: NodeId, value: T) -> NodeId {
        let id = self.orphan(value);
        self.append_detached(parent, id);
        id
    }

    pub(crate) fn append_detached(&mut self, parent: NodeId, id: NodeId) {
        debug_assert!(self.links[id.index()].parent.is_none());
        debug_assert_ne!(parent, id);
        let prev = self.links[parent.index()].last;
        self.splice(parent, prev, Some(id), None);
        let child = &mut self.links[id.index()];
        child.parent = Some(parent);
        child.prev = prev;
    }

    /// Repair both neighbours (or parent endpoints) in one place, for
    /// append, removal and replacement alike.
    fn splice(
        &mut self,
        parent: NodeId,
        prev: Option<NodeId>,
        middle: Option<NodeId>,
        next: Option<NodeId>,
    ) {
        if let Some(left) = prev {
            self.links[left.index()].next = middle.or(next);
        } else {
            self.links[parent.index()].first = middle.or(next);
        }
        if let Some(right) = next {
            self.links[right.index()].prev = middle.or(prev);
        } else {
            self.links[parent.index()].last = middle.or(prev);
        }
    }

    pub(crate) fn detach(&mut self, id: NodeId) {
        let link = &mut self.links[id.index()];
        if let Some(parent) = link.parent.take() {
            let (prev, next) = (link.prev.take(), link.next.take());
            self.splice(parent, prev, None, next);
        }
    }

    /// Macro replacements inherit arguments. Includes bring their own body.
    pub(crate) fn replace(&mut self, old: NodeId, new: NodeId, take_children: bool) {
        let old_links = self.links[old.index()];
        let parent = old_links.parent.expect("cannot replace root or orphan");
        assert!(self.links[new.index()].parent.is_none() && new != self.root().id());
        let mut ancestor = Some(parent);
        while let Some(id) = ancestor {
            assert_ne!(id, new, "replacement would create a cycle");
            ancestor = self.links[id.index()].parent;
        }
        let mut replacement = self.links[new.index()];
        if take_children {
            assert!(replacement.first.is_none());
            replacement.first = self.links[old.index()].first.take();
            replacement.last = self.links[old.index()].last.take();
            let mut child = replacement.first;
            while let Some(id) = child {
                self.links[id.index()].parent = Some(new);
                child = self.links[id.index()].next;
            }
        }
        self.splice(parent, old_links.prev, Some(new), old_links.next);
        self.links[new.index()] = Links {
            parent: Some(parent),
            prev: old_links.prev,
            next: old_links.next,
            ..replacement
        };
        let removed = &mut self.links[old.index()];
        removed.parent = None;
        removed.prev = None;
        removed.next = None;
    }

    /// Move terms to the end in postfix order, preserving their subtrees.
    pub(crate) fn reorder(&mut self, parent: NodeId, order: impl Iterator<Item = NodeId>) {
        for id in order {
            assert_eq!(self.links[id.index()].parent, Some(parent));
            self.detach(id);
            self.append_detached(parent, id);
        }
    }
}

#[derive(Debug)]
pub struct NodeRef<'a, T> {
    tree: &'a IndexedTree<T>,
    id: NodeId,
}
impl<T> Copy for NodeRef<'_, T> {}
impl<T> Clone for NodeRef<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<'a, T> NodeRef<'a, T> {
    fn links(self) -> &'a Links {
        &self.tree.links[self.id.index()]
    }

    pub(crate) fn tree(self) -> &'a IndexedTree<T> {
        self.tree
    }

    pub fn id(self) -> NodeId {
        self.id
    }

    pub fn value(self) -> &'a T {
        self.tree.value(self.id)
    }

    pub fn parent(self) -> Option<Self> {
        self.links().parent.map(|id| self.tree.node(id))
    }

    pub fn first_child(self) -> Option<Self> {
        self.links().first.map(|id| self.tree.node(id))
    }

    fn next_sibling(self) -> Option<Self> {
        self.links().next.map(|id| self.tree.node(id))
    }

    pub fn children(self) -> impl Iterator<Item = Self> + 'a {
        std::iter::successors(self.first_child(), |node| node.next_sibling())
    }

    /// Stack-free preorder including self. Never follow this root's sibling.
    pub fn descendants(self) -> impl Iterator<Item = Self> + 'a {
        let mut cursor = self.cursor();
        std::iter::from_fn(move || cursor.next(self.tree).map(|id| self.tree.node(id)))
    }

    pub(crate) fn cursor(self) -> DfsCursor {
        DfsCursor {
            root: self.id,
            next: Some(self.id),
        }
    }
}

/// Preorder walk that borrows the tree for only one step at a time.
/// Use the same tree throughout. Values may change between steps, but
/// snapshot the relevant IDs first if the pass changes tree links.
pub(crate) struct DfsCursor {
    root: NodeId,
    next: Option<NodeId>,
}

impl DfsCursor {
    pub(crate) fn next<T>(&mut self, tree: &IndexedTree<T>) -> Option<NodeId> {
        let id = self.next?;
        self.next = self.successor(tree, id);
        Some(id)
    }

    fn successor<T>(&self, tree: &IndexedTree<T>, id: NodeId) -> Option<NodeId> {
        if let Some(child) = tree.links[id.index()].first {
            return Some(child);
        }
        self.after_subtree(tree, id)
    }

    /// First node following the entire subtree, bounded by the cursor root.
    pub(crate) fn after_subtree<T>(&self, tree: &IndexedTree<T>, mut id: NodeId) -> Option<NodeId> {
        while id != self.root {
            let links = &tree.links[id.index()];
            if let Some(next) = links.next {
                return Some(next);
            }
            id = links.parent?;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::{BaseNode, Dummy};

    fn walk(root: NodeRef<'_, char>) -> String {
        root.descendants().map(|n| *n.value()).collect()
    }

    #[test]
    fn shifted_links_keep_empty_edges_and_the_largest_valid_id() {
        let links = Links {
            first: Some(NodeId::at(1)),
            last: Some(NodeId::at(2)),
            ..Links::default()
        };
        let shifted = links.shifted(u32::MAX - 3);
        assert_eq!(shifted.first, Some(NodeId::at(u32::MAX as usize - 2)));
        assert_eq!(shifted.last, Some(NodeId::at(u32::MAX as usize - 1)));
        assert_eq!(shifted.parent, None);
        assert_eq!(shifted.prev, None);
        assert_eq!(shifted.next, None);
    }

    #[test]
    fn occurrences_share_syntax_until_their_own_first_write() {
        let mut syntax = IndexedTree::new('f');
        let local = syntax.append(syntax.root().id(), 'a');
        let file = Arc::new(syntax);
        let mut view = IndexedTree::from_file(&file, file.ids().len());
        let second = view.attach_file(&file);
        let other = local.in_instance(second);
        view.reserve_replacements(8);
        assert!(view.values.capacity() >= 8);
        assert!(view.values.is_empty());
        assert!(std::ptr::eq(view.value(local), view.value(other)));
        view.set_value(other, 'x');
        assert_eq!(*view.value(other), 'x');
        *view.value_mut(other) = 'y';
        assert_eq!(view.values.len(), 1);
        assert_eq!(walk(view.root()), "fa");
        assert_eq!(walk(view.get(second).unwrap()), "fy");
        view.detach(other);
        assert_eq!(walk(view.get(second).unwrap()), "f");
        assert_eq!(walk(file.root()), "fa");
        drop(file);
        assert_eq!(walk(view.root()), "fa");
    }

    #[test]
    fn cursor_allows_value_changes_and_stops_at_subtree_boundary() {
        let mut tree = IndexedTree::new('r');
        let root = tree.root().id();
        let branch = tree.append(root, 'a');
        let next = tree.append(root, 'z');
        let child = tree.append(branch, 'b');
        tree.append(child, 'c');
        let last = tree.append(branch, 'd');
        let full = tree.root().cursor();
        assert_eq!(full.after_subtree(&tree, branch), Some(next));
        assert_eq!(full.after_subtree(&tree, last), Some(next));
        assert_eq!(full.after_subtree(&tree, next), None);
        let mut cursor = tree.get(branch).unwrap().cursor();
        assert_eq!(cursor.after_subtree(&tree, last), None);
        let mut seen = String::new();
        while let Some(id) = cursor.next(&tree) {
            let value = tree.value_mut(id);
            seen.push(*value);
            value.make_ascii_uppercase();
        }
        assert_eq!(seen, "abcd");
        assert_eq!(cursor.next(&tree), None);
        assert_eq!(walk(tree.root()), "rABCDz");
        tree.detach(branch);
        assert_eq!(walk(tree.get(branch).unwrap()), "ABCD");
        assert_eq!(walk(tree.root()), "rz");
    }

    #[test]
    fn parsed_nodes_can_be_indexed_independently_and_included_twice() {
        let leaf = |x| BaseNode::<char>::new(x, Dummy::default());
        let parsed = leaf('a').with_child(leaf('b'));
        let mut tree = leaf('r')
            .with_children(&[leaf('1'), leaf('2')])
            .indexed(|n| n.item);
        let ids: Vec<_> = tree.root().children().map(|n| n.id()).collect();
        for id in ids {
            let new = parsed.index_subtree(&mut tree, |n| n.item);
            tree.replace(id, new, false);
            assert!(tree.get(id).unwrap().parent().is_none());
        }
        let first = tree.root().first_child().unwrap().id();
        *tree.value_mut(first) = 'x';
        assert_eq!(walk(tree.root()), "rxbab");
        assert_eq!(walk(tree.get(first).unwrap()), "xb");
        assert_eq!(walk(parsed.indexed(|n| n.item).root()), "ab");
    }

    #[test]
    fn macro_replacement_reordering_and_detachment_keep_ids_and_links() {
        let mut tree = IndexedTree::new('r');
        let root = tree.root().id();
        let call = tree.append(root, 'm');
        let a = tree.append(call, 'a');
        let plus = tree.append(call, '+');
        let b = tree.append(call, 'b');
        tree.append(root, 'z');
        let new = tree.orphan('n');
        tree.replace(call, new, true);
        assert_eq!(walk(tree.get(call).unwrap()), "m");
        assert_eq!(tree.get(a).unwrap().parent().unwrap().id(), new);
        tree.reorder(new, [a, b, plus].into_iter());
        assert_eq!(walk(tree.root()), "rnab+z");
        tree.detach(b);
        assert_eq!(walk(tree.root()), "rna+z");
        assert_eq!(walk(tree.get(b).unwrap()), "b");
        tree.detach(new);
        assert_eq!(walk(tree.root()), "rz");
        assert_eq!(walk(tree.get(new).unwrap()), "na+");
    }
}
