//! A project's executable modules: the user's consent to run them, and running one.
//!
//! Owns the consent store (outside every repository, in the user's configuration
//! folder), the digest of a module's sources the consent is tied to, the module
//! protocol (`palette-module-1`: palette's view of the project on standard input,
//! findings on standard output), and the timeout. Granting and revoking consent are
//! the user's commands only; no tool reaches [`allow`] or [`revoke`].
//! Entry points: [`consent_path`], [`consent_for`], [`allow`], [`revoke`], [`run`].

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::checks::Module;
use crate::lint::Severity;

/// The protocol a module speaks; passed as its single argument.
pub const PROTOCOL: &str = "palette-module-1";

/// The consent file: `$XDG_CONFIG_HOME/palette/consent`, else
/// `~/.config/palette/consent` (Linux, macOS), or `%APPDATA%\palette\consent`
/// (Windows). `None` when the environment names no such folder.
pub fn consent_path() -> Option<PathBuf> {
    let var = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if cfg!(windows) {
        return var("APPDATA").map(|d| d.join("palette").join("consent"));
    }
    var("XDG_CONFIG_HOME")
        .or_else(|| var("HOME").map(|h| h.join(".config")))
        .map(|d| d.join("palette").join("consent"))
}

/// One consent: a project, a module, and the digests of its declaration and sources
/// when the user allowed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Consent {
    /// Canonical project root.
    pub project: String,
    /// Module name.
    pub module: String,
    /// Digest of the module's declaration.
    pub declaration: String,
    /// Digest of the files under its `Source` paths.
    pub sources: String,
}

