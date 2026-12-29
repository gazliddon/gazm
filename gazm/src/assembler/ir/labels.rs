use super::{Module, SymbolScopeId};
use gazm_ir::{Error, Label};
use std::collections::{hash_map::Entry, HashMap};

/// Root symbols normally have dense, one-based IDs. Bound the table by
/// the number of live symbols so sparse IDs cannot cause large allocations.
pub(super) struct LabelIndex {
    root_scope: u64,
    root: Vec<Option<Label>>,
    other: HashMap<SymbolScopeId, Label>,
}

impl LabelIndex {
    pub(super) fn new(root_scope: u64, count: usize) -> Self {
        Self {
            root_scope,
            root: vec![None; count + 1],
            other: HashMap::new(),
        }
    }

    pub(super) fn get_or_create(
        &mut self,
        id: SymbolScopeId,
        module: &mut Module,
    ) -> Result<Label, Error> {
        if id.scope_id == self.root_scope {
            if let Some(slot) = usize::try_from(id.symbol_id)
                .ok()
                .and_then(|i| self.root.get_mut(i))
            {
                if let Some(label) = *slot {
                    return Ok(label);
                }
                let label = module.label()?;
                *slot = Some(label);
                return Ok(label);
            }
        }
        match self.other.entry(id) {
            Entry::Occupied(entry) => Ok(*entry.get()),
            Entry::Vacant(entry) => Ok(*entry.insert(module.label()?)),
        }
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = (SymbolScopeId, Label)> + '_ {
        self.root
            .iter()
            .enumerate()
            .filter_map(|(i, &label)| Some((SymbolScopeId::new(self.root_scope, i as u64), label?)))
            .chain(self.other.iter().map(|(&id, &label)| (id, label)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_identity_includes_scope_and_survives_sparse_ids() {
        let mut module = Module::default();
        let mut index = LabelIndex::new(7, 4);
        let ids = [
            SymbolScopeId::new(7, 1),
            SymbolScopeId::new(7, 4),
            SymbolScopeId::new(8, 1),
            SymbolScopeId::new(7, u64::MAX),
        ];
        let mut expected = HashMap::new();
        for id in ids {
            let label = index.get_or_create(id, &mut module).unwrap();
            assert!(!expected.values().any(|&previous| previous == label));
            expected.insert(id, label);
        }
        for id in ids.into_iter().rev() {
            assert_eq!(index.get_or_create(id, &mut module), Ok(expected[&id]));
        }
        assert_eq!(index.root.len(), 5);
        assert_eq!(index.iter().collect::<HashMap<_, _>>(), expected);
    }
}
