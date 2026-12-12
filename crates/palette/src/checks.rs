//! The project's checks document: its settings, declarative rules and executable
//! modules, read once per snapshot.
//!
//! Owns parsing and validating the declarations; the problems it finds are rule P022.
//! Applying the declarative rules is in `lint::project`, running the modules in
//! `modules`. Entry point: [`Checks::read`].

use std::time::Duration;

use regex::Regex;

use crate::docs::Snapshot;
use crate::graph::section_digest;
use crate::layout::Family;
use crate::lint::Severity;
use crate::rst::{Doc, Field};
use crate::schema::split_entries;

/// How rule P021 checks a changeset's edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditCheck {
    /// An edit whose recorded base differs from its target's current digest.
    Base,
    /// The sentences of its current target that a replace edit drops.
    Sentences,
    /// `Base` for edits with a base, `Sentences` for the rest.
    Both,
    /// Nothing.
    Off,
}

impl EditCheck {
    /// The mode named `s`.
    pub fn parse(s: &str) -> Option<EditCheck> {
        match s.trim() {
            "base" => Some(EditCheck::Base),
            "sentences" => Some(EditCheck::Sentences),
            "both" => Some(EditCheck::Both),
            "off" => Some(EditCheck::Off),
            _ => None,
        }
    }

    /// The mode in force when nothing selects one.
    pub const DEFAULT: EditCheck = EditCheck::Both;
}

/// Which missing link targets rule P004 reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkCheck {
    /// Every missing target.
    All,
    /// Only a missing target inside a place a document family occupies, or inside
    /// `_palette/`: a check over a copy that holds only the documents.
    Documents,
}

impl LinkCheck {
    /// The mode named `s`.
    pub fn parse(s: &str) -> Option<LinkCheck> {
        match s.trim() {
            "all" => Some(LinkCheck::All),
            "documents" => Some(LinkCheck::Documents),
            _ => None,
        }
    }

    /// The mode in force when nothing selects one.
    pub const DEFAULT: LinkCheck = LinkCheck::All;
}

/// What a declarative rule tests.
#[derive(Clone, Debug)]
pub enum RuleTest {
    /// No prose line of a document of the rule's families may match.
    Forbid(Regex),
    /// Every document of the rule's families carries this header field, with one of
    /// the values when given.
    Require {
        /// The field name.
        field: String,
        /// The allowed values; any value when `None`.
        values: Option<Vec<String>>,
    },
}

/// A declarative rule.
#[derive(Clone, Debug)]
pub struct Rule {
    /// Its id (never starting with `P`).
    pub id: String,
    /// Its name.
    pub name: String,
    /// Severity of its findings.
    pub severity: Severity,
    /// The families it reads.
    pub families: Vec<Family>,
    /// What it tests.
    pub test: RuleTest,
    /// The finding's message.
    pub message: String,
}

/// An executable module.
#[derive(Clone, Debug)]
pub struct Module {
    /// Its name (the subsection title).
    pub name: String,
    /// The program, project-relative.
    pub program: String,
    /// The files and folders it is built from, project-relative.
    pub sources: Vec<String>,
    /// The rule ids, or prefixes of ids, it may report.
    pub rules: Vec<String>,
    /// How long it may run.
    pub timeout: Duration,
    /// What to tell the user when the program is not there.
    pub missing: Option<String>,
    /// 0-based line of its heading in the checks document.
    pub line: usize,
    /// The digest of its declaration (its subsection).
    pub digest: String,
}

impl Module {
    /// Whether the module may report rule `id`.
    pub fn allows(&self, id: &str) -> bool {
        self.rules.iter().any(|r| id.starts_with(r.as_str()))
    }
}

/// The license header the project's documents carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct License {
    /// The SPDX license expression.
    pub expression: String,
    /// The families whose documents carry it; every family placed at a project path
    /// when `None`.
    pub families: Option<Vec<Family>>,
    /// Whether the generated indexes carry it.
    pub indexes: bool,
}

/// The comment that opens a document: `.. SPDX-License-Identifier: <expression>`.
pub const SPDX_PREFIX: &str = ".. SPDX-License-Identifier:";

