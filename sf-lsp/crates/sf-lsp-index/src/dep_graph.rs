use dashmap::{DashMap, DashSet};

use crate::ids::{CiName, FileId};

/// Cross-language dependency targets used for reverse-dependency invalidation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DepTarget {
    ApexClass(CiName),
    ApexMethod { class: CiName, method: CiName },
    SObject(CiName),
    SObjectField { object: CiName, field: CiName },
    LwcBundle(String),
}

/// Bidirectional dependency graph for fast incremental re-validation.
#[derive(Debug, Default)]
pub struct DepGraph {
    pub forward: DashMap<FileId, Vec<DepTarget>>,
    pub reverse: DashMap<DepTarget, DashSet<FileId>>,
}

impl DepGraph {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the outgoing dependency edges for `file`.
    pub fn set_dependencies(&self, file: FileId, new_targets: Vec<DepTarget>) {
        if let Some((_, old_targets)) = self.forward.remove(&file) {
            for old in old_targets {
                if let Some(set) = self.reverse.get(&old) {
                    set.remove(&file);
                }
            }
        }
        for target in &new_targets {
            self.reverse.entry(target.clone()).or_default().insert(file);
        }
        if !new_targets.is_empty() {
            self.forward.insert(file, new_targets);
        }
    }

    /// Returns all files that depend on `target`.
    #[must_use]
    pub fn dependents_of(&self, target: &DepTarget) -> Vec<FileId> {
        self.reverse
            .get(target)
            .map(|set| set.iter().map(|id| *id).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_and_queries_reverse_dependencies() {
        let graph = DepGraph::new();
        let lwc_file = FileId(10);
        let target = DepTarget::ApexMethod {
            class: CiName::new("AccountController"),
            method: CiName::new("getAccounts"),
        };
        graph.set_dependencies(lwc_file, vec![target.clone()]);
        assert_eq!(graph.dependents_of(&target), vec![lwc_file]);

        // Clearing dependencies removes reverse edge.
        graph.set_dependencies(lwc_file, vec![]);
        assert!(graph.dependents_of(&target).is_empty());
    }
}
