//! A file-local builder. Parser combinators copy spans, so they share this
//! handle. No borrow of the arena survives a call into another parser.
use super::{AstNodeKind, NodeId};
use crate::semantic::{AstTree, ItemWithPos};
use grl_sources::Position;
use std::cell::RefCell;

#[derive(Debug)]
pub struct ParseArena(RefCell<AstTree>);

impl Default for ParseArena {
    fn default() -> Self {
        Self::new(AstNodeKind::Block, 0)
    }
}

impl ParseArena {
    pub(crate) fn new(item: AstNodeKind, capacity: usize) -> Self {
        Self(RefCell::new(AstTree::with_capacity(
            ItemWithPos {
                item,
                pos: Position::default(),
            },
            capacity,
        )))
    }

    pub fn inspect<R>(&self, id: NodeId, f: impl FnOnce(&AstNodeKind) -> R) -> R {
        f(&self.0.borrow().value(id).item)
    }

    pub(crate) fn edit<R>(&self, id: NodeId, f: impl FnOnce(&mut ItemWithPos) -> R) -> R {
        f(self.0.borrow_mut().value_mut(id))
    }

    pub(crate) fn add(&self, item: AstNodeKind, pos: Position, children: &[NodeId]) -> NodeId {
        #[cfg(feature = "frontend-profile")]
        super::profile::record(|p| p.node_adds += 1);
        let mut tree = self.0.borrow_mut();
        let parent = tree.orphan(ItemWithPos { item, pos });
        for &child in children {
            tree.append_detached(parent, child);
        }
        parent
    }

    pub(crate) fn checkpoint(&self) -> usize {
        self.0.borrow().nodes().len()
    }

    pub(crate) fn rollback(&self, mark: usize) {
        self.0.borrow_mut().truncate_parse(mark);
    }

    pub(crate) fn attach(&self, parent: NodeId, child: NodeId) {
        self.0.borrow_mut().append_detached(parent, child);
    }

    pub(crate) fn commit(&self, id: NodeId) {
        let mut tree = self.0.borrow_mut();
        let root = tree.root().id();
        tree.append_detached(root, id);
    }

    pub(crate) fn finish(self) -> AstTree {
        let mut tree = self.0.into_inner();
        tree.finish_parse();
        tree
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finish_discards_abandoned_alternatives_and_keeps_sibling_links() {
        let arena = ParseArena::default();
        let block =
            |children: &[NodeId]| arena.add(AstNodeKind::Block, Position::default(), children);
        let first = block(&[]);
        let unused = block(&[]);
        block(&[unused]);
        let last = block(&[]);
        arena.commit(block(&[first, last]));
        let tree = arena.finish();
        assert_eq!(tree.nodes().len(), 4);
        let parent = tree.root().first_child().unwrap();
        assert_eq!(parent.children().count(), 2);
        for child in parent.children() {
            assert_eq!(child.parent().unwrap().id(), parent.id());
        }
    }
}
