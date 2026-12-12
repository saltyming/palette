//! The MCP server: tool registration, descriptions and result formatting.
//!
//! Owns the tool list (names, descriptions, annotations), running each tool on a
//! blocking thread, and the mapping of errors to `error.code` results. The tool logic
//! is in `tools` and `ops`. Entry points: [`PaletteServer`], [`read_only_tool_names`].

use rmcp::{
    RoleServer, ServerHandler,
    handler::server::{router::tool::ToolRouter, tool::ToolCallContext, wrapper::Parameters},
    model::{
        CallToolRequestParams, CallToolResult, Content, ListToolsResult, PaginatedRequestParams,
        ServerCapabilities, ServerInfo, Tool,
    },
    service::RequestContext,
    tool, tool_router,
};
use serde_json::json;

use palette::errors::{PalError, Res};
use palette::ops::{self, Ctx};
use palette::params::*;
use palette::tools;

/// The palette MCP server.
#[derive(Clone)]
pub struct PaletteServer {
    ctx: Ctx,
    tool_router: ToolRouter<Self>,
}

impl PaletteServer {
    /// A server with the given settings.
    pub fn new(ctx: Ctx) -> PaletteServer {
        PaletteServer {
            ctx,
            tool_router: Self::tool_router(),
        }
    }
}

fn ok_text(text: String) -> CallToolResult {
    CallToolResult::success(vec![Content::text(text)])
}

/// A structured error result carrying a stable `code` and a message that says how to fix it.
pub fn err_result(e: &PalError) -> CallToolResult {
    let body = serde_json::to_string_pretty(&json!({
        "error": { "code": e.code.as_str(), "message": e.message }
    }))
    .unwrap_or_else(|_| e.message.clone());
    CallToolResult::error(vec![Content::text(body)])
}

async fn blocking<F>(f: F) -> CallToolResult
where
    F: FnOnce() -> Res<String> + Send + 'static,
{
    match tokio::task::spawn_blocking(f).await {
        Ok(Ok(text)) => ok_text(text),
        Ok(Err(e)) => err_result(&e),
        Err(join) => err_result(&PalError::new(
            palette::errors::ErrCode::IoError,
            format!("the tool stopped unexpectedly: {join}"),
        )),
    }
}

