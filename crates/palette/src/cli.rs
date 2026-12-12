//! Command-line entry points that do not need the MCP server.
//!
//! Owns `palette check <project>` (read-only lint), `palette generate <project>`
//! (regenerates the indexes and staging documents) and `palette reflow <project>
//! [paths]` (rewraps the prose of the project's documents), and the graph reads
//! `palette search`, `palette related` and `palette read`. All resolve the project
//! without the root rules. `palette allow` and `palette revoke` grant and withdraw
//! the user's consent to run a project's executable module; no tool reaches them.
//! Entry points: [`check_args`], [`generate`], [`reflow`], [`search`], [`related`],
//! [`read`], [`allow`], [`revoke`].

use std::path::PathBuf;

use crate::docs::Snapshot;
use crate::lint::{self, Analysis, LintOptions, ModuleRun, Severity};
use crate::ops::{self, Ctx};
use crate::project::{Roots, canonical_dir};
use crate::vfs::DiskSource;

/// `palette check <project> [--run-modules] [--edit-check <mode>] [--link-check <mode>]`:
/// lints the project
/// and prints the findings; returns the exit code (1 on an error finding, 2 on a usage,
/// path or load error). Modules run when the user's consent allows them, or all of
/// them under `--run-modules`.
pub fn check_args(args: &[String]) -> i32 {
    let run_all = args.iter().any(|a| a == "--run-modules");
    let rest: Vec<String> = args
        .iter()
        .filter(|a| *a != "--run-modules")
        .cloned()
        .collect();
    let a = match parse_read_args(&rest, &["edit-check", "link-check"]) {
        Ok(a) if !a.json => a,
        Ok(_) => {
            eprintln!("palette check: unknown option `--json`");
            return 2;
        }
        Err(e) => {
            eprintln!("palette check: {e}");
            return 2;
        }
    };
    let [project] = a.positional.as_slice() else {
        eprintln!("palette check: give one project");
        return 2;
    };
    let mode = match crate::tools::edit_check_param(
        a.options
            .get("edit-check")
            .and_then(|v| v.last())
            .map(String::as_str),
    ) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("palette check: {}", e.message);
            return 2;
        }
    };
    let links = match crate::tools::link_check_param(
        a.options
            .get("link-check")
            .and_then(|v| v.last())
            .map(String::as_str),
    ) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("palette check: {}", e.message);
            return 2;
        }
    };
    let opts = LintOptions {
        edit_check: mode,
        link_check: links,
        modules: if run_all {
            ModuleRun::All
        } else {
            ModuleRun::Consented(crate::modules::consent_path())
        },
        paths: Vec::new(),
    };
    check_with(project, &opts)
}

/// Lints `project` with the default options and prints the findings; returns the
/// process exit code (1 on error).
pub fn check(project: &str) -> i32 {
    check_with(
        project,
        &LintOptions {
            modules: ModuleRun::Consented(crate::modules::consent_path()),
            ..LintOptions::default()
        },
    )
}

fn check_with(project: &str, opts: &LintOptions) -> i32 {
    // The command line accepts a relative path; the tools require an absolute one.
    let abs: PathBuf = std::env::current_dir().unwrap_or_default().join(project);
    let root: PathBuf = match canonical_dir(&abs.to_string_lossy()) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("palette check: {e}");
            return 2;
        }
    };
    let snap = match Snapshot::load(&DiskSource, &root) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("palette check: {e}");
            return 2;
        }
    };
    let an = Analysis::build(&snap);
    let findings = lint::run_with(&DiskSource, &snap, &an, opts);
    print!("{}", lint::to_text(&findings));
    i32::from(findings.iter().any(|f| f.severity == Severity::Error))
}

/// Regenerates every index and staging document of `project` under the same lock and
/// all-or-nothing transaction as the write tools, prints the paths it wrote, and returns
/// the process exit code (0 on success, 1 on error).
pub fn generate(project: &str) -> i32 {
    let abs: PathBuf = std::env::current_dir().unwrap_or_default().join(project);
    let root: PathBuf = match canonical_dir(&abs.to_string_lossy()) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("palette generate: {e}");
            return 1;
        }
    };
    // The command line resolves the project without the root rules: the project itself
    // is the only root.
    let ctx = Ctx::new(Roots {
        project_root: Some(root.clone()),
        extra_roots: Vec::new(),
    });
    match ops::generate(&ctx, &root.to_string_lossy()) {
        Ok(result) => {
            if let Some(m) = &result.message {
                println!("{m}");
            }
            for (file, action) in &result.files {
                println!("{action} {file}");
            }
            0
        }
        Err(e) => {
            eprintln!("palette generate: {e}");
            1
        }
    }
}