/// Reads the consent file; a missing or unreadable file holds no consent.
pub fn load(path: &Path) -> Vec<Consent> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    v["entries"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|e| {
                    Some(Consent {
                        project: e["project"].as_str()?.to_string(),
                        module: e["module"].as_str()?.to_string(),
                        declaration: e["declaration"].as_str()?.to_string(),
                        sources: e["sources"].as_str()?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn save(path: &Path, entries: &[Consent]) -> Result<(), String> {
    let list: Vec<Value> = entries
        .iter()
        .map(|c| {
            json!({
                "project": c.project,
                "module": c.module,
                "declaration": c.declaration,
                "sources": c.sources,
            })
        })
        .collect();
    let text =
        serde_json::to_string_pretty(&json!({ "entries": list })).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("writing {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("writing {}: {e}", path.display()))
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> std::io::Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        let meta = std::fs::symlink_metadata(&p)?;
        if meta.is_dir() {
            walk(root, &p, out)?;
        } else {
            out.push((crate::util::rel_slash(root, &p), p));
        }
    }
    Ok(())
}

/// The digest of the files under `module`'s `Source` paths: for each file in sorted
/// path order, its project-relative path and its bytes (a symbolic link's target
/// text); a path that does not exist counts as its absence.
pub fn sources_digest(root: &Path, module: &Module) -> Result<String, String> {
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    let mut missing: Vec<String> = Vec::new();
    for s in &module.sources {
        let p = s.split('/').fold(root.to_path_buf(), |a, c| a.join(c));
        match std::fs::symlink_metadata(&p) {
            Ok(m) if m.is_dir() => {
                walk(root, &p, &mut files).map_err(|e| format!("reading {}: {e}", p.display()))?
            }
            Ok(_) => files.push((s.clone(), p)),
            Err(_) => missing.push(s.clone()),
        }
    }
    files.sort();
    files.dedup();
    let mut h = Sha256::new();
    for (rel, p) in &files {
        let meta = std::fs::symlink_metadata(p).map_err(|e| format!("reading {rel}: {e}"))?;
        let bytes = if meta.file_type().is_symlink() {
            std::fs::read_link(p)
                .map(|t| t.to_string_lossy().into_owned().into_bytes())
                .map_err(|e| format!("reading {rel}: {e}"))?
        } else {
            std::fs::read(p).map_err(|e| format!("reading {rel}: {e}"))?
        };
        h.update(rel.as_bytes());
        h.update([0u8]);
        h.update((bytes.len() as u64).to_le_bytes());
        h.update(&bytes);
    }
    for m in &missing {
        h.update(b"missing\0");
        h.update(m.as_bytes());
        h.update([0u8]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Why `module` of the project at `root` may not run under the consent file at `path`,
/// or `Ok` when an entry names the project, the module, and the digests of its
/// declaration and sources as they are now.
pub fn consent_for(path: Option<&Path>, root: &Path, module: &Module) -> Result<(), String> {
    let allow_hint = format!(
        "run `palette allow {} {}` after reading its declaration and sources",
        root.display(),
        module.name
    );
    let Some(path) = path else {
        return Err(format!(
            "no consent file can be found (no HOME, XDG_CONFIG_HOME or APPDATA); {allow_hint}"
        ));
    };
    let project = root.to_string_lossy();
    let entries = load(path);
    let Some(entry) = entries
        .iter()
        .find(|c| c.project == project && c.module == module.name)
    else {
        return Err(format!("the user has not allowed it; {allow_hint}"));
    };
    let sources = sources_digest(root, module)?;
    if entry.declaration != module.digest || entry.sources != sources {
        return Err(format!(
            "its declaration or sources changed since the user allowed it; {allow_hint} again"
        ));
    }
    Ok(())
}

/// Records consent for `module` of the project at `root` in the file at `path`,
/// replacing an earlier entry for the same project and module; returns what was
/// recorded, for the user to read.
pub fn allow(
    path: &Path,
    root: &Path,
    module: &Module,
    declaration: &str,
) -> Result<String, String> {
    let sources = sources_digest(root, module)?;
    let project = root.to_string_lossy().into_owned();
    let mut entries = load(path);
    entries.retain(|c| !(c.project == project && c.module == module.name));
    entries.push(Consent {
        project: project.clone(),
        module: module.name.clone(),
        declaration: module.digest.clone(),
        sources: sources.clone(),
    });
    save(path, &entries)?;
    Ok(format!(
        "allowed module `{}` of {project}\n\ndeclaration:\n{declaration}\n\nsources: {}\nsources digest: {sources}\nconsent file: {}\n\nA change to the declaration or to a file under these sources ends this consent.\n",
        module.name,
        module.sources.join(", "),
        path.display()
    ))
}

/// Removes the consent for module `name` of the project at `root`; returns whether
/// there was one.
pub fn revoke(path: &Path, root: &Path, name: &str) -> Result<bool, String> {
    let project = root.to_string_lossy().into_owned();
    let mut entries = load(path);
    let before = entries.len();
    entries.retain(|c| !(c.project == project && c.module == name));
    if entries.len() == before {
        return Ok(false);
    }
    save(path, &entries)?;
    Ok(true)
}

/// One finding a module reported, checked against the protocol.
#[derive(Clone, Debug)]
pub struct Reported {
    /// Rule id.
    pub rule: String,
    /// Severity.
    pub severity: Severity,
    /// Project-relative file.
    pub file: String,
    /// 1-based line.
    pub line: usize,
    /// Message.
    pub message: String,
}

/// What a run produced: the findings that follow the protocol, and why each of the
/// others, or the run as a whole, failed.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    /// Findings to report.
    pub findings: Vec<Reported>,
    /// Failures of the module, each a P023.
    pub failures: Vec<String>,
}

fn tail(bytes: &[u8]) -> String {
    let s = String::from_utf8_lossy(bytes);
    let s = s.trim();
    let start = s.len().saturating_sub(400);
    let start = (start..=s.len())
        .find(|i| s.is_char_boundary(*i))
        .unwrap_or(s.len());
    s[start..].to_string()
}

/// Runs `module`'s program at `program` in `root` with `input` on its standard input,
/// an environment of `PATH` and `HOME` only (and, on Windows, `SystemRoot`, which a
/// process needs to start), and reads its findings.
pub fn run(module: &Module, root: &Path, program: &Path, input: &str) -> Outcome {
    let mut cmd = Command::new(program);
    cmd.arg(PROTOCOL)
        .current_dir(root)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let keep: &[&str] = if cfg!(windows) {
        &["PATH", "HOME", "SystemRoot"]
    } else {
        &["PATH", "HOME"]
    };
    for k in keep {
        if let Some(v) = std::env::var_os(k) {
            cmd.env(k, v);
        }
    }
    let fail = |m: String| Outcome {
        findings: Vec::new(),
        failures: vec![m],
    };
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return fail(format!("cannot start `{}`: {e}", module.program)),
    };
    let mut stdin = child.stdin.take();
    let input = input.as_bytes().to_vec();
    let writer = std::thread::spawn(move || {
        if let Some(s) = stdin.as_mut() {
            let _ = s.write_all(&input);
        }
        drop(stdin);
    });
    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = out_pipe.as_mut() {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });
    let err_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = err_pipe.as_mut() {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if started.elapsed() >= module.timeout => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => return fail(format!("waiting for the module: {e}")),
        }
    };
    let _ = writer.join();
    let stdout = reader.join().unwrap_or_default();
    let stderr = err_reader.join().unwrap_or_default();
    let Some(status) = status else {
        return fail(format!(
            "it ran longer than its timeout of {} s and was stopped",
            module.timeout.as_secs()
        ));
    };
    if !status.success() {
        return fail(format!("it exited with {status}: {}", tail(&stderr)));
    }
    parse_output(module, &stdout)
}

/// Reads a module's standard output.
pub fn parse_output(module: &Module, stdout: &[u8]) -> Outcome {
    let mut out = Outcome::default();
    let v: Value = match serde_json::from_slice(stdout) {
        Ok(v) => v,
        Err(e) => {
            out.failures.push(format!(
                "its output is not one JSON object (`{{\"findings\": [...]}}`): {e}"
            ));
            return out;
        }
    };
    let Some(list) = v.get("findings").and_then(Value::as_array) else {
        out.failures
            .push("its output has no `findings` array".to_string());
        return out;
    };
    for (i, f) in list.iter().enumerate() {
        let rule = f["rule"].as_str().unwrap_or("");
        let severity = match f["severity"].as_str() {
            Some("error") => Some(Severity::Error),
            Some("warning") => Some(Severity::Warning),
            _ => None,
        };
        let file = f["file"].as_str();
        let line = f["line"].as_u64().filter(|l| *l >= 1);
        let message = f["message"].as_str();
        match (severity, file, line, message) {
            (Some(severity), Some(file), Some(line), Some(message)) if !rule.is_empty() => {
                if !module.allows(rule) {
                    out.failures.push(format!(
                        "finding {} reports rule `{rule}`, which the module does not declare (Rules: {})",
                        i + 1,
                        module.rules.join("; ")
                    ));
                    continue;
                }
                out.findings.push(Reported {
                    rule: rule.to_string(),
                    severity,
                    file: file.trim_start_matches("./").to_string(),
                    line: line as usize,
                    message: message.to_string(),
                });
            }
            _ => out.failures.push(format!(
                "finding {} lacks `rule`, `severity` (error or warning), `file`, `line` (1 or more) or `message`",
                i + 1
            )),
        }
    }
    out
}
