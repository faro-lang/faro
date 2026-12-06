//! Deterministic 6-check code-drift evaluator over `.faro` catalogs, `.faro/bindings/*.yaml`,
//! and language-neutral [`FactsBundle`]s.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::syntax::ast::{CompMemberKind, PortDecl, TopEntryKind};
use faro_syntax::syntax::ast_flow::FlowDecl;

use crate::bindings::{BindingCoverage, BindingImpl, BindingSet, BindingTargetKind, ErrorStyle};
use crate::catalog::Catalog;
use crate::check::e0_resolve::{PortAtomic, PortSummary, ResolvedCatalog, SchemaSummary};
use crate::check::e1_graph::collect_component_deps;

use super::eval_flow::{
    collect_state_guarded_machines, extract_machine_stored_in_col, has_external_effect_attr,
};
use super::facts::{ExtractedSymbolFacts, FactsBundle};

/// Honest 4-state code synchronization status (`G9`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CodeSyncStatus {
    /// No bindings exist or zero obligations could be statically verified.
    Unverified,
    /// Zero violations, at least one verified check, but unknowns or partial coverage remain.
    Partial,
    /// Zero violations, zero unknowns, `> 0` verified checks, and 100% port & enforced-invariant binding coverage.
    Verified,
    /// At least one conformance obligation was violated.
    Drifted,
}

impl CodeSyncStatus {
    /// Returns the canonical lowercase status string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unverified => "unverified",
            Self::Partial => "partial",
            Self::Verified => "verified",
            Self::Drifted => "drifted",
        }
    }
}

/// Outcome of one conformance obligation check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObligationVerdict {
    /// Static facts satisfied the `.faro` contract clause.
    Verified,
    /// Static facts contradicted the `.faro` contract clause.
    Violated,
    /// Static extraction could not prove or refute the clause (`G9`).
    Unknown(String),
}

/// Single deterministic non-passing finding emitted by [`evaluate_conformance`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConformanceFinding {
    /// Canonical diagnostic code (`E_DRIFT_*` or `W_CONFORMANCE_UNKNOWN`).
    pub code: String,
    /// Finding verdict (`Violated` or `Unknown(reason)`).
    pub verdict: ObligationVerdict,
    /// Canonical `.faro` target FQN (`ir`).
    pub ir: String,
    /// Target language identifier.
    pub lang: String,
    /// Repo-relative source or test file path.
    pub file: String,
    /// Target host symbol name.
    pub symbol: String,
    /// Concise deterministic explanation.
    pub message: String,
    /// `false` only for wall-clock `UNKNOWN(host_budget)` (`G13`).
    pub reproducible: bool,
}

/// Aggregated obligation counts produced by [`evaluate_conformance`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ConformanceSummary {
    /// Total obligations evaluated.
    pub checked: usize,
    /// Obligations statically verified.
    pub ok: usize,
    /// Obligations violated.
    pub violated: usize,
    /// Obligations returning `UNKNOWN(reason)`.
    pub unknown: usize,
}

/// Complete deterministic conformance evaluation report.
#[derive(Debug, Clone)]
pub struct ConformanceReport {
    /// Catalog manifest name.
    pub catalog_name: String,
    /// Full catalog SHA-256 semantic digest.
    pub semantic_digest: String,
    /// Honest 4-state `code_sync` rollup.
    pub code_sync: CodeSyncStatus,
    /// Binding coverage counts.
    pub coverage: BindingCoverage,
    /// Loaded binding file names (relative to `.faro/bindings/`).
    pub binding_files: Vec<String>,
    /// Aggregated obligation counts.
    pub summary: ConformanceSummary,
    /// Sorted deterministic findings (`VIOLATED` before `UNKNOWN`).
    pub findings: Vec<ConformanceFinding>,
    /// Extractor metadata map (`lang -> "<tool>@<version>"`).
    pub extractors: BTreeMap<String, String>,
    /// `true` when rendering failed `E_BUDGET` (used for MCP `isError`).
    pub budget_error: bool,
    /// Optional structured error code (`E_BUDGET`, `E_CATALOG_LOAD`, `E_BINDING_*`).
    pub error_code: Option<String>,
    /// Optional structured error message.
    pub error_message: Option<String>,
    /// Number of findings truncated to satisfy token budget.
    pub truncated_count: usize,
    /// Estimated token usage of `rendered`.
    pub tok_used: usize,
    /// Effective token cap.
    pub tok_cap: usize,
    /// Final rendered line or JSON output.
    pub rendered: String,
}