/// Rewraps the prose of the documents of `project` at 79 columns, or of those under
/// `paths` (project-relative files or folders), under the same lock and all-or-nothing
/// transaction as the write tools (indexes and staging regenerated from the rewrapped
/// text, the result linted, only changed files written). Prints the paths it wrote and
/// returns the process exit code (0 on success, 1 on error).
pub fn reflow(project: &str, paths: &[String]) -> i32 {
    let abs: PathBuf = std::env::current_dir().unwrap_or_default().join(project);
    let root: PathBuf = match canonical_dir(&abs.to_string_lossy()) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("palette reflow: {e}");
            return 1;
        }
    };
    let ctx = Ctx::new(Roots {
        project_root: Some(root.clone()),
        extra_roots: Vec::new(),
    });
    match ops::reflow::reflow(&ctx, &root.to_string_lossy(), paths) {
        Ok(result) => {
            if let Some(m) = &result.message {
                println!("{m}");
            }
            for (file, action) in &result.files {
                println!("{action} {file}");
            }
            0
        }
        Err(e) => {
            eprintln!("palette reflow: {e}");
            1
        }
    }
}

/// The options of a graph read: positional arguments, `--json`, and the values of
/// `--<name> <value>` options (a repeated option collects every value).
struct ReadArgs {
    positional: Vec<String>,
    json: bool,
    options: std::collections::BTreeMap<String, Vec<String>>,
}

fn parse_read_args(args: &[String], known: &[&str]) -> Result<ReadArgs, String> {
    let mut out = ReadArgs {
        positional: Vec::new(),
        json: false,
        options: Default::default(),
    };
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--json" {
            out.json = true;
        } else if let Some(name) = a.strip_prefix("--") {
            if !known.contains(&name) {
                return Err(format!("unknown option `{a}`"));
            }
            let Some(v) = args.get(i + 1) else {
                return Err(format!("`{a}` needs a value"));
            };
            out.options
                .entry(name.to_string())
                .or_default()
                .push(v.clone());
            i += 1;
        } else {
            out.positional.push(a.clone());
        }
        i += 1;
    }
    Ok(out)
}

fn project_ctx(project: &str) -> Result<(Ctx, String), String> {
    let abs: PathBuf = std::env::current_dir().unwrap_or_default().join(project);
    let root = canonical_dir(&abs.to_string_lossy()).map_err(|e| e.to_string())?;
    let ctx = Ctx::new(Roots {
        project_root: Some(root.clone()),
        extra_roots: Vec::new(),
    });
    Ok((ctx, root.to_string_lossy().into_owned()))
}

fn number(a: &ReadArgs, name: &str) -> Result<Option<usize>, String> {
    match a.options.get(name).and_then(|v| v.last()) {
        None => Ok(None),
        Some(v) => v
            .parse()
            .map(Some)
            .map_err(|_| format!("`--{name}` takes a number, not `{v}`")),
    }
}

fn print_value(
    cmd: &str,
    json: bool,
    v: crate::errors::Res<serde_json::Value>,
    text: fn(&serde_json::Value) -> String,
) -> i32 {
    match v {
        Ok(v) => {
            if json {
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            } else {
                print!("{}", text(&v));
            }
            0
        }
        Err(e) => {
            eprintln!("palette {cmd}: {e}");
            1
        }
    }
}

/// `palette search <project> <query...> [--kind k] [--family f] [--status s] [--limit n]
/// [--json]`; returns the exit code (2 on a usage error).
pub fn search(args: &[String]) -> i32 {
    let a = match parse_read_args(args, &["kind", "family", "status", "limit"]) {
        Ok(a) if a.positional.len() >= 2 => a,
        Ok(_) => {
            eprintln!("palette search: give the project and the words to look for");
            return 2;
        }
        Err(e) => {
            eprintln!("palette search: {e}");
            return 2;
        }
    };
    let (ctx, project) = match project_ctx(&a.positional[0]) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("palette search: {e}");
            return 1;
        }
    };
    let limit = match number(&a, "limit") {
        Ok(l) => l,
        Err(e) => {
            eprintln!("palette search: {e}");
            return 2;
        }
    };
    let p = crate::params::SearchParams {
        project,
        query: a.positional[1..].join(" "),
        kinds: a.options.get("kind").cloned(),
        families: a.options.get("family").cloned(),
        statuses: a.options.get("status").cloned(),
        limit,
    };
    print_value(
        "search",
        a.json,
        crate::tools::search_value(&ctx, p),
        crate::tools::search_text,
    )
}

/// `palette related <project> <node> [--edge k] [--depth n] [--json]`.
pub fn related(args: &[String]) -> i32 {
    let a = match parse_read_args(args, &["edge", "depth"]) {
        Ok(a) if a.positional.len() == 2 => a,
        Ok(_) => {
            eprintln!("palette related: give the project and one node");
            return 2;
        }
        Err(e) => {
            eprintln!("palette related: {e}");
            return 2;
        }
    };
    let (ctx, project) = match project_ctx(&a.positional[0]) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("palette related: {e}");
            return 1;
        }
    };
    let depth = match number(&a, "depth") {
        Ok(d) => d,
        Err(e) => {
            eprintln!("palette related: {e}");
            return 2;
        }
    };
    let p = crate::params::RelatedParams {
        project,
        node: a.positional[1].clone(),
        edges: a.options.get("edge").cloned(),
        depth,
    };
    print_value(
        "related",
        a.json,
        crate::tools::related_value(&ctx, p),
        crate::tools::related_text,
    )
}