impl License {
    /// The header line.
    pub fn header(&self) -> String {
        format!("{SPDX_PREFIX} {}", self.expression)
    }
}

/// Checks that `expr` is an SPDX license expression: license identifiers (an optional
/// trailing `+`), `LicenseRef-` and `DocumentRef-...:LicenseRef-` references, `WITH`
/// an exception, `AND`, `OR` and parentheses.
pub fn valid_expression(expr: &str) -> Result<(), String> {
    let spaced = expr.replace('(', " ( ").replace(')', " ) ");
    let tokens: Vec<&str> = spaced.split_whitespace().collect();
    if tokens.is_empty() {
        return Err("the expression is empty".to_string());
    }
    let id_re = crate::util::re(
        r"^(?:DocumentRef-[A-Za-z0-9.\-]+:)?(?:LicenseRef-)?[A-Za-z0-9][A-Za-z0-9.\-]*\+?$",
    );
    let is_id = |t: &str| !matches!(t, "AND" | "OR" | "WITH" | "(" | ")") && id_re.is_match(t);
    fn or(t: &[&str], i: &mut usize, is_id: &dyn Fn(&str) -> bool) -> Result<(), String> {
        and(t, i, is_id)?;
        while t.get(*i) == Some(&"OR") {
            *i += 1;
            and(t, i, is_id)?;
        }
        Ok(())
    }
    fn and(t: &[&str], i: &mut usize, is_id: &dyn Fn(&str) -> bool) -> Result<(), String> {
        with(t, i, is_id)?;
        while t.get(*i) == Some(&"AND") {
            *i += 1;
            with(t, i, is_id)?;
        }
        Ok(())
    }
    fn with(t: &[&str], i: &mut usize, is_id: &dyn Fn(&str) -> bool) -> Result<(), String> {
        match t.get(*i) {
            Some(&"(") => {
                *i += 1;
                or(t, i, is_id)?;
                if t.get(*i) != Some(&")") {
                    return Err("a parenthesis is not closed".to_string());
                }
                *i += 1;
            }
            Some(id) if is_id(id) => *i += 1,
            Some(other) => return Err(format!("`{other}` is not a license identifier")),
            None => return Err("the expression ends where a license is expected".to_string()),
        }
        if t.get(*i) == Some(&"WITH") {
            *i += 1;
            match t.get(*i) {
                Some(id) if is_id(id) => *i += 1,
                _ => return Err("`WITH` is not followed by an exception identifier".to_string()),
            }
        }
        Ok(())
    }
    let mut i = 0;
    or(&tokens, &mut i, &is_id)?;
    match tokens.get(i) {
        None => Ok(()),
        Some(t) => Err(format!(
            "`{t}` follows a complete expression; join licenses with AND or OR (in upper case)"
        )),
    }
}

/// Families with their project paths and the 0-based line of each field.
pub type Placements = Vec<(Family, String, usize)>;
/// Problems of a declaration: `(0-based line, message)`.
pub type Problems = Vec<(usize, String)>;

/// The families the checks document's `Families` section places, each with its project
/// path and the 0-based line of its field, and the problems of the section's other
/// fields, for P022. A field naming no family, the checks family, `internal`, a path a
/// layout would refuse, or a path another listed family already takes is a problem.
pub fn families_of(doc: &Doc) -> (Placements, Problems) {
    let mut out: Vec<(Family, String, usize)> = Vec::new();
    let mut problems = Vec::new();
    let Some((idx, _)) = doc
        .headings_at(2)
        .find(|(_, h)| h.title.trim() == "Families")
    else {
        return (out, problems);
    };
    for f in doc.body_fields(idx) {
        let key = f.name.trim();
        let value = f.value.trim().trim_matches('`').trim();
        let Some(fam) = Family::from_key(key).filter(|fam| *fam != Family::Checks) else {
            problems.push((
                f.start,
                format!("`{key}` is not a family the Families section places; list rfc, adr, changeset, staging, design, spec, principles, glossary, contributing, backlog, phase, deliverable or state"),
            ));
            continue;
        };
        if value == "internal" {
            problems.push((
                f.start,
                format!("`{key}` is internal, so a checkout does not have it; list only families placed at a project path"),
            ));
            continue;
        }
        let path = match crate::layout::normalize_path(value, fam) {
            Ok(p) => p,
            Err(m) => {
                problems.push((f.start, format!("`{key}`: {m}")));
                continue;
            }
        };
        let shared_ok = |a: Family, b: Family| {
            matches!(
                (a, b),
                (Family::Phase, Family::Deliverable) | (Family::Deliverable, Family::Phase)
            )
        };
        if let Some((other, _, _)) = out
            .iter()
            .find(|(o, p, _)| *p == path && !shared_ok(*o, fam))
        {
            problems.push((
                f.start,
                format!("`{key}` and `{}` are both placed at `{path}`", other.key()),
            ));
            continue;
        }
        if out.iter().any(|(o, _, _)| *o == fam) {
            problems.push((f.start, format!("`{key}` is listed twice")));
            continue;
        }
        out.push((fam, path, f.start));
    }
    (out, problems)
}