pub(super) struct EvalCtx<'a> {
    pub(super) expanded: &'a Catalog,
    pub(super) resolved: &'a ResolvedCatalog,
    pub(super) bindings: &'a BindingSet,
    pub(super) bundles: &'a BTreeMap<String, FactsBundle>,
    pub(super) unavailable: &'a BTreeMap<String, (String, bool)>,
    pub(super) comp_deps: BTreeMap<String, BTreeSet<String>>,
    pub(super) comp_async_deps: BTreeMap<String, BTreeSet<String>>,
    /// `table_symbol_lower -> schema_fqn`
    pub(super) table_to_schema: BTreeMap<String, String>,
    /// `schema_fqn -> BTreeSet<table_symbol_lower>`
    pub(super) schema_to_tables: BTreeMap<String, BTreeSet<String>>,
    /// `lang_symbol_or_file -> comp_fqn`
    pub(super) host_to_comp: BTreeMap<String, String>,
    /// `port_fqn -> (&PortDecl, &PortSummary)`
    pub(super) port_decls: BTreeMap<String, (&'a PortDecl, &'a PortSummary)>,
    /// `flow_fqn -> (ns, &FlowDecl)`
    pub(super) flow_decls: BTreeMap<String, (&'a str, &'a FlowDecl)>,
    /// `"{ns}::{comp}.{machine}"` or `"{ns}::{machine}"` -> lowercase `stored_in` column name.
    pub(super) machine_stored_in: BTreeMap<String, String>,
    /// Canonical port FQNs that declare external I/O (`[external: ...]` or `[effects: [external(...)]]`).
    pub(super) external_ports: BTreeSet<String>,
    pub(super) summary: ConformanceSummary,
    pub(super) findings: Vec<ConformanceFinding>,
}

