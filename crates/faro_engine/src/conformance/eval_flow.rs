//! Flow-level normative transaction boundary checks and bound test existence checks.

use std::collections::BTreeSet;

use faro_syntax::syntax::ast::{AttrItem, AttrVal, Expr};
use faro_syntax::syntax::ast_flow::{CompensateSection, FlowDecl, FlowStepItem};

use crate::bindings::{BindingEntry, BindingImpl};
use crate::check::e0_resolve::ResolvedCatalog;
use crate::expand::patterns::find_named;

use super::eval::EvalCtx;

impl EvalCtx<'_> {
    #[allow(clippy::too_many_lines)]
    pub(super) fn check_flow_tx_boundaries(
        &mut self,
        flow_fqn: &str,
        flow_ns: &str,
        flow: &FlowDecl,
    ) {
        let Some(steps) = &flow.steps else {
            return;
        };
        let mut tx_blocks: Vec<BTreeSet<String>> = Vec::new();
        collect_flow_tx_blocks(flow_ns, self.resolved, &steps.items, &mut tx_blocks);
        if let Some(CompensateSection::Steps(comp_steps)) = &flow.compensate {
            collect_flow_tx_blocks(flow_ns, self.resolved, &comp_steps.items, &mut tx_blocks);
        }

        // Collect ALL catalog external-effect ports (`[external: ...]` and `[effects: [external(...)]]`)
        // so calling ANY external port inside a tx fails closed with `E_DRIFT_EXTERNAL_IO_IN_TX`.
        let all_external_ports = self.external_ports.clone();
        if tx_blocks.is_empty() && all_external_ports.is_empty() {
            return;
        }

        // Prefer explicit `flow` binding; fall back to flow's target `port` binding; deduplicate.
        let mut impls: Vec<BindingImpl> = Vec::new();
        if let Some(flow_entry) = self.bindings.entries.get(flow_fqn) {
            impls.extend(flow_entry.impls.iter().cloned());
        }
        if impls.is_empty()
            && let Some(target_port) = self.resolved.resolve_port(flow_ns, &flow.target)
        {
            let target_fqn = format!(
                "{}::{}.{}",
                target_port.ns, target_port.comp, target_port.name
            );
            if let Some(port_entry) = self.bindings.entries.get(&target_fqn) {
                impls.extend(port_entry.impls.iter().cloned());
            }
        }
        let mut seen_keys: BTreeSet<(String, String, String)> = BTreeSet::new();
        impls.retain(|i| seen_keys.insert((i.lang.clone(), i.file.clone(), i.symbol.clone())));

        for imp in impls {
            let sf = match self.lookup_symbol_facts(flow_fqn, &imp) {
                Ok(Some(s)) => s.clone(),
                Ok(None) | Err(_) => {
                    // Missing symbol / unavailable extractor already recorded on Check #1.
                    continue;
                }
            };

            if sf.unknowns.iter().any(|u| u == "ambiguous_symbol") {
                continue;
            }

            let any_unresolved = sf.dynamic_writes
                || sf.unknowns.iter().any(|u| u == "unprovable_tx_scope")
                || sf
                    .tx_scopes
                    .iter()
                    .any(|t| !t.unresolved_callees.is_empty());

            let outside_calls: BTreeSet<String> = sf.outside_tx_calls.iter().cloned().collect();
            let outside_writes: BTreeSet<String> = sf
                .outside_tx_writes
                .iter()
                .map(|w| w.to_ascii_lowercase())
                .collect();

            // Verify every normative `.faro` `transaction(db)` block has ALL its required write
            // ports executed together inside a SINGLE `ExtractedTxScope` (never suppressed by `any_unresolved`).
            for block_ports in &tx_blocks {
                let mut block_violation = false;
                let mut any_scope_covers_block = false;

                for scope in &sf.tx_scopes {
                    let scope_calls: BTreeSet<String> = scope.calls.iter().cloned().collect();
                    let scope_writes: BTreeSet<String> = scope
                        .writes
                        .iter()
                        .map(|w| w.to_ascii_lowercase())
                        .collect();
                    let covers_all = block_ports.iter().all(|req_port_fqn| {
                        let bound_syms = self.bound_symbols_for_lang(req_port_fqn, &imp.lang);
                        let req_tables = self.port_write_tables(req_port_fqn);
                        let called_here = bound_syms.iter().any(|s| symbol_in_set(s, &scope_calls));
                        let written_here = req_tables.iter().any(|t| scope_writes.contains(t));
                        called_here || written_here
                    });
                    if covers_all {
                        any_scope_covers_block = true;
                        break;
                    }
                }

                for req_port_fqn in block_ports {
                    let bound_syms = self.bound_symbols_for_lang(req_port_fqn, &imp.lang);
                    let req_tables = self.port_write_tables(req_port_fqn);
                    let called_outside =
                        bound_syms.iter().any(|s| symbol_in_set(s, &outside_calls));
                    let written_outside = req_tables.iter().any(|t| outside_writes.contains(t));
                    if called_outside || written_outside {
                        block_violation = true;
                        let target_desc = req_tables.iter().next().map_or_else(
                            || req_port_fqn.clone(),
                            |t| format!("`{t}` ({req_port_fqn})"),
                        );
                        self.record_violated(
                            "E_DRIFT_MISSING_TX_SCOPE",
                            flow_fqn,
                            &imp.lang,
                            &imp.file,
                            &imp.symbol,
                            format!(
                                "write/call for {target_desc} executed outside transaction scope"
                            ),
                        );
                    }
                }

                if !block_violation && !any_scope_covers_block && !any_unresolved {
                    block_violation = true;
                    let ports_desc = block_ports.iter().cloned().collect::<Vec<_>>().join(", ");
                    self.record_violated(
                        "E_DRIFT_MISSING_TX_SCOPE",
                        flow_fqn,
                        &imp.lang,
                        &imp.file,
                        &imp.symbol,
                        format!(
                            "atomic transaction block ports [{ports_desc}] are not all contained within a single transaction scope"
                        ),
                    );
                }

                if !block_violation && !any_unresolved {
                    self.record_ok();
                }
            }

            // Verify NO catalog external I/O port is called inside any `tx_scope` (never suppressed by `any_unresolved`).
            if !sf.tx_scopes.is_empty() && !all_external_ports.is_empty() {
                let all_in_tx_calls: BTreeSet<String> = sf
                    .tx_scopes
                    .iter()
                    .flat_map(|t| t.calls.iter().cloned())
                    .collect();
                let all_in_tx_ext: BTreeSet<String> = sf
                    .tx_scopes
                    .iter()
                    .flat_map(|t| t.external_calls.iter().cloned())
                    .collect();
                let mut ext_violation = false;
                for ext_port_fqn in &all_external_ports {
                    let bound_syms = self.bound_symbols_for_lang(ext_port_fqn, &imp.lang);
                    if let Some(code) =
                        external_tx_finding(&bound_syms, &all_in_tx_calls, &all_in_tx_ext)
                    {
                        ext_violation = true;
                        self.record_violated(
                            code,
                            flow_fqn,
                            &imp.lang,
                            &imp.file,
                            &imp.symbol,
                            format!(
                                "external I/O port `{ext_port_fqn}` invoked inside a transaction scope"
                            ),
                        );
                    }
                }
                if !ext_violation && !any_unresolved {
                    self.record_ok();
                }
            }

            if any_unresolved {
                self.record_unknown(
                    "unprovable_tx_scope",
                    flow_fqn,
                    &imp.lang,
                    &imp.file,
                    &imp.symbol,
                    format!(
                        "transaction scope in `{}` contains unresolved dynamic callees or writes",
                        imp.symbol
                    ),
                    true,
                );
            }
        }
    }

    fn bound_symbols_for_lang(&self, fqn: &str, lang: &str) -> Vec<String> {
        self.bindings
            .entries
            .get(fqn)
            .map(|e| {
                e.impls
                    .iter()
                    .filter(|i| i.lang == lang)
                    .map(|i| i.symbol.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn port_write_tables(&self, port_fqn: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        if let Some(&(_, ps)) = self.port_decls.get(port_fqn) {
            for sfqn in self.declared_port_write_schemas(ps) {
                if let Some(tables) = self.schema_to_tables.get(&sfqn) {
                    out.extend(tables.iter().cloned());
                } else if let Some((_, tbl)) = sfqn.rsplit_once('.') {
                    out.insert(tbl.to_ascii_lowercase());
                }
            }
        }
        out
    }

    pub(super) fn check_test_bindings(&mut self, entry: &BindingEntry) {
        for tb in &entry.tests {
            if let Some((reason, repro)) = self.unavailable.get(&tb.lang) {
                self.record_unknown(
                    reason,
                    &entry.ir,
                    &tb.lang,
                    &tb.file,
                    &tb.symbol,
                    format!("extractor unavailable for `{}` ({reason})", tb.lang),
                    *repro,
                );
                continue;
            }
            let Some(bundle) = self.bundles.get(&tb.lang) else {
                let reason = format!("no_extractor:{}", tb.lang);
                self.record_unknown(
                    &reason,
                    &entry.ir,
                    &tb.lang,
                    &tb.file,
                    &tb.symbol,
                    format!(
                        "no facts bundle or extractor available for language `{}`",
                        tb.lang
                    ),
                    true,
                );
                continue;
            };
            if let Some(funks) = bundle.file_unknowns.get(&tb.file)
                && let Some(first) = funks.first()
            {
                self.record_unknown(
                    first,
                    &entry.ir,
                    &tb.lang,
                    &tb.file,
                    &tb.symbol,
                    format!("extractor reported `{first}` for test file `{}`", tb.file),
                    true,
                );
                continue;
            }
            let matched = bundle
                .tests
                .contains_key(&(tb.file.clone(), tb.symbol.clone()));
            if matched {
                self.record_ok();
            } else {
                self.record_violated(
                    "E_DRIFT_MISSING_TEST",
                    &entry.ir,
                    &tb.lang,
                    &tb.file,
                    &tb.symbol,
                    format!("bound test `{}` not found in `{}`", tb.symbol, tb.file),
                );
            }
        }
    }
}

fn is_qualified_sym(s: &str) -> bool {
    s.contains("::") || s.contains('.')
}

fn symbol_in_set(bound_sym: &str, set: &BTreeSet<String>) -> bool {
    if set.contains(bound_sym) {
        return true;
    }
    let bound_qual = is_qualified_sym(bound_sym);
    let leaf = bound_sym
        .rsplit("::")
        .next()
        .and_then(|s| s.rsplit('.').next())
        .unwrap_or(bound_sym);
    set.iter().any(|cand| {
        if cand == bound_sym
            || cand.ends_with(&format!("::{bound_sym}"))
            || cand.ends_with(&format!(".{bound_sym}"))
            || bound_sym.ends_with(&format!("::{cand}"))
            || bound_sym.ends_with(&format!(".{cand}"))
        {
            return true;
        }
        // Only fall back to bare leaf matching when at least one side is unqualified,
        // preventing `Logger::update` from matching `UserAccounts::update`.
        if !bound_qual || !is_qualified_sym(cand) {
            cand == leaf
                || cand.ends_with(&format!("::{leaf}"))
                || cand.ends_with(&format!(".{leaf}"))
        } else {
            false
        }
    })
}

fn collect_flow_tx_blocks(
    ns: &str,
    resolved: &ResolvedCatalog,
    items: &[FlowStepItem],
    out_blocks: &mut Vec<BTreeSet<String>>,
) {
    for item in items {
        match item {
            FlowStepItem::Transaction(b) => {
                let mut ports = BTreeSet::new();
                collect_tx_block_write_ports(ns, resolved, &b.items, &mut ports);
                if !ports.is_empty() {
                    out_blocks.push(ports);
                }
            }
            FlowStepItem::Lock(b) => {
                collect_flow_tx_blocks(ns, resolved, &b.items, out_blocks);
            }
            FlowStepItem::Step(_) => {}
        }
    }
}

fn collect_tx_block_write_ports(
    ns: &str,
    resolved: &ResolvedCatalog,
    items: &[FlowStepItem],
    ports: &mut BTreeSet<String>,
) {
    for item in items {
        match item {
            FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
                collect_tx_block_write_ports(ns, resolved, &b.items, ports);
            }
            FlowStepItem::Step(step) => {
                if let Some(ps) = resolved.resolve_port(ns, &step.callee)
                    && !ps.writes.is_empty()
                {
                    ports.insert(format!("{}::{}.{}", ps.ns, ps.comp, ps.name));
                }
            }
        }
    }
}

pub(super) fn extract_machine_stored_in_col(attrs: &[AttrItem]) -> Option<String> {
    let val = find_named(attrs, "stored_in")?;
    if let AttrVal::Expr(Expr::FieldPath(fp)) = val {
        return fp
            .fields
            .last()
            .or_else(|| fp.path.segments.last())
            .map(|s| s.to_ascii_lowercase());
    }
    None
}

pub(super) fn has_external_effect_attr(attrs: &[AttrItem]) -> bool {
    let Some(AttrVal::List { items, .. }) = find_named(attrs, "effects") else {
        return false;
    };
    items.iter().any(|item| match item {
        AttrVal::Expr(Expr::Call { callee, .. }) => {
            callee.path.segments.last().is_some_and(|s| s == "external")
        }
        AttrVal::Expr(Expr::FieldPath(fp)) => {
            fp.path.segments.last().is_some_and(|s| s == "external")
        }
        _ => false,
    })
}

pub(super) fn collect_state_guarded_machines(expr: &Expr, out: &mut BTreeSet<String>) {
    match expr {
        Expr::FieldPath(fp) if fp.fields.last().is_some_and(|f| f == "state") => {
            if fp.fields.len() >= 2 {
                out.insert(fp.fields[fp.fields.len() - 2].clone());
            } else if let Some(m) = fp.path.segments.last() {
                out.insert(m.clone());
            }
        }
        Expr::Binary { left, right, .. } => {
            collect_state_guarded_machines(left, out);
            collect_state_guarded_machines(right, out);
        }
        Expr::Unary { expr: inner, .. }
        | Expr::Paren(inner)
        | Expr::Some(inner)
        | Expr::InList { expr: inner, .. }
        | Expr::InRange { expr: inner, .. } => {
            collect_state_guarded_machines(inner, out);
        }
        Expr::Record(fields) => {
            for (_, v) in fields {
                collect_state_guarded_machines(v, out);
            }
        }
        _ => {}
    }
}

/// Compare a bound external port with calls observed inside a transaction.
pub fn external_tx_finding(
    symbols: &[String],
    calls: &BTreeSet<String>,
    external: &BTreeSet<String>,
) -> Option<&'static str> {
    symbols
        .iter()
        .any(|s| symbol_in_set(s, calls) || symbol_in_set(s, external))
        .then_some("E_DRIFT_EXTERNAL_IO_IN_TX")
}
