//! A module for the tests: speaks palette-module-1 with the standard library alone,
//! and behaves as the file `module-mode` in the project says.

use std::io::Read;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args != ["palette-module-1"] {
        eprintln!("unexpected arguments {args:?}");
        std::process::exit(9);
    }
    let mode = std::fs::read_to_string("module-mode").unwrap_or_else(|_| "ok".to_string());
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("stdin");
    let finding = |rule: &str, severity: &str, file: &str, message: &str| {
        format!(
            "{{\"rule\": \"{rule}\", \"severity\": \"{severity}\", \"file\": \"{file}\", \"line\": 1, \"message\": \"{message}\"}}"
        )
    };
    match mode.trim() {
        "fail" => {
            eprintln!("boom");
            std::process::exit(3);
        }
        "sleep" => std::thread::sleep(std::time::Duration::from_secs(30)),
        "garbage" => {
            println!("not json");
            return;
        }
        "undeclared" => {
            println!(
                "{{\"findings\": [{}, {}]}}",
                finding("T1", "error", "docs/spec/thing.rst", "not declared"),
                finding("S103", "warning", "docs/spec/thing.rst", "declared")
            );
            return;
        }
        _ => {}
    }
    let nodes = input.matches("\"kind\":\"section\"").count();
    let secret = std::env::vars().any(|(k, _)| k == "PALETTE_TEST_SECRET");
    let protocol = input.contains("\"protocol\":\"palette-module-1\"");
    let mut findings = vec![finding(
        "S101",
        "warning",
        "docs/spec/thing.rst",
        &format!("sections {nodes}; protocol {protocol}; secret {secret}"),
    )];
    if input.contains("MODULE-STOP") {
        findings.push(finding("S102", "error", "docs/spec/thing.rst", "stop"));
    }
    println!("{{\"findings\": [{}]}}", findings.join(", "));
}
