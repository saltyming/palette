//! Condense record cycles and propagate dependency sets in Tarjan emission order.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

use super::{RecId, Records};

/// Components in dependency-first order. Explicit DFS frames keep long chains
/// off the thread stack even when a project's relationships are malformed.
pub(super) fn components(edges: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut index = vec![usize::MAX; edges.len()];
    let mut low = vec![0; edges.len()];
    let mut active = vec![false; edges.len()];
    let mut stack = Vec::new();
    let mut next = 0;
    let mut groups = Vec::new();
    for root in 0..edges.len() {
        if index[root] != usize::MAX {
            continue;
        }
        let mut frames = vec![(root, 0)];
        while let Some((v, edge)) = frames.pop() {
            if edge == 0 {
                index[v] = next;
                low[v] = next;
                next += 1;
                stack.push(v);
                active[v] = true;
            }
            if let Some(&w) = edges[v].get(edge) {
                frames.push((v, edge + 1));
                if index[w] == usize::MAX {
                    frames.push((w, 0));
                } else if active[w] {
                    low[v] = low[v].min(index[w]);
                }
                continue;
            }
            if let Some(&(parent, _)) = frames.last() {
                low[parent] = low[parent].min(low[v]);
            }
            if low[v] == index[v] {
                let mut group = Vec::new();
                while let Some(w) = stack.pop() {
                    active[w] = false;
                    group.push(w);
                    if w == v {
                        break;
                    }
                }
                groups.push(group);
            }
        }
    }
    groups
}

/// One row per component, including its own members. The public relation
/// excludes the starting record even when a cycle leads back to it.
pub(crate) struct Dependencies<'a> {
    records: &'a Records,
    ids: Vec<RecId>,
    index: BTreeMap<RecId, usize>,
    group: Vec<usize>,
    reach: Vec<Vec<u64>>,
}

impl<'a> Dependencies<'a> {
    pub(crate) fn new(records: &'a Records) -> Self {
        let ids: Vec<_> = records.by_id.keys().copied().collect();
        let index: BTreeMap<_, _> = ids.iter().enumerate().map(|(i, &id)| (id, i)).collect();
        let edges: Vec<Vec<_>> = ids
            .iter()
            .map(|&id| records.depends_of(id).iter().map(|d| index[d]).collect())
            .collect();
        let mut group = vec![usize::MAX; ids.len()];
        let mut reach: Vec<Vec<u64>> = Vec::new();
        for members in components(&edges) {
            let mut row = vec![0; ids.len().div_ceil(64)];
            for &i in &members {
                group[i] = reach.len();
                row[i / 64] |= 1 << (i % 64);
            }
            for i in members {
                for &d in &edges[i] {
                    if group[d] != group[i] {
                        for (dst, src) in row.iter_mut().zip(&reach[group[d]]) {
                            *dst |= src;
                        }
                    }
                }
            }
            reach.push(row);
        }
        Self {
            records,
            ids,
            index,
            group,
            reach,
        }
    }

    pub(crate) fn contains(&self, id: RecId, dep: RecId) -> bool {
        let (Some(&i), Some(&d)) = (self.index.get(&id), self.index.get(&dep)) else {
            return false;
        };
        i != d && self.reach[self.group[i]][d / 64] & (1 << (d % 64)) != 0
    }

    pub(crate) fn ancestors(&self, id: RecId) -> impl Iterator<Item = RecId> + '_ {
        self.index
            .get(&id)
            .into_iter()
            .flat_map(move |&i| {
                self.reach[self.group[i]]
                    .iter()
                    .enumerate()
                    .flat_map(move |(word, &bits)| {
                        let mut rest = bits;
                        std::iter::from_fn(move || {
                            if rest == 0 {
                                return None;
                            }
                            let bit = rest.trailing_zeros() as usize;
                            rest &= rest - 1;
                            Some(self.ids[word * 64 + bit])
                        })
                    })
            })
            .filter(move |&d| d != id)
    }

    /// Kahn's algorithm on the induced transitive relation. A path through
    /// omitted records still orders the endpoints. If blocked, break the
    /// cycle by the minimum remaining key, including non-cycle dependants.
    pub(crate) fn order(&self, ids: impl IntoIterator<Item = RecId>) -> Vec<RecId> {
        let mut ids: Vec<_> = ids.into_iter().collect();
        ids.sort_unstable_by_key(|&id| {
            (
                self.records
                    .get(id)
                    .and_then(|r| r.date.as_deref())
                    .unwrap_or_default(),
                id,
            )
        });
        ids.dedup();
        let mut rank = vec![None; self.ids.len()];
        for (i, id) in ids.iter().enumerate() {
            if let Some(&n) = self.index.get(id) {
                rank[n] = Some(i);
            }
        }
        let mut users = vec![Vec::new(); ids.len()];
        let mut pending = vec![0usize; ids.len()];
        let mut ready = BinaryHeap::new();
        for (i, &id) in ids.iter().enumerate() {
            for d in self.ancestors(id) {
                if let Some(j) = rank[self.index[&d]] {
                    pending[i] += 1;
                    users[j].push(i);
                }
            }
            if pending[i] == 0 {
                ready.push(Reverse(i));
            }
        }
        let mut done = vec![false; ids.len()];
        let mut first = 0;
        let mut out = Vec::with_capacity(ids.len());
        while out.len() < ids.len() {
            let Reverse(i) = ready.pop().unwrap_or_else(|| {
                while done[first] {
                    first += 1;
                }
                Reverse(first)
            });
            done[i] = true;
            out.push(ids[i]);
            for &j in &users[i] {
                if done[j] {
                    continue;
                }
                pending[j] -= 1;
                if pending[j] == 0 {
                    ready.push(Reverse(j));
                }
            }
        }
        out
    }
}
