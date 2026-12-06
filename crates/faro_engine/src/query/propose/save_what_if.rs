//! Persisting verified `faro what-if` variants as governed `Pending` proposals (`M6b`).
//!
//! Delegates strictly to [`super::run_propose`] so CAS `base_digest`, `ProposalEvidence`,
//! OS advisory lockfile, offline HTML diff rendering, and `Pending` governance invariants are
//! preserved with zero duplicated write logic.

use crate::query::what_if::{VariantOutcome, WhatIfDepth, WhatIfRequest, WhatIfResult};
use crate::query::{OutputFormat, WorkbenchSession};

use super::{
    ApprovalMode, ProposalEvidence, ProposeError, ProposeRequest, proposal_html_rel_path,
    run_propose,
};

/// Options controlling [`save_what_if_proposal`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SaveWhatIfRequest {
    /// Required human-readable proposal title.
    pub title: String,
    /// Optional rationale explaining why this variant should be adopted.
    pub rationale: String,
    /// Optional open review questions for human reviewers.
    pub open_questions: Vec<String>,
    /// Optional explicit variant name (defaults to `compare.pick` or sole variant).
    pub variant_name: Option<String>,
}

/// Compact summary of a `Pending` proposal persisted by [`save_what_if_proposal`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedWhatIfProposal {
    /// Allocated proposal identifier (`P-0001`..`P-9999`).
    pub id: String,
    /// Lifecycle status (`"pending"`).
    pub status: String,
    /// Selected `what-if` variant name (e.g. `"base"`, `"strict"`, or promoted `"v1+R1"`).
    pub variant: String,
    /// Verified `what-if` evidence token (`wi-<base7>-<hash8>`).
    pub evidence_id: String,
    /// Count of semantic (normative) changes relative to baseline.
    pub normative_changes: usize,
    /// Workspace-relative HTML diff artifact path (`.faro/proposals/P-nnnn.html`).
    pub html_rel_path: String,
}

/// Validates and persists a clean `depth: prove` `what-if` variant into `.faro/proposals/`
/// as a governed `Pending` proposal.
///
/// # Errors
///
/// Returns [`ProposeError`] (without writing to disk) when:
/// - `req.depth != WhatIfDepth::Prove` (`E_SAVE_REQUIRES_PROVE`),
/// - speculative `--lift`/`--add` relaxation overrides were active (`E_SAVE_UNSUPPORTED_ASSUME_OVERRIDE`),
/// - the requested variant name does not exist (`E_UNKNOWN_VARIANT`),
/// - the selected variant is not clean `BOUNDED_OK` with a valid evidence token (`E_WHAT_IF_NOT_PROVED`),
/// - the variant has empty effective op-lines (`E_NO_CHANGES`), or
/// - [`run_propose`] rejects the proposal (e.g. `E_INVALID_REQUEST`, `E_STALE_BASE`, `E_NO_WORKSPACE`).
pub fn save_what_if_proposal(
    session: &mut WorkbenchSession,
    req: &WhatIfRequest,
    res: &WhatIfResult,
    save: &SaveWhatIfRequest,
) -> Result<SavedWhatIfProposal, ProposeError> {
    if save.title.trim().is_empty() {
        return Err(ProposeError::new(
            "E_INVALID_REQUEST",
            "`--title` must be a non-empty string when using `--save-proposal`",
        ));
    }
    if req.depth != WhatIfDepth::Prove {
        return Err(ProposeError::new(
            "E_SAVE_REQUIRES_PROVE",
            "`--save-proposal` requires `--depth prove` (static `impact` runs carry no proof evidence)",
        ));
    }
    if !req.assume_lift.is_empty() || !req.assume_add.is_empty() {
        return Err(ProposeError::new(
            "E_SAVE_UNSUPPORTED_ASSUME_OVERRIDE",
            "`--save-proposal` cannot persist runs with speculative `--lift`/`--add` relaxation overrides",
        ));
    }
    if res.stale_base.is_some() || res.catalog_load_error.is_some() || res.budget_error {
        return Err(ProposeError::new(
            "E_WHAT_IF_NOT_PROVED",
            "cannot save proposal because `what-if` did not complete cleanly",
        ));
    }

    let selected = select_variant(res, save.variant_name.as_deref())?;
    if !is_clean_proved_variant(selected) {
        return Err(ProposeError::new(
            "E_WHAT_IF_NOT_PROVED",
            format!(
                "variant `{}` cannot be saved: verdict is `{}` (block_count={}, patch_errors={})",
                selected.name,
                selected.verdict,
                selected.block_count,
                selected.patch_errors.len()
            ),
        ));
    }

    let Some(ev_id) = selected.evidence_id.clone() else {
        return Err(ProposeError::new(
            "E_WHAT_IF_NOT_PROVED",
            format!(
                "variant `{}` has no clean proof evidence token",
                selected.name
            ),
        ));
    };

    if selected.effective_ops.is_empty() {
        return Err(ProposeError::new(
            "E_NO_CHANGES",
            format!(
                "variant `{}` contains zero op-lines; supply `--op` before `--save-proposal`",
                selected.name
            ),
        ));
    }

    let prop_req = ProposeRequest {
        base: res.base_digest.clone(),
        default_ns: req.default_ns.clone(),
        ops: selected.effective_ops.clone(),
        title: save.title.clone(),
        rationale: save.rationale.clone(),
        open_questions: save.open_questions.clone(),
        evidence: Some(ProposalEvidence {
            what_if: ev_id,
            variant: Some(selected.name.clone()),
        }),
        approval: ApprovalMode::Human,
        max_states: req.max_states,
        max_tokens: 2000,
        format: OutputFormat::Line,
    };

    let outcome = run_propose(session, &prop_req);
    if let Some(err) = outcome.error {
        return Err(err);
    }
    let Some(record) = outcome.proposal else {
        return Err(ProposeError::new(
            "E_INTERNAL",
            "proposal persistence succeeded without returning a record",
        ));
    };

    Ok(SavedWhatIfProposal {
        html_rel_path: proposal_html_rel_path(&record.id),
        id: record.id,
        status: record.status.as_str().to_owned(),
        variant: selected.name.clone(),
        evidence_id: record.evidence_id,
        normative_changes: record.normative_changes,
    })
}

fn select_variant<'a>(
    res: &'a WhatIfResult,
    requested: Option<&str>,
) -> Result<&'a VariantOutcome, ProposeError> {
    if let Some(name) = requested {
        return res.variants.iter().find(|v| v.name == name).ok_or_else(|| {
            let available: Vec<&str> = res.variants.iter().map(|v| v.name.as_str()).collect();
            ProposeError::new(
                "E_UNKNOWN_VARIANT",
                format!(
                    "variant `{name}` not found in `what-if` results (available: [{}])",
                    available.join(", ")
                ),
            )
        });
    }
    if let Some(cmp) = &res.compare
        && let Some(winner) = res.variants.iter().find(|v| v.name == cmp.pick)
    {
        return Ok(winner);
    }
    res.variants.first().ok_or_else(|| {
        ProposeError::new(
            "E_WHAT_IF_NOT_PROVED",
            "no variants were evaluated by `what-if`",
        )
    })
}

fn is_clean_proved_variant(v: &VariantOutcome) -> bool {
    v.block_count == 0
        && v.patch_errors.is_empty()
        && v.verdict.starts_with("BOUNDED_OK")
        && v.evidence_id.is_some()
}
