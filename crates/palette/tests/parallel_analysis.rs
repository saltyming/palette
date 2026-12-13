//! Independent document plans preserve the order of failures and the exact
//! versions visible through each record, including under concurrent requests.

mod common;

use common::Proj;
use palette::docs::Snapshot;
use palette::lint::{self, Analysis};
use palette::records::RecId;
use palette::vfs::DiskSource;

#[test]
fn shared_prefix_branches_remain_independent_across_documents() {
    let p = Proj::valid_crlf();
    let base = p.read("docs/spec/thing.rst");
    let mut edits = p.read("docs/changeset/rfc-0002.rst");
    let mut gamma = String::from("Changeset: RFC-0003\n===================\n");
    for name in [
        "zulu", "delta", "bravo", "alpha", "gamma", "echo", "oscar", "romeo",
    ] {
        p.write(
            &format!("docs/spec/{name}.rst"),
            &format!("\u{feff}{}", base.trim_end()),
        );
        edits.push_str(&format!("\nspec/{name}.rst\n----------------\n\nDelete: Missing {name}\n~~~~~~~~~~~~~~~~~~~~~~~~\n\nReplace: Contract\n~~~~~~~~~~~~~~~~~~\n\nShared\n^^^^^^\n\nBeta body.\n"));
        gamma.push_str(&format!("\nspec/{name}.rst\n----------------\n\nReplace body: Shared\n~~~~~~~~~~~~~~~~~~~~\n\nDraft\n^^^^^\n\nGamma body.\n"));
    }
    // A second block for the same document must follow the first one.
    gamma.push_str("\nspec/alpha.rst\n---------------\n\nInsert into: Draft\n~~~~~~~~~~~~~~~~~~\n\nDetails\n^^^^^^^\n\nChild.\n");
    p.write("docs/changeset/rfc-0002.rst", &edits);
    p.write("docs/changeset/rfc-0003.rst", &gamma);
    let snap = Snapshot::load(&DiskSource, &p.root).expect("snapshot");
    let beta = RecId::parse("RFC-0002").expect("beta");
    let gamma = RecId::parse("RFC-0003").expect("gamma");
    let analyze = || {
        let an = Analysis::build(&snap);
        let b = &an.states[&beta];
        let g = &an.states[&gamma];
        assert_eq!(b.own, g.base);
        assert_eq!(b.failures.len(), 8);
        assert_eq!(an.plan.failures.len(), 8);
        assert!(g.failures.is_empty());
        assert!(b.failures[0].message.contains("Missing zulu"));
        for (left, right) in b.failures.iter().zip(&an.plan.failures) {
            assert_eq!(
                (left.record, left.file, left.line, &left.message),
                (right.record, right.file, right.line, &right.message)
            );
        }
        assert!(b.failures.windows(2).all(|w| w[0].line < w[1].line));
        let path = "spec/alpha.rst";
        let staged = &an.plan.docs[path].source;
        assert_eq!(b.own[path].as_ref(), Some(staged));
        assert!(staged.to_text().contains("Beta body.\r\n"));
        assert!(!staged.to_text().contains("Gamma body."));
        assert!(staged.to_text().starts_with('\u{feff}'));
        assert!(!staged.to_text().ends_with('\n'));
        let draft = g.own[path].as_ref().expect("draft");
        assert!(draft.to_text().contains("Gamma body.\r\n"));
        assert!(draft.to_text().contains("Child."));
        let graph = Analysis::build_for_graph(&snap);
        assert!(graph.states.is_empty());
        for (name, doc) in &an.plan.docs {
            assert_eq!(doc.source, graph.plan.docs[name].source);
            assert_eq!(doc.records, graph.plan.docs[name].records);
        }
        lint::run(&DiskSource, &snap, &an)
    };
    let expected = analyze();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4).map(|_| scope.spawn(analyze)).collect();
        for h in handles {
            assert_eq!(h.join().expect("worker"), expected);
        }
    });
}