impl EvalCtx<'_> {
    pub(super) const fn record_ok(&mut self) {
        self.summary.checked += 1;
        self.summary.ok += 1;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn record_violated(
        &mut self,
        code: &str,
        ir: &str,
        lang: &str,
        file: &str,
        symbol: &str,
        message: String,
    ) {
        self.summary.checked += 1;
        self.summary.violated += 1;
        self.findings.push(ConformanceFinding {
            code: code.to_owned(),
            verdict: ObligationVerdict::Violated,
            ir: ir.to_owned(),
            lang: lang.to_owned(),
            file: file.to_owned(),
            symbol: symbol.to_owned(),
            message,
            reproducible: true,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn record_unknown(
        &mut self,
        reason: &str,
        ir: &str,
        lang: &str,
        file: &str,
        symbol: &str,
        message: String,
        reproducible: bool,
    ) {
        self.summary.checked += 1;
        self.summary.unknown += 1;
        self.findings.push(ConformanceFinding {
            code: "W_CONFORMANCE_UNKNOWN".to_owned(),
            verdict: ObligationVerdict::Unknown(reason.to_owned()),
            ir: ir.to_owned(),
            lang: lang.to_owned(),
            file: file.to_owned(),
            symbol: symbol.to_owned(),
            message,
            reproducible,
        });
    }

    pub(super) fn lookup_symbol_facts<'a>(
        &'a self,
        ir: &str,
        imp: &BindingImpl,
    ) -> Result<Option<&'a ExtractedSymbolFacts>, (String, String, bool)> {
        if let Some((reason, repro)) = self.unavailable.get(&imp.lang) {
            return Err((
                reason.clone(),
                format!("extractor unavailable for `{}` ({reason})", imp.lang),
                *repro,
            ));
        }
        let Some(bundle) = self.bundles.get(&imp.lang) else {
            let reason = format!("no_extractor:{}", imp.lang);
            return Err((
                reason,
                format!(
                    "no facts bundle or extractor available for language `{}`",
                    imp.lang
                ),
                true,
            ));
        };
        if let Some(funks) = bundle.file_unknowns.get(&imp.file)
            && let Some(first) = funks.first()
        {
            return Err((
                first.clone(),
                format!(
                    "extractor reported `{first}` for file `{}` ({ir})",
                    imp.file
                ),
                true,
            ));
        }
        Ok(bundle.symbols.get(&(imp.file.clone(), imp.symbol.clone())))
    }

    fn schema_for_table(&self, table: &str) -> Option<(&str, &SchemaSummary)> {
        let key = table.to_ascii_lowercase();
        let fqn = self.table_to_schema.get(&key)?;
        let (ns, db_schema) = fqn.rsplit_once("::")?;
        let summary = self.resolved.schemas.get(ns)?.get(db_schema)?;
        Some((fqn.as_str(), summary))
    }

    fn is_component_allowed_to_write(&self, comp_fqn: &str, schema: &SchemaSummary) -> bool {
        schema.writable_by_components.as_ref().map_or_else(
            || {
                comp_fqn
                    .rsplit_once("::")
                    .is_some_and(|(cns, _)| cns == schema.ns)
            },
            |allowed| {
                allowed.iter().any(|p| {
                    self.resolved
                        .resolve_item(&schema.ns, p)
                        .is_some_and(|(ans, aname)| format!("{ans}::{aname}") == comp_fqn)
                })
            },
        )
    }

    pub(super) fn declared_port_write_schemas(&self, ps: &PortSummary) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for w in &ps.writes {
            if let Some(sc) = self.resolved.resolve_schema(&ps.ns, w) {
                out.insert(format!("{}::{}.{}", sc.ns, sc.datastore, sc.name));
            }
        }
        out
    }

    fn check_component_deps(
        &mut self,
        comp_fqn: &str,
        imp: &BindingImpl,
        sf: &ExtractedSymbolFacts,
    ) {
        let mut allowed: BTreeSet<String> = BTreeSet::new();
        allowed.insert(comp_fqn.to_owned());
        if let Some(ds) = self.comp_deps.get(comp_fqn) {
            allowed.extend(ds.iter().cloned());
        }
        if let Some(ads) = self.comp_async_deps.get(comp_fqn) {
            allowed.extend(ads.iter().cloned());
        }
        let mut undeclared: BTreeSet<String> = BTreeSet::new();
        for dep in &sf.deps {
            if let Some(target_comp) = self.resolve_host_dep_component(dep)
                && !allowed.contains(&target_comp)
            {
                undeclared.insert(target_comp);
            }
        }
        if undeclared.is_empty() {
            self.record_ok();
        } else {
            for target_comp in undeclared {
                self.record_violated(
                    "E_DRIFT_UNDECLARED_DEP",
                    comp_fqn,
                    &imp.lang,
                    &imp.file,
                    &imp.symbol,
                    format!(
                        "implementation `{}` depends on `{target_comp}`, which is not in `{comp_fqn}` `[deps]`/`[async_deps]`",
                        imp.symbol
                    ),
                );
            }
        }
    }

    fn resolve_host_dep_component(&self, raw_dep: &str) -> Option<String> {
        if let Some(comp) = self.host_to_comp.get(raw_dep) {
            return Some(comp.clone());
        }
        for (bound_sym, comp) in &self.host_to_comp {
            if raw_dep.ends_with(&format!("::{bound_sym}"))
                || raw_dep.ends_with(&format!(".{bound_sym}"))
                || bound_sym.ends_with(&format!("::{raw_dep}"))
                || bound_sym.ends_with(&format!(".{raw_dep}"))
            {
                return Some(comp.clone());
            }
        }
        None
    }

    #[allow(clippy::too_many_lines)]
    fn check_port_impl(&mut self, port_fqn: &str, imp: &BindingImpl, sf: &ExtractedSymbolFacts) {
        let Some(&(port_decl, port_sum)) = self.port_decls.get(port_fqn) else {
            return;
        };
        let comp_fqn = format!("{}::{}", port_sum.ns, port_sum.comp);

        // Check #2 (component deps from port symbol)
        self.check_component_deps(&comp_fqn, imp, sf);

        // Check #3 (table write authorization & dynamic SQL — never suppress proven violations)
        let allowed_writes = self.declared_port_write_schemas(port_sum);
        let mut unauthorized = false;
        for w in &sf.writes {
            if let Some((schema_fqn, schema_sum)) = self.schema_for_table(&w.table)
                && (!allowed_writes.contains(schema_fqn)
                    || !self.is_component_allowed_to_write(&comp_fqn, schema_sum))
            {
                unauthorized = true;
                self.record_violated(
                    "E_DRIFT_UNAUTHORIZED_WRITE",
                    port_fqn,
                    &imp.lang,
                    &imp.file,
                    &imp.symbol,
                    format!(
                        "write to `{}` (`{schema_fqn}`) is not permitted by `{port_fqn}` `[writes]` and `writable_by_components`",
                        w.table
                    ),
                );
            }
        }
        if sf.dynamic_writes {
            self.record_unknown(
                "dynamic_sql",
                port_fqn,
                &imp.lang,
                &imp.file,
                &imp.symbol,
                format!(
                    "dynamic/interpolated SQL detected in `{}` — table writes and guards cannot be proven statically",
                    imp.symbol
                ),
                true,
            );
        } else if !unauthorized {
            self.record_ok();
        }

        // Check #4 (single-port [atomic: db_txn(db)] — never suppress proven violations; enforce single-scope atomicity)
        if matches!(port_sum.atomic, PortAtomic::DbTxn(_)) {
            let mut tx_violated = false;
            if !sf.outside_tx_writes.is_empty() || sf.writes.iter().any(|w| !w.in_tx) {
                tx_violated = true;
                self.record_violated(
                    "E_DRIFT_MISSING_TX_SCOPE",
                    port_fqn,
                    &imp.lang,
                    &imp.file,
                    &imp.symbol,
                    format!(
                        "`{port_fqn}` requires `[atomic: db_txn]` but writes occur outside a transaction scope"
                    ),
                );
            } else if sf.tx_scopes.len() > 1 {
                let written_tables: BTreeSet<String> = sf
                    .writes
                    .iter()
                    .map(|w| w.table.to_ascii_lowercase())
                    .collect();
                let single_scope_ok = !written_tables.is_empty()
                    && sf.tx_scopes.iter().any(|sc| {
                        let sc_tables: BTreeSet<String> =
                            sc.writes.iter().map(|t| t.to_ascii_lowercase()).collect();
                        written_tables.iter().all(|t| sc_tables.contains(t))
                    });
                if !single_scope_ok {
                    tx_violated = true;
                    self.record_violated(
                        "E_DRIFT_MISSING_TX_SCOPE",
                        port_fqn,
                        &imp.lang,
                        &imp.file,
                        &imp.symbol,
                        format!(
                            "`{port_fqn}` requires `[atomic: db_txn]` but writes are split across multiple transaction scopes"
                        ),
                    );
                }
            }

            let unprovable = sf.dynamic_writes
                || sf.unknowns.iter().any(|u| u == "unprovable_tx_scope")
                || sf
                    .tx_scopes
                    .iter()
                    .any(|t| !t.unresolved_callees.is_empty())
                || (!port_sum.writes.is_empty() && sf.writes.is_empty());
            if unprovable {
                self.record_unknown(
                    "unprovable_tx_scope",
                    port_fqn,
                    &imp.lang,
                    &imp.file,
                    &imp.symbol,
                    format!(
                        "transaction boundary could not be statically proven in `{}`",
                        imp.symbol
                    ),
                    true,
                );
            } else if !tx_violated {
                self.record_ok();
            }
        }

        // Check #5 (guarded write predicate: `when` on `ok` of a `[writes]` port requires >=1 non-PK guard column
        // plus any referenced machine's `stored_in` column and any explicit `guard_columns`; never suppress proven violations)
        let ok_guard = port_decl
            .body
            .as_ref()
            .and_then(|b| b.returns.as_ref())
            .and_then(|r| r.ok.as_ref())
            .and_then(|ok| ok.guard.as_ref());
        if let Some(guard_expr) = ok_guard
            && !port_sum.writes.is_empty()
        {
            let mut required_stored_in: BTreeSet<String> = BTreeSet::new();
            let mut state_machines: BTreeSet<String> = BTreeSet::new();
            collect_state_guarded_machines(guard_expr, &mut state_machines);
            for m in state_machines {
                let comp_key = format!("{}::{}.{m}", port_sum.ns, port_sum.comp);
                let top_key = format!("{}::{m}", port_sum.ns);
                if let Some(col) = self
                    .machine_stored_in
                    .get(&comp_key)
                    .or_else(|| self.machine_stored_in.get(&top_key))
                {
                    required_stored_in.insert(col.clone());
                }
            }
            let matching_writes: Vec<_> = sf
                .writes
                .iter()
                .filter(|w| {
                    self.schema_for_table(&w.table)
                        .is_some_and(|(sfqn, _)| allowed_writes.contains(sfqn))
                })
                .collect();
            if sf.dynamic_writes {
                self.record_unknown(
                    "unprovable_write_guard",
                    port_fqn,
                    &imp.lang,
                    &imp.file,
                    &imp.symbol,
                    format!(
                        "cannot prove guarded write predicate on dynamic SQL in `{}`",
                        imp.symbol
                    ),
                    true,
                );
            }
            if matching_writes.is_empty() {
                if !sf.dynamic_writes {
                    self.record_unknown(
                        "unprovable_write_guard",
                        port_fqn,
                        &imp.lang,
                        &imp.file,
                        &imp.symbol,
                        format!("no static write extracted for guarded port `{port_fqn}`"),
                        true,
                    );
                }
            } else {
                for w in matching_writes {
                    match w.guarded {
                        None => self.record_unknown(
                            "unprovable_write_guard",
                            port_fqn,
                            &imp.lang,
                            &imp.file,
                            &imp.symbol,
                            format!(
                                "write guard on `{}` could not be proven statically",
                                w.table
                            ),
                            true,
                        ),
                        Some(false) => self.record_violated(
                            "E_DRIFT_MISSING_WRITE_GUARD",
                            port_fqn,
                            &imp.lang,
                            &imp.file,
                            &imp.symbol,
                            format!(
                                "guarded write to `{}` has no WHERE/concurrency guard",
                                w.table
                            ),
                        ),
                        Some(true) => {
                            let pk_cols: BTreeSet<String> = self
                                .schema_for_table(&w.table)
                                .map(|(_, sc)| {
                                    sc.pk_cols.iter().map(|c| c.to_ascii_lowercase()).collect()
                                })
                                .unwrap_or_default();
                            let extracted_cols: BTreeSet<String> = w
                                .guard_columns
                                .iter()
                                .map(|c| c.to_ascii_lowercase())
                                .collect();
                            let required_explicit_ok = imp.guard_columns.is_empty()
                                || imp
                                    .guard_columns
                                    .iter()
                                    .all(|req| extracted_cols.contains(&req.to_ascii_lowercase()));
                            let required_state_ok = required_stored_in
                                .iter()
                                .all(|col| extracted_cols.contains(col));
                            let has_non_pk = extracted_cols.iter().any(|c| !pk_cols.contains(c));
                            if required_explicit_ok && required_state_ok && has_non_pk {
                                if !sf.dynamic_writes {
                                    self.record_ok();
                                }
                            } else {
                                self.record_violated(
                                    "E_DRIFT_MISSING_WRITE_GUARD",
                                    port_fqn,
                                    &imp.lang,
                                    &imp.file,
                                    &imp.symbol,
                                    format!(
                                        "guarded write to `{}` is missing required non-PK/state guard column",
                                        w.table
                                    ),
                                );
                            }
                        }
                    }
                }
            }
        }

        // Check #6 (declared logic_err outcomes)
        if !port_sum.logic_err.is_empty() {
            if imp.error_style == Some(ErrorStyle::Report) {
                self.record_unknown(
                    "report_error_style",
                    port_fqn,
                    &imp.lang,
                    &imp.file,
                    &imp.symbol,
                    format!(
                        "`{}` uses `error_style: report` — declared `logic_err` tags cannot be proven statically",
                        imp.symbol
                    ),
                    true,
                );
            } else if !sf.outcomes_complete {
                self.record_unknown(
                    "incomplete_error_extraction",
                    port_fqn,
                    &imp.lang,
                    &imp.file,
                    &imp.symbol,
                    format!(
                        "`{}` has opaque error return type — declared `logic_err` tags cannot be proven exhaustively",
                        imp.symbol
                    ),
                    true,
                );
            } else {
                let extracted_norm: BTreeSet<String> = sf
                    .error_outcomes
                    .iter()
                    .map(|e| normalize_error_tag(e))
                    .collect();
                let mut missing = Vec::new();
                for tag in &port_sum.logic_err {
                    let mapped = imp.error_map.get(tag).map_or(tag.as_str(), String::as_str);
                    if !extracted_norm.contains(&normalize_error_tag(mapped)) {
                        missing.push(tag.clone());
                    }
                }
                if missing.is_empty() {
                    self.record_ok();
                } else {
                    for tag in missing {
                        self.record_violated(
                            "E_DRIFT_MISSING_ERROR_OUTCOME",
                            port_fqn,
                            &imp.lang,
                            &imp.file,
                            &imp.symbol,
                            format!(
                                "declared `logic_err` tag `{tag}` was not found in extracted error outcomes of `{}`",
                                imp.symbol
                            ),
                        );
                    }
                }
            }
        }
    }
}