#[tool_router]
impl PaletteServer {
    #[tool(
        description = "Checks the palette documents of one project against the house style, the templates and the project's own rules, and returns the findings, errors first. Input: `project` (absolute path of the project folder; without _palette/layout.rst the families are found from the documents themselves), optional `paths` (project-relative files or folders; only findings inside them are returned, but every rule still runs on the whole project so cross-file rules stay correct), optional `edit_check` (how rule P021 checks changeset edits for this call: both, base, sentences or off; default: the checks document's `Edit check`, else both). Output: JSON with `errors`, `warnings` and `findings`, each finding having `rule` (palette's P001 to P026, or a rule id the project's checks document declares or one of its modules reports), `severity` (error or warning), `file`, `line` and `message`. The project's executable modules run only when the user has allowed them with `palette allow`, for their declaration and sources as they are now; a module not allowed is reported as not run (P024). Changes nothing. Refuses a project outside the server's roots",
        annotations(read_only_hint = true)
    )]
    async fn palette_lint(
        &self,
        Parameters(p): Parameters<LintParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || tools::lint(&ctx, p)).await)
    }

    #[tool(
        description = "Summarizes a palette project or one record in under 4,000 characters, and says what it omitted. Input: `project`, optional `record` (such as RFC-0004). Without `record`: phases and their status, item counts by status, open questions, discrepancies, decisions not yet graduated to a record, and the lint error count. With `record`: its header, the records that link to it, its dependency closure, what supersedes it (with the part when partial) and what amends it, its pending changeset edits and the staging documents they affect. Changes nothing. Refuses an unknown record (`not_found`).",
        annotations(read_only_hint = true)
    )]
    async fn palette_status(
        &self,
        Parameters(p): Parameters<StatusParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || tools::status(&ctx, p)).await)
    }

    #[tool(
        description = "Returns where each of the fourteen document families lives in one project: its placement (`internal` or a project path) and its resolved absolute path, plus the `checker` setting and any problems in layout.rst. Input: `project`. Changes nothing. Refuses a project without _palette/layout.rst (`no_layout`).",
        annotations(read_only_hint = true)
    )]
    async fn palette_layout(
        &self,
        Parameters(p): Parameters<LayoutParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || tools::layout(&ctx, p)).await)
    }

    #[tool(
        description = "Returns the text of a document template embedded in this server, which is the schema the lint checks against (a value written `a | b | c` allows exactly those tokens; `<...>` is text the author supplies; a value followed by ` — <...>` takes free text after the dash). Input: `family`, one of backlog, phase, deliverable, state, rfc, adr, changeset, design, spec, principles, glossary, layout, house-style, rubrics. Needs no project. Changes nothing. Refuses `staging` (generated, no template) and unknown names.",
        annotations(read_only_hint = true)
    )]
    async fn palette_template(
        &self,
        Parameters(p): Parameters<TemplateParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        Ok(blocking(move || tools::template(p)).await)
    }

    #[tool(
        description = "Searches a project's documents by the words of a question and returns the nodes that hold them, best first. Nodes are documents, sections, records, changeset edits, backlog items, state entries and glossary terms, built from the documents on each call (staging from the accepted changesets as they apply now). A node scores by each query word it holds in its title (weight 3), its summary (2) and its own text (1), each word weighted by how few nodes hold it; no language model or embedding is used, so ask again with other words when a result is missing. A staging node whose text equals the maintained one is not listed twice. Input: `project`, `query`, optional `kinds` (document, section, record, edit, item, entry, term), `families` (rfc, adr, changeset, staging, design, spec, principles, glossary, contributing, backlog, state, phase, deliverable), `statuses`, `limit` (default 20, at most 200). Output: JSON `results`, each with `id` (pass it to palette_related or palette_read), `kind`, `title`, `file`, `line`, `family`, `status`, `summary` (`text` and `stale`, or null) and `score`. Changes nothing.",
        annotations(read_only_hint = true)
    )]
    async fn palette_search(
        &self,
        Parameters(p): Parameters<SearchParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || tools::search(&ctx, p)).await)
    }

    #[tool(
        description = "Returns what bears on one node of a project's documents: the nodes its edges reach, in either direction, to the depth asked. Edge kinds: contains (a document or section holds a section, item, entry, term or edit), depends, supersedes (the note says `in part:` for a partial one), related, amends, within, changes (a record's `Changes` names a section), edits (a record owns a changeset edit), targets (an edit's target section), links (a hyperlink), cites (text names a record, item or state entry), defines (the section a glossary term's `Defined:` link names), uses (text names a glossary term), staged-from (a staging section and the maintained one). Input: `project`, `node` (a record `RFC-0001`, an item `B-1`, a state entry `D-1`, a document path, `<path>#<section path>` with parent titles joined by ` / `, a section path alone when it is unique, `term:<name>`, or an `id` palette_search returned), optional `edges` (kinds to follow; every kind when omitted), `depth` (default 1, at most 5). Output: JSON `node` and `related`, each related node with `edge`, `direction` (out or in), `from` (the node it was reached from), `depth`, an optional `note`, and its title, location and summary. Changes nothing. Refuses an unknown node (`not_found`).",
        annotations(read_only_hint = true)
    )]
    async fn palette_related(
        &self,
        Parameters(p): Parameters<RelatedParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || tools::related(&ctx, p)).await)
    }

    #[tool(
        description = "Reads one node's text: a document or section as maintained (the file as it stands) and as staged (with every accepted changeset applied), or both; any other node as written. Input: `project`, `node` (as for palette_related), optional `as` (maintained, staged or both; default both). Output: JSON with the node's `id`, `kind`, `title`, `file`, `line`, `summary`, then `maintained` and `staged` (null when the node does not exist in that view) and a `note` that says why one is missing or the same. Changes nothing. Refuses an unknown node (`not_found`).",
        annotations(read_only_hint = true)
    )]
    async fn palette_read(
        &self,
        Parameters(p): Parameters<ReadParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || tools::read(&ctx, p)).await)
    }

    #[tool(
        description = "Sets a project up for palette: creates _palette/, _palette/.gitignore (containing `*`), layout.rst from the given placements, and empty backlog and state documents at their resolved locations (an existing backlog or state file is kept). Input: `project`, optional `name` (default: the folder name), `placements` (family to `internal` or a project-relative path; omitted families are internal), `checker` (default none), `dry_run`. Fails with `already_initialized` when a layout exists. Runs as one transaction: does not take the project lock (the folder does not exist yet); parses every file it will change and fails with `parse_error` (naming the file and line) without changing anything when one does not parse; changes only the lines the operation concerns and keeps each file's line endings; regenerates the record and changeset indexes and the staging documents it affects; lints the files it touched and fails with `invariant_violation`, changing nothing, if the result would contain a lint error; then writes every changed file through a temporary sibling and a rename, and restores every file if any step fails (`conflict` if a file changed after it was read). With dry_run true it returns the same diff and writes nothing. Returns JSON with the unified diff of every file it changed (or would change), the file list and the identifiers it allocated. Refuses a project outside the server's project root and extra roots (`outside_roots`), a project without _palette/layout.rst (`no_layout`), and any path that contains `..` or a symbolic link.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn palette_init(
        &self,
        Parameters(p): Parameters<InitParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || ops::init::init(&ctx, p).map(|r| r.to_json())).await)
    }

    #[tool(
        description = "Moves one document family to a new placement: moves its files, rewrites every link to them and every relative link inside them, and updates layout.rst. Input: `project`, `family`, `placement` (`internal` or a project-relative folder; a `.rst` file for backlog, state, principles and glossary), `confirmed_by_user` (must be true: the move changes who can see the documents, so ask the user first), `dry_run`. Only palette documents are rewritten; links from other files (a README, source code) are not. Refuses without confirmed_by_user, a destination that already holds a file, a placement outside the project or inside _palette/, a move after which a changeset's target would no longer be one a changeset may edit (outside the document root, inside the staging folder or another family's folder, or with a mirror that takes a reserved mirror's place) and a move while a changeset cannot be read: `invariant_violation` listing `<record>: <target>` or `<record>: unreadable`, before any file moves. Runs as one transaction: takes the per-project lock (waits at most 10 seconds, else fails with `locked`); parses every file it will change and fails with `parse_error` (naming the file and line) without changing anything when one does not parse; changes only the lines the operation concerns and keeps each file's line endings; regenerates the record and changeset indexes and the staging documents it affects; lints the files it touched and fails with `invariant_violation`, changing nothing, if the result would contain a lint error; then writes every changed file through a temporary sibling and a rename, and restores every file if any step fails (`conflict` if a file changed after it was read). With dry_run true it returns the same diff and writes nothing. Returns JSON with the unified diff of every file it changed (or would change), the file list and the identifiers it allocated. Refuses a project outside the server's project root and extra roots (`outside_roots`), a project without _palette/layout.rst (`no_layout`), and any path that contains `..` or a symbolic link.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn palette_layout_set(
        &self,
        Parameters(p): Parameters<LayoutSetParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || ops::init::layout_set(&ctx, p).map(|r| r.to_json())).await)
    }

    #[tool(
        description = "Adds a backlog item with status `proposed` and returns its identifier `B-<n>`. Input: `project`, `title`, `type` (feature, bug, refinement, tech-debt, test, spec-gap, rule-gap, chore), `source` (`user`, `phase-<N> close`, or a record or discrepancy identifier), optional `priority_signal` (none, high, medium, low, blocked, decision-gate; default none), `depends` (item identifiers), `body` (one or two lines: what it is and why it matters), `dry_run`. Refuses values outside the template's allowed values and dependencies on items that do not exist. Runs as one transaction: takes the per-project lock (waits at most 10 seconds, else fails with `locked`); parses every file it will change and fails with `parse_error` (naming the file and line) without changing anything when one does not parse; changes only the lines the operation concerns and keeps each file's line endings; regenerates the record and changeset indexes and the staging documents it affects; lints the files it touched and fails with `invariant_violation`, changing nothing, if the result would contain a lint error; then writes every changed file through a temporary sibling and a rename, and restores every file if any step fails (`conflict` if a file changed after it was read). With dry_run true it returns the same diff and writes nothing. Returns JSON with the unified diff of every file it changed (or would change), the file list and the identifiers it allocated. Refuses a project outside the server's project root and extra roots (`outside_roots`), a project without _palette/layout.rst (`no_layout`), and any path that contains `..` or a symbolic link.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn palette_backlog_add(
        &self,
        Parameters(p): Parameters<BacklogAddParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || ops::backlog::backlog_add(&ctx, p).map(|r| r.to_json())).await)
    }

    #[tool(
        description = "Changes fields of one backlog item. Input: `project`, `item` (B-<n>), any of `title`, `type`, `source`, `priority_signal`, `depends` (replaces the list), `body`, `status`, `outcome`, `dry_run`. Status moves only proposed → approved → in-phase-<N> → done, or to dropped from any status; in-phase-<N> requires phase <N> to be active. Refuses any other status move (`invariant_violation`). Item status is recorded only here. Runs as one transaction: takes the per-project lock (waits at most 10 seconds, else fails with `locked`); parses every file it will change and fails with `parse_error` (naming the file and line) without changing anything when one does not parse; changes only the lines the operation concerns and keeps each file's line endings; regenerates the record and changeset indexes and the staging documents it affects; lints the files it touched and fails with `invariant_violation`, changing nothing, if the result would contain a lint error; then writes every changed file through a temporary sibling and a rename, and restores every file if any step fails (`conflict` if a file changed after it was read). With dry_run true it returns the same diff and writes nothing. Returns JSON with the unified diff of every file it changed (or would change), the file list and the identifiers it allocated. Refuses a project outside the server's project root and extra roots (`outside_roots`), a project without _palette/layout.rst (`no_layout`), and any path that contains `..` or a symbolic link.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn palette_backlog_update(
        &self,
        Parameters(p): Parameters<BacklogUpdateParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || ops::backlog::backlog_update(&ctx, p).map(|r| r.to_json())).await)
    }

    #[tool(
        description = "Opens the next phase: creates phase-<N>/phase.rst from the goal, reason, assumptions and exit criteria, adds the phase to the backlog as `active`, and moves the given approved items to in-phase-<N>. Input: `project`, `title`, `goal`, `reason`, `exit_criteria` (at least one outcome a person can check), optional `assumptions` (each with its risk if wrong) and `items`, `dry_run`. Returns `phase-<N>`. Several phases may be active at once; fails when an item is not approved. Runs as one transaction: takes the per-project lock (waits at most 10 seconds, else fails with `locked`); parses every file it will change and fails with `parse_error` (naming the file and line) without changing anything when one does not parse; changes only the lines the operation concerns and keeps each file's line endings; regenerates the record and changeset indexes and the staging documents it affects; lints the files it touched and fails with `invariant_violation`, changing nothing, if the result would contain a lint error; then writes every changed file through a temporary sibling and a rename, and restores every file if any step fails (`conflict` if a file changed after it was read). With dry_run true it returns the same diff and writes nothing. Returns JSON with the unified diff of every file it changed (or would change), the file list and the identifiers it allocated. Refuses a project outside the server's project root and extra roots (`outside_roots`), a project without _palette/layout.rst (`no_layout`), and any path that contains `..` or a symbolic link.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn palette_phase_open(
        &self,
        Parameters(p): Parameters<PhaseOpenParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || ops::backlog::phase_open(&ctx, p).map(|r| r.to_json())).await)
    }

    #[tool(
        description = "Writes the deliverable of one backlog item in an active phase and links it from the item. Input: `project`, `item` (in an active phase), `title`, `what_and_why`, `done_when` (at least one outcome a person can check, stated against the contract), optional `not_this` and `implementation_reference`, `dry_run`. The file is deliverable-<n>-<slug>.rst where <n> is the item number. Refuses an item that already has a deliverable and an item outside an active phase. Runs as one transaction: takes the per-project lock (waits at most 10 seconds, else fails with `locked`); parses every file it will change and fails with `parse_error` (naming the file and line) without changing anything when one does not parse; changes only the lines the operation concerns and keeps each file's line endings; regenerates the record and changeset indexes and the staging documents it affects; lints the files it touched and fails with `invariant_violation`, changing nothing, if the result would contain a lint error; then writes every changed file through a temporary sibling and a rename, and restores every file if any step fails (`conflict` if a file changed after it was read). With dry_run true it returns the same diff and writes nothing. Returns JSON with the unified diff of every file it changed (or would change), the file list and the identifiers it allocated. Refuses a project outside the server's project root and extra roots (`outside_roots`), a project without _palette/layout.rst (`no_layout`), and any path that contains `..` or a symbolic link.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn palette_deliverable_create(
        &self,
        Parameters(p): Parameters<DeliverableCreateParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || ops::backlog::deliverable_create(&ctx, p).map(|r| r.to_json())).await)
    }

    #[tool(
        description = "Changes sections of an existing deliverable in an active phase; sections not given are kept. Input: `project`, `item`, any of `title`, `what_and_why`, `done_when`, `not_this`, `implementation_reference`, `dry_run`. Refuses an item without a deliverable and an item outside an active phase. Runs as one transaction: takes the per-project lock (waits at most 10 seconds, else fails with `locked`); parses every file it will change and fails with `parse_error` (naming the file and line) without changing anything when one does not parse; changes only the lines the operation concerns and keeps each file's line endings; regenerates the record and changeset indexes and the staging documents it affects; lints the files it touched and fails with `invariant_violation`, changing nothing, if the result would contain a lint error; then writes every changed file through a temporary sibling and a rename, and restores every file if any step fails (`conflict` if a file changed after it was read). With dry_run true it returns the same diff and writes nothing. Returns JSON with the unified diff of every file it changed (or would change), the file list and the identifiers it allocated. Refuses a project outside the server's project root and extra roots (`outside_roots`), a project without _palette/layout.rst (`no_layout`), and any path that contains `..` or a symbolic link.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn palette_deliverable_update(
        &self,
        Parameters(p): Parameters<DeliverableUpdateParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || ops::backlog::deliverable_update(&ctx, p).map(|r| r.to_json())).await)
    }

    #[tool(
        description = "Closes an active phase: gives every item in it a result (`done` with an outcome pointer, or `dropped`), records new proposed items, marks the phase `closed` in the backlog, and removes the state pointers of graduated decisions; the phase and deliverable files stay as the record of what was approved. Input: `project`, `phase`, `items` (item, result, outcome), optional `new_items` (title, type, priority_signal, body), `dry_run`. Returns the identifiers of the new items. Refuses a phase that is not active and any item of the phase without a result. Runs as one transaction: takes the per-project lock (waits at most 10 seconds, else fails with `locked`); parses every file it will change and fails with `parse_error` (naming the file and line) without changing anything when one does not parse; changes only the lines the operation concerns and keeps each file's line endings; regenerates the record and changeset indexes and the staging documents it affects; lints the files it touched and fails with `invariant_violation`, changing nothing, if the result would contain a lint error; then writes every changed file through a temporary sibling and a rename, and restores every file if any step fails (`conflict` if a file changed after it was read). With dry_run true it returns the same diff and writes nothing. Returns JSON with the unified diff of every file it changed (or would change), the file list and the identifiers it allocated. Refuses a project outside the server's project root and extra roots (`outside_roots`), a project without _palette/layout.rst (`no_layout`), and any path that contains `..` or a symbolic link.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn palette_phase_close(
        &self,
        Parameters(p): Parameters<PhaseCloseParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || ops::backlog::phase_close(&ctx, p).map(|r| r.to_json())).await)
    }

    #[tool(
        description = "Adds an entry to the state document and stamps its Updated date: a decision (`text`, `source` who decided, `target` where it will be written), an open question (`text`, `affects`, optional `proposal` with `proposal_by`) or a discrepancy (`text`, `evidence` static, build or runtime, optional `date`). Input also has `project`, `kind` (decision, question, discrepancy), `dry_run`. Returns D-<n>, Q-<n> or X-<n>. One entry is one bullet; keep it to one line of substance. Runs as one transaction: takes the per-project lock (waits at most 10 seconds, else fails with `locked`); parses every file it will change and fails with `parse_error` (naming the file and line) without changing anything when one does not parse; changes only the lines the operation concerns and keeps each file's line endings; regenerates the record and changeset indexes and the staging documents it affects; lints the files it touched and fails with `invariant_violation`, changing nothing, if the result would contain a lint error; then writes every changed file through a temporary sibling and a rename, and restores every file if any step fails (`conflict` if a file changed after it was read). With dry_run true it returns the same diff and writes nothing. Returns JSON with the unified diff of every file it changed (or would change), the file list and the identifiers it allocated. Refuses a project outside the server's project root and extra roots (`outside_roots`), a project without _palette/layout.rst (`no_layout`), and any path that contains `..` or a symbolic link.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn palette_state_record(
        &self,
        Parameters(p): Parameters<StateRecordParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || ops::state::state_record(&ctx, p).map(|r| r.to_json())).await)
    }

    #[tool(
        description = "Resolves a state entry. A decision `graduated` (with `written`: the record identifier or project path it was written into) becomes a one-line pointer; a question `answered` (with `answer`, `source`, `target`) becomes a new decision and returns its D-<n>; a question `withdrawn` or a discrepancy `fixed` is removed. Input also has `project`, `id` (D-<n>, Q-<n> or X-<n>), `dry_run`. Refuses a resolution that does not fit the entry kind and a `written` target that does not exist. Runs as one transaction: takes the per-project lock (waits at most 10 seconds, else fails with `locked`); parses every file it will change and fails with `parse_error` (naming the file and line) without changing anything when one does not parse; changes only the lines the operation concerns and keeps each file's line endings; regenerates the record and changeset indexes and the staging documents it affects; lints the files it touched and fails with `invariant_violation`, changing nothing, if the result would contain a lint error; then writes every changed file through a temporary sibling and a rename, and restores every file if any step fails (`conflict` if a file changed after it was read). With dry_run true it returns the same diff and writes nothing. Returns JSON with the unified diff of every file it changed (or would change), the file list and the identifiers it allocated. Refuses a project outside the server's project root and extra roots (`outside_roots`), a project without _palette/layout.rst (`no_layout`), and any path that contains `..` or a symbolic link.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn palette_state_resolve(
        &self,
        Parameters(p): Parameters<StateResolveParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || ops::state::state_resolve(&ctx, p).map(|r| r.to_json())).await)
    }

    #[tool(
        description = "Creates the next RFC or ADR from its template and returns its identifier. Input: `project`, `kind` (rfc or adr), `title`, `authors`, `description` (one sentence), `areas` (RFC) or `within` (ADR), optional `slug`, `reviewers`, `implementation_scope`, `depends`, `supersedes` (each entry `{record, note, partial}`; a whole entry sets the older record to Superseded, `partial: true` writes `in part: <note>` and leaves its status), `related`, `changes` (each `{document, sections}`: a design or spec document with its sections or `created`; `principles.rst`, `glossary.rst` or `contributing.rst` with its sections; or another project document's path with one element saying what changes), `sections` (section title to text; sections not given state `None.`), `dry_run`. Prose in the text it receives (paragraphs, list items and definition bodies) is wrapped at 79 columns before it is written; titles, field lists, literal blocks, directives, tables and comments are kept as given. The record starts as Draft with the time-varying fields (Implementation, Verification, Implementers, Revised) at their initial values; only this server writes them. Refuses an unknown section title and a supersession of a record that is not Accepted. Runs as one transaction: takes the per-project lock (waits at most 10 seconds, else fails with `locked`); parses every file it will change and fails with `parse_error` (naming the file and line) without changing anything when one does not parse; changes only the lines the operation concerns and keeps each file's line endings; regenerates the record and changeset indexes and the staging documents it affects; lints the files it touched and fails with `invariant_violation`, changing nothing, if the result would contain a lint error; then writes every changed file through a temporary sibling and a rename, and restores every file if any step fails (`conflict` if a file changed after it was read). With dry_run true it returns the same diff and writes nothing. Returns JSON with the unified diff of every file it changed (or would change), the file list and the identifiers it allocated. Refuses a project outside the server's project root and extra roots (`outside_roots`), a project without _palette/layout.rst (`no_layout`), and any path that contains `..` or a symbolic link.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn palette_record_create(
        &self,
        Parameters(p): Parameters<RecordCreateParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || ops::records::record_create(&ctx, p).map(|r| r.to_json())).await)
    }

    #[tool(
        description = "Changes a record. A Draft or Proposed record may change freely. An Accepted (or later) record's body changes only with `clarification: true` (a mechanical correction) and a `revision_note`, which adds a Revised entry; a change of substance needs a new record that supersedes it. Status moves Draft → Proposed → Accepted (needs `accepted_by`; writes Accepted as `<who> (<YYYY-MM-DDTHH:MMZ>)`), or to Rejected or Withdrawn; Superseded is set only through a newer record's whole Supersedes entry (`partial: true` entries leave it). Input: `project`, `record`, any of `title`, `description`, `authors`, `reviewers`, `areas`, `within`, `depends`, `supersedes`, `related`, `changes`, `sections`, `status`, `accepted_by`, `clarification`, `revision_note`, `dry_run`. Prose in the text it receives (paragraphs, list items and definition bodies) is wrapped at 79 columns before it is written; titles, field lists, literal blocks, directives, tables and comments are kept as given. Runs as one transaction: takes the per-project lock (waits at most 10 seconds, else fails with `locked`); parses every file it will change and fails with `parse_error` (naming the file and line) without changing anything when one does not parse; changes only the lines the operation concerns and keeps each file's line endings; regenerates the record and changeset indexes and the staging documents it affects; lints the files it touched and fails with `invariant_violation`, changing nothing, if the result would contain a lint error; then writes every changed file through a temporary sibling and a rename, and restores every file if any step fails (`conflict` if a file changed after it was read). With dry_run true it returns the same diff and writes nothing. Returns JSON with the unified diff of every file it changed (or would change), the file list and the identifiers it allocated. Refuses a project outside the server's project root and extra roots (`outside_roots`), a project without _palette/layout.rst (`no_layout`), and any path that contains `..` or a symbolic link.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn palette_record_update(
        &self,
        Parameters(p): Parameters<RecordUpdateParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || ops::records::record_update(&ctx, p).map(|r| r.to_json())).await)
    }

    #[tool(
        description = "States that a record's change has landed outside a changeset (in source, in `.md` documents, or in documents no changeset edits) and brings its derived header fields in line. Input: `project`, `record`, optional `implementation` (partial, in-progress, abandoned or not-applicable; omitted means complete), optional `implementation_scope` (defaults to the current scope text), optional `implementers` (written only when given), optional `verification` (none, documentation, static, build or runtime) with `verification_note` (the limit of the check, one line; semicolons become commas), `dry_run`. A given implementation value is the caller's statement and is written as given, whether or not edits remain in the changeset; only complete is refused while edits remain. Without one: with no changeset, or no edit left in it, sets Implementation to complete; with edits remaining keeps partial when some edit has been promoted (Implementation is already partial) and refuses when none has (edits land through palette_changeset_promote). Sets Status to Superseded when a newer record names this one in a whole Supersedes entry. Writes Verification as `<kind> — <today>; <note>` only when `verification` and `verification_note` are both given, and keeps the field when both are absent; one without the other, an empty note and a kind outside the five are refused (`invalid_params`). Never writes Revised or Accepted and never changes the record's body. Refuses a Draft or Proposed record and an unknown record (`not_found`). Runs as one transaction: takes the per-project lock (waits at most 10 seconds, else fails with `locked`); parses every file it will change and fails with `parse_error` (naming the file and line) without changing anything when one does not parse; changes only the lines the operation concerns and keeps each file's line endings; regenerates the record and changeset indexes and the staging documents it affects; lints the files it touched and fails with `invariant_violation`, changing nothing, if the result would contain a lint error; then writes every changed file through a temporary sibling and a rename, and restores every file if any step fails (`conflict` if a file changed after it was read). With dry_run true it returns the same diff and writes nothing. Returns JSON with the unified diff of every file it changed (or would change), the file list and the identifiers it allocated. Refuses a project outside the server's project root and extra roots (`outside_roots`), a project without _palette/layout.rst (`no_layout`), and any path that contains `..` or a symbolic link.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn palette_record_refresh(
        &self,
        Parameters(p): Parameters<RecordRefreshParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || ops::records::record_refresh(&ctx, p).map(|r| r.to_json())).await)
    }

    #[tool(
        description = "Adds, replaces or removes one edit in a record's changeset (edits to maintained documents that the source does not implement yet); creates the changeset file with the first edit and deletes it when the last edit is removed. Input: `project`, `record`, `action` (add, replace, remove), `kind` (replace: the section with its subsections; replace_body: the section's title and text up to its first subsection, keeping the subsections; insert_after; insert_into; delete: the section with its subsections; create: a new design or spec document), `document` (design/<topic>.rst or spec/<topic>.rst; principles.rst, glossary.rst or contributing.rst; or the project-relative path of another existing .rst document under the document root, the staging folder's parent, outside _palette/, the staging folder and every family folder; never a .md document, a record, an index, a changeset, a staging or a work document), `target` (section title, prefixed by parent titles and \" / \" when not unique; for create, the new document's title), `body` (the new section title underlined with ^, then its text; subsections use \"; for replace_body, the title, which may rename the section, and its text with no further heading; for create, the header fields then sections underlined with ^), `dry_run`. Prose in the text it receives (paragraphs, list items and definition bodies) is wrapped at 79 columns before it is written; titles, field lists, literal blocks, directives, tables and comments are kept as given. Refuses a document a changeset may not edit (the message names the rule), an edit that does not resolve against its target with the record's dependency closure applied, and two independent changesets editing one section. Runs as one transaction: takes the per-project lock (waits at most 10 seconds, else fails with `locked`); parses every file it will change and fails with `parse_error` (naming the file and line) without changing anything when one does not parse; changes only the lines the operation concerns and keeps each file's line endings; regenerates the record and changeset indexes and the staging documents it affects; lints the files it touched and fails with `invariant_violation`, changing nothing, if the result would contain a lint error; then writes every changed file through a temporary sibling and a rename, and restores every file if any step fails (`conflict` if a file changed after it was read). With dry_run true it returns the same diff and writes nothing. Returns JSON with the unified diff of every file it changed (or would change), the file list and the identifiers it allocated. Refuses a project outside the server's project root and extra roots (`outside_roots`), a project without _palette/layout.rst (`no_layout`), and any path that contains `..` or a symbolic link.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn palette_changeset_edit(
        &self,
        Parameters(p): Parameters<ChangesetEditParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || ops::records::changeset_edit(&ctx, p).map(|r| r.to_json())).await)
    }

    #[tool(
        description = "Merges implemented edits of an Accepted record into their maintained documents (design, spec, principles, glossary, contributing, or another .rst document under the document root), removes them from the changeset (deleting an empty changeset), and sets the record's Implementation (`partial`, or `complete` when no edit remains), Implementers and Verification from the given values. Input: `project`, `record`, optional `edits` (kind, document, target as written in the changeset; omit to promote all), `implementation`, optional `implementation_scope`, `implementers`, `verification` (none, documentation, static, build, runtime), `verification_note` (the limit of the check), `dry_run`. `complete` requires every edit promoted. Refuses when a record this one depends on still has edits to the same document, when an edit does not resolve, and when a document is not one a changeset may edit (create makes design and spec documents only). Runs as one transaction: takes the per-project lock (waits at most 10 seconds, else fails with `locked`); parses every file it will change and fails with `parse_error` (naming the file and line) without changing anything when one does not parse; changes only the lines the operation concerns and keeps each file's line endings; regenerates the record and changeset indexes and the staging documents it affects; lints the files it touched and fails with `invariant_violation`, changing nothing, if the result would contain a lint error; then writes every changed file through a temporary sibling and a rename, and restores every file if any step fails (`conflict` if a file changed after it was read). With dry_run true it returns the same diff and writes nothing. Returns JSON with the unified diff of every file it changed (or would change), the file list and the identifiers it allocated. Refuses a project outside the server's project root and extra roots (`outside_roots`), a project without _palette/layout.rst (`no_layout`), and any path that contains `..` or a symbolic link.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn palette_changeset_promote(
        &self,
        Parameters(p): Parameters<ChangesetPromoteParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || ops::records::changeset_promote(&ctx, p).map(|r| r.to_json())).await)
    }

    #[tool(
        description = "Writes your summary of a document or section into it: `:Summary:` with the text and `:Summary-base:` with the first twelve hexadecimal digits of the SHA-256 of the text it summarizes (whitespace collapsed, summary fields left out), at the end of a document's header field list or at the start of a section's body, replacing a summary already there. palette computes no summary; read the node (palette_read) and write what it states in one to three sentences. Lint rule P026 reports a summary whose text changed since (warning) and a base without a summary (error); search and related results carry each summary with its `stale` flag. Takes a document or section of a design, specification, principles, glossary or contributing document; a record's summary is its Summary section, and staging is generated. Input: `project`, `node` (a document path or `<path>#<section path>`), `summary`, optional `dry_run`. Runs as one transaction like every write tool: takes the project lock, changes only the summary lines, keeps line endings, regenerates the staging it affects, lints the result and fails with `invariant_violation` on an error in a file it changes. Returns JSON with the unified diff and the file list. Refuses an unknown node (`not_found`) and a node that takes no summary (`invalid_params`).",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn palette_summarize(
        &self,
        Parameters(p): Parameters<SummarizeParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || ops::summarize::summarize(&ctx, p).map(|r| r.to_json())).await)
    }

    #[tool(
        description = "Adds or corrects the SPDX license header of every document that should carry it: the first line `.. SPDX-License-Identifier: <expression>` and a blank line after it, with the expression of the checks document's `License` section, in every document of its `Families` (every family placed at a project path by default; never an internal family; staging and indexes are generated and follow their sources and the `Indexes` setting). Lint rule P025 reports a document without it. Input: `project`, `fix` (true to write; without it nothing is written and the diff says what would change), optional `dry_run`. Works on a checkout without _palette/, finding the families from the documents. Changes only the header lines, as one transaction: takes the project lock when _palette/ exists, keeps line endings, lints the result and fails with `invariant_violation` on an error in a file it changes. Returns JSON with the unified diff and the file list. Refuses a project whose checks document sets no license (`invalid_params`).",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn palette_spdx(
        &self,
        Parameters(p): Parameters<SpdxParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || {
            ops::spdx::spdx(
                &ctx,
                &p.project,
                p.fix.unwrap_or(false),
                p.dry_run.unwrap_or(false),
            )
            .map(|r| r.to_json())
        })
        .await)
    }

    #[tool(
        description = "Regenerates every record and changeset index and every staging document that is missing or differs from what the server would generate, and deletes staging documents no accepted changeset produces, exactly as `palette generate` does on the command line; use it after a hand edit left generated files stale. Input: `project`, `dry_run`. Without _palette/layout.rst the families are found from the documents themselves, as the command line does. With nothing to regenerate it returns an empty file list and the message `nothing to generate`. Runs as one transaction: takes the per-project lock when _palette/ exists (waits at most 10 seconds, else fails with `locked`); lints the files it touched and fails with `invariant_violation`, changing nothing, if the result would contain a lint error; then writes every changed file through a temporary sibling and a rename, and restores every file if any step fails (`conflict` if a file changed after it was read). With dry_run true it returns the same diff and writes nothing. Returns JSON with the unified diff of every file it changed (or would change) and the file list. Refuses a project outside the server's project root and extra roots (`outside_roots`) and any path that contains `..` or a symbolic link.",
        annotations(read_only_hint = false, destructive_hint = false)
    )]
    async fn palette_generate(
        &self,
        Parameters(p): Parameters<GenerateParams>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let ctx = self.ctx.clone();
        Ok(blocking(move || ops::generate_tool(&ctx, p).map(|r| r.to_json())).await)
    }
}

