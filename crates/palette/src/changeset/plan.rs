//! Intern document edit prefixes within one snapshot. Each consumer selects
//! its own final version and the blocks whose failures it must report.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use super::{
    Changeset, DocEdits, DocumentState, Failure, Snapshot, Source, Staged, StagingPlan, Target,
};
use crate::records::{Dependencies, RecId, Records};

pub(crate) type SharedStates = BTreeMap<RecId, DocumentState<Arc<Source>>>;

#[derive(Clone, Copy)]
pub(super) struct Block<'a> {
    pub id: RecId,
    pub file: usize,
    pub edits: &'a DocEdits,
    pub parent: Option<usize>,
}

pub(super) struct Document<'a> {
    pub target: &'a Target,
    pub blocks: Vec<Block<'a>>,
    prefixes: HashMap<(Option<usize>, RecId, usize), usize>,
    staged: Vec<(usize, usize)>,
    base: Vec<(RecId, usize)>,
    own: Vec<(RecId, usize)>,
    failures: Vec<(RecId, usize)>,
}

impl<'a> Document<'a> {
    fn new(target: &'a Target) -> Self {
        Self {
            target,
            blocks: Vec::new(),
            prefixes: HashMap::new(),
            staged: Vec::new(),
            base: Vec::new(),
            own: Vec::new(),
            failures: Vec::new(),
        }
    }

    fn append(&mut self, block: Block<'a>, ordinal: usize) -> usize {
        *self
            .prefixes
            .entry((block.parent, block.id, ordinal))
            .or_insert_with(|| {
                self.blocks.push(block);
                self.blocks.len() - 1
            })
    }

    pub(super) fn uses(&self) -> Vec<usize> {
        let mut uses = vec![0; self.blocks.len()];
        for parent in self.blocks.iter().filter_map(|b| b.parent) {
            uses[parent] += 1;
        }
        for &(_, i) in self.base.iter().chain(&self.own) {
            uses[i] += 1;
        }
        if let Some(&(_, i)) = self.staged.last() {
            uses[i] += 1;
        }
        uses
    }
}

type Documents<'a> = BTreeMap<&'a str, Document<'a>>;
type Versions<'a> = BTreeMap<&'a str, usize>;

fn append<'a>(
    docs: &mut Documents<'a>,
    versions: &mut Versions<'a>,
    id: RecId,
    cs: &'a Changeset,
    mut visit: impl FnMut(&mut Document<'a>, usize),
) {
    for (ordinal, edits) in cs.docs.iter().enumerate() {
        let Some(target) = &edits.target else {
            continue;
        };
        let doc = docs
            .entry(&edits.doc)
            .or_insert_with(|| Document::new(target));
        let parent = versions.get(edits.doc.as_str()).copied();
        let i = doc.append(
            Block {
                id,
                file: cs.file,
                edits,
                parent,
            },
            ordinal,
        );
        versions.insert(&edits.doc, i);
        visit(doc, i);
    }
}

#[derive(Clone, Copy)]
pub(crate) enum States {
    All,
    One(RecId),
    None,
}

pub(crate) fn analyze(
    snap: &Snapshot,
    records: &Records,
    sets: &BTreeMap<RecId, Changeset>,
    deps: &Dependencies<'_>,
    requested: States,
) -> (StagingPlan, SharedStates) {
    let mut docs = Documents::new();
    let accepted = sets
        .keys()
        .copied()
        .filter(|&id| records.get(id).and_then(|r| r.status.as_deref()) == Some("Accepted"));
    let mut staged = Versions::new();
    for (rank, id) in deps.order(accepted).into_iter().enumerate() {
        append(&mut docs, &mut staged, id, &sets[&id], |doc, i| {
            doc.staged.push((rank, i))
        });
    }
    let mut states = SharedStates::new();
    let ids: BTreeSet<_> = match requested {
        States::All => records
            .list
            .iter()
            .filter_map(Records::id_of)
            .chain(sets.keys().copied())
            .collect(),
        States::One(id) => BTreeSet::from([id]),
        States::None => BTreeSet::new(),
    };
    for id in ids {
        states.insert(
            id,
            DocumentState {
                base: BTreeMap::new(),
                own: BTreeMap::new(),
                failures: Vec::new(),
            },
        );
        let mut versions = Versions::new();
        for dep in deps.order(deps.ancestors(id)) {
            if let Some(cs) = sets.get(&dep) {
                append(&mut docs, &mut versions, dep, cs, |_, _| {});
            }
        }
        for (path, &i) in &versions {
            docs.get_mut(path).expect("planned base").base.push((id, i));
        }
        if let Some(cs) = sets.get(&id) {
            append(&mut docs, &mut versions, id, cs, |doc, i| {
                doc.failures.push((id, i))
            });
        }
        for (path, i) in versions {
            docs.get_mut(path)
                .expect("planned result")
                .own
                .push((id, i));
        }
    }
    let mut plan = StagingPlan::default();
    let mut errors: Vec<(usize, Failure)> = Vec::new();
    for (path, result) in super::execute::run(snap, &docs) {
        let doc = &docs[path];
        for &(id, i) in &doc.base {
            states
                .get_mut(&id)
                .expect("base record")
                .base
                .insert(path.into(), result.sources[i].clone());
        }
        for &(id, i) in &doc.own {
            states
                .get_mut(&id)
                .expect("own record")
                .own
                .insert(path.into(), result.sources[i].clone());
        }
        for &(id, i) in &doc.failures {
            states
                .get_mut(&id)
                .expect("own record")
                .failures
                .extend_from_slice(&result.failures[i]);
        }
        for &(rank, i) in &doc.staged {
            errors.extend(result.failures[i].iter().cloned().map(|f| (rank, f)));
        }
        if let Some(&(_, i)) = doc.staged.last()
            && let Some(src) = &result.sources[i]
        {
            plan.docs.insert(
                path.into(),
                Staged {
                    target: doc.target.clone(),
                    source: (**src).clone(),
                    records: doc.staged.iter().map(|&(_, i)| doc.blocks[i].id).collect(),
                    from_existing: result.existed,
                },
            );
        }
    }
    // Restore changeset and line order across independently executed documents.
    errors.sort_by_key(|(rank, f)| (*rank, f.line));
    plan.failures = errors.into_iter().map(|(_, f)| f).collect();
    for state in states.values_mut() {
        state.failures.sort_by_key(|f| f.line);
    }
    (plan, states)
}
