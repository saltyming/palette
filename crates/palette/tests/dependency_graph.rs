//! Compare dependency ordering with direct walks on cyclic and partial graphs.

mod common;

use std::collections::BTreeSet;

use common::Proj;
use palette::docs::Snapshot;
use palette::records::{RecId, Records};
use palette::vfs::DiskSource;

fn reachable(r: &Records, id: RecId) -> BTreeSet<RecId> {
    let mut seen = BTreeSet::new();
    let mut stack = r.depends_of(id);
    while let Some(next) = stack.pop() {
        if seen.insert(next) {
            stack.extend(r.depends_of(next));
        }
    }
    seen.remove(&id);
    seen
}

fn reference(r: &Records, ids: &[RecId]) -> Vec<RecId> {
    let mut left: BTreeSet<_> = ids.iter().copied().collect();
    let mut out = Vec::new();
    while let Some(&pick) = left.iter().min_by_key(|&&id| {
        let blocked = !reachable(r, id).is_disjoint(&left);
        let date = r
            .get(id)
            .and_then(|rec| rec.date.as_deref())
            .unwrap_or_default();
        (blocked, date, id)
    }) {
        left.remove(&pick);
        out.push(pick);
    }
    out
}

#[test]
fn indirect_edges_cycles_missing_ids_and_word_boundaries() {
    let p = Proj::valid();
    for n in 4..=72 {
        let dep = match n {
            4 => "RFC-0006".to_string(),
            7 => "RFC-0007; RFC-0999".to_string(),
            8 => "RFC-0006; RFC-0007".to_string(),
            _ => format!("RFC-{:04}", n - 1),
        };
        p.write(
            &format!("docs/rfc/rfc-{n:04}-test.rst"),
            &format!(
                "RFC-{n:04}: Test\n====================\n\n:Date: 2026-01-{:02}\n:Depends: {dep}\n",
                28 - n % 27
            ),
        );
    }
    let snap = Snapshot::load(&DiskSource, &p.root).expect("snapshot");
    let r = Records::build(&snap);
    let mut ids: Vec<_> = r.list.iter().filter_map(Records::id_of).collect();
    assert_eq!(ids.len(), 73);
    ids.push(RecId::parse("RFC-0999").expect("id"));
    ids.push(ids[0]);
    for &id in &ids {
        assert_eq!(r.closure(id), reachable(&r, id));
    }
    for stride in 1..=9 {
        let subset: Vec<_> = ids.iter().step_by(stride).copied().collect();
        assert_eq!(r.dependency_order(&subset), reference(&r, &subset));
    }
}