impl ServerHandler for PaletteServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo::new(ServerCapabilities::builder().enable_tools().build()).with_instructions(
            "Reads, checks and writes the palette documents of one project. Every tool takes `project`, the absolute path of the project folder (the write tools other than palette_generate, and palette_status, need its _palette/layout.rst; palette_lint and palette_generate also work on a checkout without _palette/, finding the families from the documents themselves); it must lie inside the server's project root or an extra root (PALETTE_EXTRA_ROOTS). \
             Read tools (palette_lint, palette_status, palette_layout, palette_template, palette_search, palette_related, palette_read) change nothing and are safe to pre-approve; a project's executable modules, which the lint and every write tool's lint gate run, run only with the user's consent (`palette allow` on the command line), never on a tool's request; search, related and read find what bears on a question across records, changesets, staging and the maintained documents. Summaries are yours to write (palette_summarize); palette computes none. Write tools change several files as one transaction: all files change or none, only the lines the operation concerns are touched, line endings are kept, and the result is linted first; use dry_run to see the diff. \
             The server owns identifiers, item status, links, sections, budgets, record relations, changesets, staging and indexes; you supply the prose through typed fields. Only this server writes the Implementation, Verification, Implementers and Revised fields, the generated indexes and the staging documents. Hand edits to other text are allowed; the next palette_lint reports what drifted. \
             Errors carry a stable `error.code`: invalid_params, no_project_root, outside_roots, no_layout, already_initialized, not_found, parse_error, locked, invariant_violation, conflict, io_error. A document under a project path never links into _palette/, and only the user's approval authorizes execution, wherever a document lives.",
        )
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let tcc = ToolCallContext::new(self, request, context);
        self.tool_router.call(tcc).await
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, rmcp::ErrorData> {
        Ok(ListToolsResult {
            tools: self.tool_router.list_all(),
            meta: None,
            next_cursor: None,
        })
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        self.tool_router.get(name).cloned()
    }
}

/// The tools marked read-only, in registration order; the source of `palette --read-only-tools`.
pub fn read_only_tool_names() -> Vec<String> {
    PaletteServer::tool_router()
        .list_all()
        .into_iter()
        .filter(|t| t.annotations.as_ref().and_then(|a| a.read_only_hint) == Some(true))
        .map(|t| t.name.to_string())
        .collect()
}

/// All tools with their annotations, for tests: `(name, read_only, destructive)`.
pub fn tool_annotations() -> Vec<(String, Option<bool>, Option<bool>)> {
    PaletteServer::tool_router()
        .list_all()
        .into_iter()
        .map(|t| {
            let a = t.annotations.as_ref();
            (
                t.name.to_string(),
                a.and_then(|x| x.read_only_hint),
                a.and_then(|x| x.destructive_hint),
            )
        })
        .collect()
}