/// The field lines of a `Families` section listing `families` in the order of
/// [`Family::ALL`], or `None.` for none.
fn families_lines(families: &[(Family, String)]) -> Vec<String> {
    let mut out: Vec<String> = Family::ALL
        .iter()
        .filter_map(|fam| {
            families
                .iter()
                .find(|(f, _)| f == fam)
                .map(|(f, p)| format!(":{}: {p}", f.key()))
        })
        .collect();
    if out.is_empty() {
        out.push("None.".to_string());
    }
    out
}

/// A new checks document for project `name`, dated `today`, whose `Families` section
/// lists `families` and whose other sections state `None.` (RFC-0006).
pub fn new_document(name: &str, today: &str, families: &[(Family, String)]) -> crate::text::Source {
    let title = format!("Checks — {name}");
    let mut lines = vec![
        title.clone(),
        "=".repeat(title.chars().count()),
        String::new(),
        ":Status: Maintained".to_string(),
        format!(":Date: {today}"),
        String::new(),
        "Families".to_string(),
        "--------".to_string(),
        String::new(),
    ];
    lines.extend(families_lines(families));
    for section in ["Settings", "Rules", "Modules", "License"] {
        lines.push(String::new());
        lines.push(section.to_string());
        lines.push("-".repeat(section.chars().count()));
        lines.push(String::new());
        lines.push("None.".to_string());
    }
    crate::text::Source::from_lines(&lines, crate::text::Eol::Lf)
}

/// `src` with its `Families` section's body replaced by the fields of `families`, or
/// the section inserted before the first other section when it has none; every other
/// line is kept (RFC-0006).
pub fn with_families(
    src: &crate::text::Source,
    families: &[(Family, String)],
) -> crate::text::Source {
    let doc = Doc::parse(src.clone());
    let mut out = src.clone();
    let body = families_lines(families);
    if let Some((_, h)) = doc
        .headings_at(2)
        .find(|(_, h)| h.title.trim() == "Families")
    {
        let mut new = vec![String::new()];
        new.extend(body);
        if h.body_end < src.len() {
            new.push(String::new());
        }
        out.splice(h.body_start..h.body_end, &new);
    } else {
        let at = doc
            .headings_at(2)
            .next()
            .map(|(_, h)| h.start)
            .unwrap_or(src.len());
        let mut new = vec![
            "Families".to_string(),
            "--------".to_string(),
            String::new(),
        ];
        new.extend(body);
        new.push(String::new());
        out.splice(at..at, &new);
    }
    out
}

/// The checks document as read.
#[derive(Clone, Debug, Default)]
pub struct Checks {
    /// Its project-relative path, when the document exists.
    pub rel: Option<String>,
    /// The `Edit check` setting.
    pub edit_check: Option<EditCheck>,
    /// The `Link check` setting.
    pub link_check: Option<LinkCheck>,
    /// The declarative rules that are valid.
    pub rules: Vec<Rule>,
    /// The modules that are valid.
    pub modules: Vec<Module>,
    /// The license setting, when it is valid and names an expression.
    pub license: Option<License>,
    /// The families the `Families` section places, with each field's line.
    pub families: Vec<(Family, String, usize)>,
    /// The line of the `Families` heading, when the section exists.
    pub families_line: Option<usize>,
    /// What is wrong with the declarations: `(0-based line, message)`, for P022.
    pub problems: Vec<(usize, String)>,
}

