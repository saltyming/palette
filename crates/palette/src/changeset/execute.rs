//! Evaluate independent document trees with a bounded process-wide worker
//! budget. Workers read only the snapshot and return private results.

use std::collections::BTreeMap;
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicUsize, Ordering},
};
use std::thread;

use super::plan::{Block, Document};
use super::{CREATE_TARGETS, EditKind, Failure, Snapshot, Source, apply_edit, create_document};

pub(super) struct Output {
    pub sources: Vec<Option<Arc<Source>>>,
    pub failures: Vec<Vec<Failure>>,
    pub existed: bool,
}

fn apply(snap: &Snapshot, block: Block<'_>, entry: &mut Option<Arc<Source>>) -> Vec<Failure> {
    let mut failures = Vec::new();
    let Block {
        id,
        file,
        edits: de,
        ..
    } = block;
    let Some(cs_doc) = snap.files[file].doc.as_ref() else {
        return failures;
    };
    let Some(target) = &de.target else {
        return failures;
    };
    for e in &de.edits {
        let res = match (e.kind, entry.as_mut()) {
            (EditKind::Create, _) if !target.can_create() => {
                Err(format!("`{}`: {CREATE_TARGETS}", de.doc))
            }
            (EditKind::Create, None) => {
                create_document(cs_doc, e).map(|s| *entry = Some(Arc::new(s)))
            }
            (EditKind::Create, Some(_)) => Err(format!(
                "`{}` already exists; a Create edit needs a new document",
                de.doc
            )),
            (_, Some(src)) => apply_edit(Arc::make_mut(src), cs_doc, e),
            (_, None) => Err(format!(
                "`{}` does not exist and no edit creates it",
                de.doc
            )),
        };
        if let Err(message) = res {
            failures.push(Failure {
                record: id,
                file,
                line: e.line,
                message,
            });
        }
    }
    failures
}

fn evaluate(snap: &Snapshot, doc: &Document<'_>) -> Output {
    let original = snap.target_source(doc.target).map(Arc::new);
    let mut uses = doc.uses();
    let mut sources: Vec<Option<Arc<Source>>> = Vec::with_capacity(doc.blocks.len());
    let mut failures = Vec::with_capacity(doc.blocks.len());
    for &block in &doc.blocks {
        let mut src = match block.parent {
            None => original.clone(),
            Some(p) => {
                uses[p] -= 1;
                if uses[p] == 0 {
                    sources[p].take()
                } else {
                    sources[p].clone()
                }
            }
        };
        failures.push(apply(snap, block, &mut src));
        sources.push(src);
    }
    Output {
        sources,
        failures,
        existed: original.is_some(),
    }
}

const MAX_WORKERS: usize = 4;
static ACTIVE: Mutex<usize> = Mutex::new(0);
static AVAILABLE: Condvar = Condvar::new();

struct Workers(usize);

impl Workers {
    fn acquire(jobs: usize) -> Self {
        let limit = thread::available_parallelism()
            .map_or(1, usize::from)
            .min(MAX_WORKERS);
        let active = ACTIVE.lock().unwrap_or_else(|p| p.into_inner());
        let mut active = AVAILABLE
            .wait_while(active, |a| *a >= limit)
            .unwrap_or_else(|p| p.into_inner());
        let n = (limit - *active).min(jobs);
        *active += n;
        Workers(n)
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        *ACTIVE.lock().unwrap_or_else(|p| p.into_inner()) -= self.0;
        AVAILABLE.notify_all();
    }
}

pub(super) fn run<'a>(
    snap: &Snapshot,
    docs: &BTreeMap<&'a str, Document<'_>>,
) -> Vec<(&'a str, Output)> {
    if docs.is_empty() {
        return Vec::new();
    }
    let workers = Workers::acquire(docs.len());
    let mut jobs: Vec<_> = docs
        .iter()
        .map(|(&path, doc)| {
            let lines = snap.target_lines(doc.target).map_or(0, Source::len);
            let edits = doc
                .blocks
                .iter()
                .map(|b| b.edits.edits.len())
                .sum::<usize>();
            (lines.max(1).saturating_mul(edits), path, doc)
        })
        .collect();
    jobs.sort_by_key(|&(cost, _, _)| std::cmp::Reverse(cost));
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        while let Some(&(_, path, doc)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
            done.push((path, evaluate(snap, doc)));
        }
        done
    };
    if workers.0 == 1 {
        return work();
    }
    thread::scope(|scope| {
        let mut helpers = Vec::new();
        for _ in 1..workers.0 {
            // On a constrained host the caller can drain the entire queue.
            if let Ok(handle) = thread::Builder::new().spawn_scoped(scope, work) {
                helpers.push(handle);
            }
        }
        let mut results = work();
        for handle in helpers {
            results.extend(
                handle
                    .join()
                    .unwrap_or_else(|e| std::panic::resume_unwind(e)),
            );
        }
        results
    })
}
