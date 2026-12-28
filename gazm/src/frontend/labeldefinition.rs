#![forbid(unused_imports)]
use crate::gazmsymbols::SymbolScopeId;
use std::{
    collections::HashSet,
    hash::{BuildHasher, RandomState},
    sync::{Arc, Mutex},
};

/// One spelling per project. Labels own a shared handle, so a cached tree
/// or diagnostic can outlive the parser and the pool itself.
#[derive(Default, Clone)]
pub(crate) struct LabelNames(Arc<NamePool>);

// Spread unrelated names over independent locks during parallel parsing.
#[derive(Default)]
struct NamePool {
    hash: RandomState,
    shards: [Mutex<HashSet<Arc<str>>>; 32],
}

impl std::fmt::Debug for LabelNames {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LabelNames").finish_non_exhaustive()
    }
}

impl LabelNames {
    pub(crate) fn intern(&self, text: &str) -> Arc<str> {
        #[cfg(feature = "frontend-profile")]
        super::profile::record(|p| p.intern_calls += 1);
        let index = self.0.hash.hash_one(text) as usize % self.0.shards.len();
        let mut names = self.0.shards[index].lock().unwrap();
        if let Some(name) = names.get(text) {
            return Arc::clone(name);
        }
        let name: Arc<str> = Arc::from(text);
        names.insert(Arc::clone(&name));
        name
    }

    pub(crate) fn prune(&self) {
        for shard in &self.0.shards {
            shard
                .lock()
                .unwrap()
                .retain(|name| Arc::strong_count(name) > 1);
        }
    }
}

#[derive(Debug, PartialEq, Hash, Clone, serde::Serialize, serde::Deserialize)]
pub enum LabelDefinition {
    Text(Arc<str>),
    TextScoped(Arc<str>),
    #[serde(skip)]
    Scoped(SymbolScopeId),
}

impl LabelDefinition {
    pub fn get_text(&self) -> Option<&str> {
        match self {
            LabelDefinition::TextScoped(x) | LabelDefinition::Text(x) => Some(x),
            LabelDefinition::Scoped(_) => None,
        }
    }

    pub fn get_id(&self) -> Option<SymbolScopeId> {
        use LabelDefinition::*;
        match self {
            TextScoped(..) | LabelDefinition::Text(..) => None,
            Scoped(id) => Some(*id),
        }
    }

    pub fn map_string<F, S>(&self, f: F) -> Self
    where
        F: FnOnce(&str) -> S,
        S: Into<Arc<str>>,
    {
        use LabelDefinition::*;
        match self {
            TextScoped(x) => LabelDefinition::TextScoped(f(x).into()),
            Text(x) => LabelDefinition::Text(f(x).into()),
            Scoped(_) => self.clone(),
        }
    }

    pub fn as_string(&self) -> String {
        match self {
            LabelDefinition::TextScoped(x) | LabelDefinition::Text(x) => x.to_string(),
            LabelDefinition::Scoped(x) => format!("{x:?}"),
        }
    }
}

impl From<SymbolScopeId> for LabelDefinition {
    fn from(value: SymbolScopeId) -> Self {
        Self::Scoped(value)
    }
}

impl std::fmt::Display for LabelDefinition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use LabelDefinition::*;
        match self {
            Scoped(x) => write!(f, "Scoped({},{})", x.scope_id, x.symbol_id),
            TextScoped(x) => write!(f, "{x}"),
            Text(x) => write!(f, "{x}"),
        }
    }
}