/// The default and the longest timeout of a module.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_TIMEOUT: Duration = Duration::from_secs(600);

fn field<'a>(fields: &'a [Field], name: &str) -> Option<&'a Field> {
    fields.iter().find(|f| f.name == name)
}

fn entries(value: &str) -> Vec<String> {
    split_entries(value)
        .into_iter()
        .flat_map(|e| {
            e.split(',')
                .map(|s| s.trim().to_string())
                .collect::<Vec<_>>()
        })
        .filter(|s| !s.is_empty())
        .collect()
}

/// Whether `id` is a project rule id: letters, digits and `-`, starting with a letter
/// other than `P`.
fn valid_id(id: &str) -> Result<(), String> {
    let first = id.chars().next().unwrap_or(' ');
    if !first.is_ascii_alphabetic() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(format!(
            "rule id `{id}` is not letters, digits and `-` starting with a letter"
        ));
    }
    if first.eq_ignore_ascii_case(&'p') {
        return Err(format!(
            "rule id `{id}` begins with `P`, which palette's own rules use; choose another letter"
        ));
    }
    Ok(())
}

/// A project-relative path: no leading `/`, no drive, no `..`, no backslash.
fn valid_rel(p: &str) -> bool {
    !p.is_empty()
        && !p.starts_with('/')
        && !p.contains('\\')
        && !p.contains(':')
        && !p.split('/').any(|c| c == "..")
}

impl Checks {
    /// Reads the checks document of `snap`; an absent document declares nothing.
    pub fn read(snap: &Snapshot) -> Checks {
        let Some(f) = snap.single(Family::Checks) else {
            return Checks::default();
        };
        let mut out = Checks {
            rel: Some(f.rel.clone()),
            ..Checks::default()
        };
        let Some(doc) = &f.doc else {
            return out;
        };
        let (families, problems) = families_of(doc);
        out.families = families;
        out.problems.extend(problems);
        out.families_line = doc
            .headings_at(2)
            .find(|(_, h)| h.title.trim() == "Families")
            .map(|(_, h)| h.line);
        for (idx, h) in doc.headings_at(2) {
            match h.title.trim() {
                "Settings" => out.settings(doc, idx),
                "Rules" => {
                    for c in doc.children(idx) {
                        out.rule(doc, c);
                    }
                }
                "Modules" => {
                    for c in doc.children(idx) {
                        out.module(doc, c);
                    }
                }
                "License" => out.license(doc, idx),
                _ => {}
            }
        }
        out
    }

    fn settings(&mut self, doc: &Doc, idx: usize) {
        if let Some(f) = field(&doc.body_fields(idx), "Edit check") {
            match EditCheck::parse(&f.value) {
                Some(m) => self.edit_check = Some(m),
                None => self.problems.push((
                    f.start,
                    format!(
                        "`:Edit check:` is `{}`; the modes are both, base, sentences and off",
                        f.value.trim()
                    ),
                )),
            }
        }
        if let Some(f) = field(&doc.body_fields(idx), "Link check") {
            match LinkCheck::parse(&f.value) {
                Some(m) => self.link_check = Some(m),
                None => self.problems.push((
                    f.start,
                    format!(
                        "`:Link check:` is `{}`; the modes are all and documents",
                        f.value.trim()
                    ),
                )),
            }
        }
    }