/// `palette read <project> <node> [--as maintained|staged|both] [--json]`.
pub fn read(args: &[String]) -> i32 {
    let a = match parse_read_args(args, &["as"]) {
        Ok(a) if a.positional.len() == 2 => a,
        Ok(_) => {
            eprintln!("palette read: give the project and one node");
            return 2;
        }
        Err(e) => {
            eprintln!("palette read: {e}");
            return 2;
        }
    };
    let (ctx, project) = match project_ctx(&a.positional[0]) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("palette read: {e}");
            return 1;
        }
    };
    let p = crate::params::ReadParams {
        project,
        node: a.positional[1].clone(),
        view: a.options.get("as").and_then(|v| v.last().cloned()),
    };
    print_value(
        "read",
        a.json,
        crate::tools::read_value(&ctx, p),
        crate::tools::read_text,
    )
}

fn project_root(cmd: &str, project: &str) -> Result<PathBuf, i32> {
    let abs: PathBuf = std::env::current_dir().unwrap_or_default().join(project);
    canonical_dir(&abs.to_string_lossy()).map_err(|e| {
        eprintln!("palette {cmd}: {e}");
        1
    })
}

/// `palette allow <project> <module>`: records the user's consent to run the module as
/// its declaration and sources are now, and prints what was allowed.
pub fn allow(args: &[String]) -> i32 {
    let [project, name] = args else {
        eprintln!("palette allow: give the project and the module's name");
        return 2;
    };
    let root = match project_root("allow", project) {
        Ok(r) => r,
        Err(c) => return c,
    };
    let Some(path) = crate::modules::consent_path() else {
        eprintln!(
            "palette allow: no consent file can be found (set HOME, XDG_CONFIG_HOME or APPDATA)"
        );
        return 1;
    };
    let snap = match Snapshot::load(&DiskSource, &root) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("palette allow: {e}");
            return 1;
        }
    };
    let checks = crate::checks::Checks::read(&snap);
    let Some(module) = checks.modules.iter().find(|m| m.name == *name) else {
        eprintln!(
            "palette allow: the checks document declares no valid module `{name}`; declared: {}",
            checks
                .modules
                .iter()
                .map(|m| m.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        return 1;
    };
    let declaration = snap
        .single(crate::layout::Family::Checks)
        .and_then(|f| f.doc.as_ref())
        .and_then(|d| {
            let idx = d.headings.iter().position(|h| h.line == module.line)?;
            let h = &d.headings[idx];
            Some(
                (h.start..h.end)
                    .map(|i| d.src.text(i))
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        })
        .unwrap_or_default();
    match crate::modules::allow(&path, &root, module, declaration.trim_end()) {
        Ok(report) => {
            print!("{report}");
            0
        }
        Err(e) => {
            eprintln!("palette allow: {e}");
            1
        }
    }
}

/// `palette revoke <project> <module>`: withdraws the consent to run the module.
pub fn revoke(args: &[String]) -> i32 {
    let [project, name] = args else {
        eprintln!("palette revoke: give the project and the module's name");
        return 2;
    };
    let root = match project_root("revoke", project) {
        Ok(r) => r,
        Err(c) => return c,
    };
    let Some(path) = crate::modules::consent_path() else {
        eprintln!(
            "palette revoke: no consent file can be found (set HOME, XDG_CONFIG_HOME or APPDATA)"
        );
        return 1;
    };
    match crate::modules::revoke(&path, &root, name) {
        Ok(true) => {
            println!("revoked module `{name}` of {}", root.display());
            0
        }
        Ok(false) => {
            println!("module `{name}` of {} was not allowed", root.display());
            0
        }
        Err(e) => {
            eprintln!("palette revoke: {e}");
            1
        }
    }
}

/// `palette spdx <project> [--fix]`: lists every document whose license header is
/// missing or different and exits 1 when there is one; with `--fix`, adds or corrects
/// those headers and prints the files it wrote.
pub fn spdx(args: &[String]) -> i32 {
    let fix = args.iter().any(|a| a == "--fix");
    let rest: Vec<&String> = args.iter().filter(|a| *a != "--fix").collect();
    let [project] = rest.as_slice() else {
        eprintln!("palette spdx: give one project, and --fix to write");
        return 2;
    };
    let root = match project_root("spdx", project) {
        Ok(r) => r,
        Err(c) => return c,
    };
    let ctx = Ctx::new(Roots {
        project_root: Some(root.clone()),
        extra_roots: Vec::new(),
    });
    match ops::spdx::spdx(&ctx, &root.to_string_lossy(), fix, false) {
        Ok(r) => {
            for (file, action) in &r.files {
                if fix {
                    println!("{action} {file}");
                } else {
                    println!("{file}");
                }
            }
            i32::from(!fix && !r.files.is_empty())
        }
        Err(e) => {
            eprintln!("palette spdx: {e}");
            1
        }
    }
}