/// Evaluates all 6 deterministic code-drift conformance checks over `expanded` + `resolved`,
/// `bindings`, `coverage`, and extracted `bundles`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn evaluate_conformance(
    expanded: &Catalog,
    resolved: &ResolvedCatalog,
    semantic_digest: &str,
    bindings: &BindingSet,
    coverage: &BindingCoverage,
    bundles: &BTreeMap<String, FactsBundle>,
    unavailable_extractors: &BTreeMap<String, (String, bool)>,
) -> ConformanceReport {
    let (comp_deps, comp_async_deps) = collect_component_deps(expanded, resolved);

    let mut table_to_schema: BTreeMap<String, String> = BTreeMap::new();
    let mut schema_to_tables: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut host_to_comp: BTreeMap<String, String> = BTreeMap::new();

    for (ns, schema_map) in &resolved.schemas {
        for (db_schema, sc) in schema_map {
            let fqn = format!("{ns}::{db_schema}");
            let lc = sc.name.to_ascii_lowercase();
            table_to_schema.insert(lc.clone(), fqn.clone());
            schema_to_tables.entry(fqn).or_default().insert(lc);
        }
    }

    for entry in bindings.entries.values() {
        match entry.kind {
            Some(BindingTargetKind::Schema) => {
                for imp in &entry.impls {
                    let lc = imp.symbol.to_ascii_lowercase();
                    table_to_schema.insert(lc.clone(), entry.ir.clone());
                    schema_to_tables
                        .entry(entry.ir.clone())
                        .or_default()
                        .insert(lc);
                    if let Some(table_name) = imp.repr.get("table") {
                        let tlc = table_name.to_ascii_lowercase();
                        table_to_schema.insert(tlc.clone(), entry.ir.clone());
                        schema_to_tables
                            .entry(entry.ir.clone())
                            .or_default()
                            .insert(tlc);
                    }
                }
            }
            Some(BindingTargetKind::Component) => {
                for imp in &entry.impls {
                    host_to_comp.insert(imp.symbol.clone(), entry.ir.clone());
                }
            }
            Some(BindingTargetKind::Port) => {
                if let Some((comp_fqn, _)) = entry.ir.rsplit_once('.') {
                    for imp in &entry.impls {
                        host_to_comp
                            .entry(imp.symbol.clone())
                            .or_insert_with(|| comp_fqn.to_owned());
                        if let Some((prefix, _)) = imp
                            .symbol
                            .rsplit_once("::")
                            .or_else(|| imp.symbol.rsplit_once('.'))
                        {
                            host_to_comp
                                .entry(prefix.to_owned())
                                .or_insert_with(|| comp_fqn.to_owned());
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let mut port_decls = BTreeMap::new();
    let mut flow_decls = BTreeMap::new();
    let mut machine_stored_in: BTreeMap<String, String> = BTreeMap::new();
    let mut external_ports: BTreeSet<String> = BTreeSet::new();
    for (ns, cf) in &expanded.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Component(comp) => {
                    for member in &comp.members {
                        match &member.kind {
                            CompMemberKind::Port(p) => {
                                if let Some(ps) = resolved
                                    .ports
                                    .get(ns)
                                    .and_then(|c| c.get(&comp.name))
                                    .and_then(|pm| pm.get(&p.name))
                                {
                                    let fqn = format!("{ns}::{}.{}", comp.name, p.name);
                                    if !ps.external.is_empty()
                                        || has_external_effect_attr(&member.bracket_attrs)
                                    {
                                        external_ports.insert(fqn.clone());
                                    }
                                    port_decls.insert(fqn, (p.as_ref(), ps));
                                }
                            }
                            CompMemberKind::Machine(m) => {
                                if let Some(col) =
                                    extract_machine_stored_in_col(&member.bracket_attrs)
                                {
                                    machine_stored_in
                                        .insert(format!("{ns}::{}.{}", comp.name, m.name), col);
                                }
                            }
                            CompMemberKind::Macro(_) => {}
                        }
                    }
                }
                TopEntryKind::Machine(m) => {
                    if let Some(col) = extract_machine_stored_in_col(&entry.bracket_attrs) {
                        machine_stored_in.insert(format!("{ns}::{}", m.name), col);
                    }
                }
                TopEntryKind::Flow(flow) => {
                    flow_decls.insert(format!("{ns}::{}", flow.name), (ns.as_str(), flow.as_ref()));
                }
                _ => {}
            }
        }
    }

    let mut ctx = EvalCtx {
        expanded,
        resolved,
        bindings,
        bundles,
        unavailable: unavailable_extractors,
        comp_deps,
        comp_async_deps,
        table_to_schema,
        schema_to_tables,
        host_to_comp,
        port_decls,
        flow_decls,
        machine_stored_in,
        external_ports,
        summary: ConformanceSummary::default(),
        findings: Vec::new(),
    };

    // 1. Evaluate every binding entry (Check #1 symbol existence, #2 deps, #3 writes, #4 port atomic, #5 guards, #6 errors + tests).
    for entry in bindings.entries.values() {
        for imp in &entry.impls {
            match ctx.lookup_symbol_facts(&entry.ir, imp) {
                Err((reason, msg, repro)) => {
                    ctx.record_unknown(
                        &reason,
                        &entry.ir,
                        &imp.lang,
                        &imp.file,
                        &imp.symbol,
                        msg,
                        repro,
                    );
                }
                Ok(None) => {
                    ctx.record_violated(
                        "E_DRIFT_MISSING_SYMBOL",
                        &entry.ir,
                        &imp.lang,
                        &imp.file,
                        &imp.symbol,
                        format!("bound symbol `{}` not found in `{}`", imp.symbol, imp.file),
                    );
                }
                Ok(Some(sf)) => {
                    let sf = sf.clone();
                    if sf.unknowns.iter().any(|u| u == "ambiguous_symbol") {
                        ctx.record_unknown(
                            "ambiguous_symbol",
                            &entry.ir,
                            &imp.lang,
                            &imp.file,
                            &imp.symbol,
                            format!(
                                "bound symbol `{}` matched multiple definitions in `{}`",
                                imp.symbol, imp.file
                            ),
                            true,
                        );
                        continue;
                    }
                    ctx.record_ok();
                    for u in &sf.unknowns {
                        if u != "unprovable_tx_scope" {
                            ctx.record_unknown(
                                u,
                                &entry.ir,
                                &imp.lang,
                                &imp.file,
                                &imp.symbol,
                                format!("extractor reported `{u}` for `{}`", imp.symbol),
                                true,
                            );
                        }
                    }
                    match entry.kind {
                        Some(BindingTargetKind::Component) => {
                            ctx.check_component_deps(&entry.ir, imp, &sf);
                        }
                        Some(BindingTargetKind::Port) => {
                            ctx.check_port_impl(&entry.ir, imp, &sf);
                        }
                        Some(
                            BindingTargetKind::Schema
                            | BindingTargetKind::Flow
                            | BindingTargetKind::Invariant,
                        )
                        | None => {}
                    }
                }
            }
        }
        ctx.check_test_bindings(entry);
    }

    // 2. Evaluate flow-level normative transaction boundaries (Check #4, G14-scoped).
    let flow_list: Vec<(String, String, FlowDecl)> = ctx
        .flow_decls
        .iter()
        .map(|(fqn, &(ns, fl))| (fqn.clone(), ns.to_owned(), fl.clone()))
        .collect();
    for (flow_fqn, flow_ns, flow) in &flow_list {
        ctx.check_flow_tx_boundaries(flow_fqn, flow_ns, flow);
    }

    // Sort findings deterministically: VIOLATED before UNKNOWN, then code, ir, lang, file, symbol.
    ctx.findings.sort_by(|a, b| {
        verdict_rank(&a.verdict)
            .cmp(&verdict_rank(&b.verdict))
            .then_with(|| a.code.cmp(&b.code))
            .then_with(|| a.ir.cmp(&b.ir))
            .then_with(|| a.lang.cmp(&b.lang))
            .then_with(|| a.file.cmp(&b.file))
            .then_with(|| a.symbol.cmp(&b.symbol))
            .then_with(|| a.message.cmp(&b.message))
    });

    let code_sync = compute_code_sync(bindings, coverage, &ctx.summary);
    let mut extractors = BTreeMap::new();
    for (lang, b) in bundles {
        extractors.insert(
            lang.clone(),
            format!("{}@{}", b.extractor.tool, b.extractor.version),
        );
    }
    for (lang, (reason, _)) in unavailable_extractors {
        extractors
            .entry(lang.clone())
            .or_insert_with(|| format!("unavailable({reason})"));
    }

    ConformanceReport {
        catalog_name: ctx.expanded.manifest.name.clone(),
        semantic_digest: semantic_digest.to_owned(),
        code_sync,
        coverage: *coverage,
        binding_files: bindings.files.clone(),
        summary: ctx.summary,
        findings: ctx.findings,
        extractors,
        budget_error: false,
        error_code: None,
        error_message: None,
        truncated_count: 0,
        tok_used: 0,
        tok_cap: 0,
        rendered: String::new(),
    }
}

fn compute_code_sync(
    bindings: &BindingSet,
    coverage: &BindingCoverage,
    summary: &ConformanceSummary,
) -> CodeSyncStatus {
    if summary.violated > 0 {
        return CodeSyncStatus::Drifted;
    }
    if bindings.entries.is_empty() || summary.ok == 0 {
        return CodeSyncStatus::Unverified;
    }
    let full_coverage = coverage.bound_ports == coverage.total_ports
        && coverage.bound_invariants == coverage.total_invariants;
    if summary.unknown == 0 && full_coverage {
        CodeSyncStatus::Verified
    } else {
        CodeSyncStatus::Partial
    }
}

const fn verdict_rank(v: &ObligationVerdict) -> u8 {
    match v {
        ObligationVerdict::Violated => 0,
        ObligationVerdict::Unknown(_) => 1,
        ObligationVerdict::Verified => 2,
    }
}

fn normalize_error_tag(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_matches('\'')
        .trim_matches('"')
        .rsplit("::")
        .next()
        .unwrap_or(raw)
        .rsplit('.')
        .next()
        .unwrap_or(raw);
    let stripped = trimmed
        .strip_suffix("Exception")
        .or_else(|| trimmed.strip_suffix("Error"))
        .filter(|s| !s.is_empty())
        .unwrap_or(trimmed);
    stripped
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}