    fn license(&mut self, doc: &Doc, idx: usize) {
        let fields = doc.body_fields(idx);
        let line = doc.headings[idx].line;
        let Some(expr) = field(&fields, "Expression") else {
            if field(&fields, "Families").is_some() || field(&fields, "Indexes").is_some() {
                self.problems.push((
                    line,
                    "the License section sets Families or Indexes without an Expression"
                        .to_string(),
                ));
            }
            return;
        };
        let expression = expr.value.split_whitespace().collect::<Vec<_>>().join(" ");
        if let Err(m) = valid_expression(&expression) {
            self.problems.push((
                expr.start,
                format!("`{expression}` is not an SPDX license expression: {m}"),
            ));
            return;
        }
        let families = match field(&fields, "Families") {
            None => None,
            Some(f) => {
                let mut list = Vec::new();
                for key in entries(&f.value) {
                    match Family::from_key(&key) {
                        Some(fam) => list.push(fam),
                        None => {
                            self.problems.push((
                                f.start,
                                format!("the License section names `{key}`, which is not a family"),
                            ));
                            return;
                        }
                    }
                }
                Some(list)
            }
        };
        let indexes = match field(&fields, "Indexes").map(|f| (f.value.trim(), f.start)) {
            None | Some(("no", _)) => false,
            Some(("yes", _)) => true,
            Some((other, at)) => {
                self.problems
                    .push((at, format!("`:Indexes:` is `{other}`; use yes or no")));
                return;
            }
        };
        self.license = Some(License {
            expression,
            families,
            indexes,
        });
    }

    fn rule(&mut self, doc: &Doc, idx: usize) {
        let h = &doc.headings[idx];
        let (id, name) = match h.title.trim().split_once(' ') {
            Some((id, name)) => (id.to_string(), name.trim().to_string()),
            None => (h.title.trim().to_string(), String::new()),
        };
        let line = h.line;
        let bad = |msg: String, out: &mut Vec<(usize, String)>| out.push((line, msg));
        if let Err(m) = valid_id(&id) {
            bad(m, &mut self.problems);
            return;
        }
        if self.rules.iter().any(|r| r.id == id) {
            bad(
                format!("rule id `{id}` is declared twice"),
                &mut self.problems,
            );
            return;
        }
        let fields = doc.body_fields(idx);
        let severity = match field(&fields, "Severity").map(|f| f.value.trim()) {
            Some("error") => Severity::Error,
            Some("warning") => Severity::Warning,
            other => {
                bad(
                    format!(
                        "rule `{id}` has severity `{}`; use error or warning",
                        other.unwrap_or("")
                    ),
                    &mut self.problems,
                );
                return;
            }
        };
        let mut families = Vec::new();
        for key in entries(field(&fields, "Families").map_or("", |f| f.value.as_str())) {
            match Family::from_key(&key) {
                Some(fam) => families.push(fam),
                None => {
                    bad(
                        format!("rule `{id}` names `{key}`, which is not a family"),
                        &mut self.problems,
                    );
                    return;
                }
            }
        }
        if families.is_empty() {
            bad(format!("rule `{id}` names no family"), &mut self.problems);
            return;
        }
        let forbid = field(&fields, "Forbid");
        let require = field(&fields, "Require");
        let values = field(&fields, "Values").map(|f| entries(&f.value));
        let test = match (forbid, require) {
            (Some(f), None) => {
                if values.is_some() {
                    bad(
                        format!("rule `{id}` has Values without Require"),
                        &mut self.problems,
                    );
                    return;
                }
                match Regex::new(f.value.trim()) {
                    Ok(r) => RuleTest::Forbid(r),
                    Err(e) => {
                        self.problems.push((
                            f.start,
                            format!("rule `{id}`: the pattern does not compile: {e}"),
                        ));
                        return;
                    }
                }
            }
            (None, Some(r)) => RuleTest::Require {
                field: r.value.trim().to_string(),
                values,
            },
            _ => {
                bad(
                    format!("rule `{id}` needs exactly one of Forbid and Require"),
                    &mut self.problems,
                );
                return;
            }
        };
        let message = field(&fields, "Message")
            .map(|f| f.value.trim().to_string())
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| name.clone());
        self.rules.push(Rule {
            id,
            name,
            severity,
            families,
            test,
            message,
        });
    }

    fn module(&mut self, doc: &Doc, idx: usize) {
        let h = &doc.headings[idx];
        let name = h.title.trim().to_string();
        let line = h.line;
        if self.modules.iter().any(|m| m.name == name) {
            self.problems
                .push((line, format!("module `{name}` is declared twice")));
            return;
        }
        let fields = doc.body_fields(idx);
        let program = field(&fields, "Program")
            .map(|f| f.value.trim().trim_matches('`').to_string())
            .unwrap_or_default();
        if !valid_rel(&program) {
            self.problems.push((
                line,
                format!("module `{name}`: Program `{program}` is not a project-relative path"),
            ));
            return;
        }
        let sources: Vec<String> = field(&fields, "Source")
            .map(|f| entries(&f.value))
            .unwrap_or_default()
            .into_iter()
            .map(|s| s.trim_matches('`').trim_end_matches('/').to_string())
            .collect();
        if sources.is_empty() || !sources.iter().all(|s| valid_rel(s)) {
            self.problems.push((
                line,
                format!("module `{name}`: Source names no file or folder, or one that is not project-relative"),
            ));
            return;
        }
        let rules = field(&fields, "Rules")
            .map(|f| entries(&f.value))
            .unwrap_or_default();
        if rules.is_empty() {
            self.problems
                .push((line, format!("module `{name}` declares no rule id")));
            return;
        }
        for r in &rules {
            if let Err(m) = valid_id(r) {
                self.problems.push((line, format!("module `{name}`: {m}")));
                return;
            }
        }
        let timeout = match field(&fields, "Timeout") {
            None => DEFAULT_TIMEOUT,
            Some(f) => {
                let v = f.value.trim();
                let secs = v.strip_suffix('s').unwrap_or(v).trim().parse::<u64>();
                match secs {
                    Ok(n) if n > 0 && Duration::from_secs(n) <= MAX_TIMEOUT => {
                        Duration::from_secs(n)
                    }
                    _ => {
                        self.problems.push((
                            f.start,
                            format!("module `{name}`: Timeout `{v}` is not a number of seconds from 1 to 600 (`30 s`)"),
                        ));
                        return;
                    }
                }
            }
        };
        self.modules.push(Module {
            name,
            program,
            sources,
            rules,
            timeout,
            missing: field(&fields, "Missing").map(|f| f.value.trim().to_string()),
            line,
            digest: section_digest(doc, idx),
        });
    }

    /// The edit check mode in force: `over` when given, else the setting, else the
    /// default.
    pub fn mode(&self, over: Option<EditCheck>) -> EditCheck {
        over.or(self.edit_check).unwrap_or(EditCheck::DEFAULT)
    }

    /// The link check mode in force: `over` when given, else the setting, else the
    /// default.
    pub fn link_mode(&self, over: Option<LinkCheck>) -> LinkCheck {
        over.or(self.link_check).unwrap_or(LinkCheck::DEFAULT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_never_take_palettes_letter() {
        assert!(valid_id("S001").is_ok());
        assert!(valid_id("SALTY-1").is_ok());
        assert!(valid_id("P100").is_err());
        assert!(valid_id("p1").is_err());
        assert!(valid_id("1S").is_err());
        assert!(valid_id("S_1").is_err());
    }

    #[test]
    fn spdx_expressions_follow_the_grammar() {
        for ok in [
            "MIT",
            "GPL-2.0-only OR CC-BY-4.0",
            "Apache-2.0 WITH LLVM-exception",
            "(MIT AND BSD-3-Clause) OR GPL-2.0+",
            "LicenseRef-Proprietary",
            "DocumentRef-x:LicenseRef-y",
        ] {
            assert!(valid_expression(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "MIT or GPL-2.0",
            "MIT AND",
            "(MIT",
            "MIT GPL-2.0",
            "MIT WITH",
            "M I T",
        ] {
            assert!(valid_expression(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn paths_stay_inside_the_project() {
        assert!(valid_rel("tools/modules/palette"));
        assert!(!valid_rel("/usr/bin/x"));
        assert!(!valid_rel("../x"));
        assert!(!valid_rel("C:x"));
        assert!(!valid_rel("a\\b"));
    }

    #[test]
    fn a_module_allows_its_ids_and_their_prefixes() {
        let m = Module {
            name: "m".into(),
            program: "p".into(),
            sources: vec!["p".into()],
            rules: vec!["S1".into()],
            timeout: DEFAULT_TIMEOUT,
            missing: None,
            line: 0,
            digest: String::new(),
        };
        assert!(m.allows("S1"));
        assert!(m.allows("S101"));
        assert!(!m.allows("S201"));
    }
}
