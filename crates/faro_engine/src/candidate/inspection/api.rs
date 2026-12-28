//! Detached evidence. None of these values is a key into the underlying model.
use super::{ProofOptions, Scope, Selection};
use crate::candidate::Stage;
use faro_syntax::diag::Utf16Range;

/// A public description of one owner, with namespace and containment kept distinct.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Identity {
    /// Exact declaration namespace.
    pub namespace: String,
    /// Outermost declaration first, excluding namespace segments.
    pub path: Vec<Member>,
}

/// One visible step of lexical containment.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Member {
    /// Declaration kind.
    pub kind: String,
    /// Local binding.
    pub name: String,
    /// Producing rule, library version and product role, when generated.
    pub generated: Option<(&'static str, &'static str, &'static str)>,
}

/// One independently navigable range on the inspected revision.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Site {
    /// Catalog-relative file.
    pub path: String,
    /// Half-open UTF-8 bytes.
    pub start: usize,
    /// Exclusive end in original bytes.
    pub end: usize,
    /// Same half-open range in UTF-16.
    pub utf16: Utf16Range,
}

/// A permitted producer, application or operand, ordered from receiver to source.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Origin {
    /// Semantic role, e.g. application, selected default or resource.
    pub role: &'static str,
    /// Declaration responsible for this contribution.
    pub owner: Identity,
    /// Exact location when file access is available.
    pub site: Option<Site>,
    /// Authorized authored spelling or rule name, if applicable.
    pub spelling: Option<String>,
}

/// A visible diagnostic. A hidden primary never adopts a caller's site as its own.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diagnostic {
    /// Stable code.
    pub code: &'static str,
    /// Safe guidance.
    pub message: String,
    /// Authored location, when permitted.
    pub primary: Option<Site>,
    /// Visible evidence in semantic order.
    pub related: Vec<Site>,
    /// Ordered chains including any visible application context.
    pub producers: Vec<Vec<Origin>>,
    /// Some evidence was withheld.
    pub restricted: bool,
}

/// An effective value, with owner references kept distinct from scalar spellings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Setting {
    /// Destination or symbolic set.
    pub owner: Identity,
    /// Setting name.
    pub key: String,
    /// Effective scalar or choice, or the kind of non-scalar value.
    pub value: String,
    /// Ordered, authorized operands. These are never kernel indices.
    pub resources: Vec<Identity>,
    /// Explicit, inherited, generated or implicit provenance.
    pub chain: Vec<Origin>,
    /// A withheld contribution, independent of clipping.
    pub restricted: bool,
}

/// Human-review metadata, independent of the executable assumption.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Premise {
    /// Visible declaration.
    pub owner: Identity,
    /// Optional authored documentation.
    pub description: Option<String>,
    /// Authored rationale, decoded by the syntax parser.
    pub rationale: String,
}

/// A visible source dependency or inferred relationship.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Dependency {
    /// Reference kind. A `column value` identifies the public opaque type
    /// of a column and implies no authored relationship or navigation right.
    pub kind: &'static str,
    /// Declaration containing the consumer.
    pub consumer: Identity,
    /// Authored route in hop order, empty for a column value.
    pub route: Vec<Identity>,
    /// Resolved target.
    pub target: Identity,
    /// Occurrence in the consumer, absent for a column value.
    pub site: Option<Site>,
}

/// Per-actor effect of an authorization decision.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Activation {
    /// Actor whose choices are in force.
    pub actor: Identity,
    /// Invoked operation.
    pub operation: Identity,
    /// Owner of the choice.
    pub owner: Identity,
    /// Gate or ledger name.
    pub field: &'static str,
    /// Actual selected behavior.
    pub used: String,
    /// Whether the request took effect.
    pub active: bool,
    /// Visible contributing premises.
    pub premises: Vec<Identity>,
    /// Visible unmet premises.
    pub missing: Vec<Identity>,
    /// Visible vetoes and exclusions.
    pub veto: Vec<Identity>,
    /// At least one contributor is withheld.
    pub restricted: bool,
}

/// Independent proof outcome. Unrequested work has no verdict.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Verdict {
    /// Bounded check completed.
    Proved,
    /// Insufficient evidence to conclude.
    Unknown,
    /// At least one established violation.
    Violated,
}

/// One limitation. Withheld parameters are absent.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Limitation {
    /// Stable failure family.
    pub category: &'static str,
    /// Missing evidence or unsupported dimension.
    pub dimension: Option<&'static str>,
    /// Actual and supported bounds.
    pub bounds: Option<(i128, i128)>,
}

/// A visible witness with independently authorized source and execution evidence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Witness {
    /// Witness class.
    pub code: &'static str,
    /// Checked occurrence.
    pub primary: Option<Site>,
    /// Other visible participants, in order.
    pub related: Vec<Site>,
    /// Ordered, structured steps. Withheld paths are never replayable.
    pub trace: Vec<Step>,
    /// Missing steps or sites. Never assume adjacency when set.
    pub restricted: bool,
}

/// One checked transition, without rendered model strings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Step {
    /// Event category.
    pub kind: &'static str,
    /// Verified participants.
    pub owners: Vec<Identity>,
    /// Machine state tags and counters from the admitted witness, full authority only.
    pub machines: Vec<MachineState>,
    /// Attempted value for counter overflow.
    pub attempted: Option<i16>,
}

/// State of one observed machine on a witness step.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MachineState {
    /// Structural machine identity.
    pub machine: Identity,
    /// State of the first instance in the shared trace snapshot.
    pub state: String,
    /// Current counter values by name.
    pub counters: std::collections::BTreeMap<String, i8>,
}

/// One visible obligation or work explicitly outside the proof.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Claim {
    /// Claim kind.
    pub kind: &'static str,
    /// Checked declaration.
    pub owner: Identity,
    /// Direction of the runtime check.
    pub entry: Option<Identity>,
    /// Checked exit or declaration.
    pub site: Option<Site>,
    /// Absent for unassessed work.
    pub verdict: Option<Verdict>,
    /// Reached, unreachable, undetermined, or not checked.
    pub trigger: &'static str,
    /// Every independent unresolved category, including on violations.
    pub reasons: Vec<Limitation>,
    /// Established witnesses.
    pub witnesses: Vec<Witness>,
    /// Independent mutation advisory or unavailability.
    pub vacuity: Option<&'static str>,
}

/// Directional coverage. Raw search measurements are available only for full inspection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Coverage {
    /// Entry flow.
    pub entry: Identity,
    /// Potential actors.
    pub available: Vec<Identity>,
    /// Actors selected by the model.
    pub selected: Vec<Identity>,
    /// Actually visited roots.
    pub explored: Vec<Identity>,
    /// Omitted actors.
    pub omitted: Vec<Identity>,
    /// Seed eligibility before bounded search.
    pub seeds: Vec<(Identity, String)>,
    /// Unfiltered exploration measurements.
    pub search: Option<Search>,
}

/// Actual measurements from one execution of the shared explorer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Search {
    /// Canonical roots entered into the frontier.
    pub roots: usize,
    /// Visited states.
    pub visited: usize,
    /// Maximum live queue length.
    pub frontier: usize,
    /// Maximum discovery depth.
    pub depth: usize,
    /// Initial machine state vectors, in corresponding machine order.
    pub initial: Vec<Vec<(Identity, Vec<String>)>>,
    /// Search hit a state cap.
    pub capped: bool,
    /// Search stopped early.
    pub stopped: bool,
}

/// Selected proof and configuration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Configuration {
    /// Supplied options.
    pub requested: ProofOptions,
    /// Actual kernel settings.
    pub effective: ProofOptions,
    /// Executed implementation and lowerings.
    pub kernel: &'static str,
    /// Exact backend version when the solver reports one.
    pub solver_version: Option<String>,
    /// All required verification identity facts were established. A known
    /// absent backend has a definite identity even when a missing query
    /// result leaves the verdict unknown. This never authorizes proof reuse.
    pub inputs_complete: bool,
    /// Active solver or none.
    pub solver: &'static str,
}

/// Projected facts, clipped only at complete records.
#[cfg_attr(not(test), derive(Debug))]
#[derive(Clone, Default, Eq, PartialEq)]
pub struct Details {
    /// Parse and comparison facts on an explicit changes request.
    pub refresh: Option<crate::candidate::Refresh>,
    /// Authorized effects over the union of both revisions.
    pub impacts: Vec<crate::candidate::Impact>,
    /// Validation, activation and proof diagnostics.
    pub diagnostics: Vec<Diagnostic>,
    /// Inspected claims and explicitly unassessed evidence.
    pub claims: Vec<Claim>,
    /// Original and actual configuration.
    pub configuration: Option<Configuration>,
    /// Claim execution coverage by entry.
    pub coverage: Vec<Coverage>,
    /// Rationale and documentation for visible premise declarations.
    pub premises: Vec<Premise>,
    /// Ordered visible declarations and locations.
    pub declarations: Vec<Origin>,
    /// Effective choices and provenance.
    pub settings: Vec<Setting>,
    /// Per-operation behavior.
    pub activation: Vec<Activation>,
    /// Dependencies for impact preview.
    pub dependencies: Vec<Dependency>,
    /// Full authority only. Logical work and maximum expansion depth.
    pub expansion: Option<(usize, usize)>,
    #[cfg(test)]
    pub(in crate::candidate) summary: Option<super::operations::changes::Summary>,
    #[cfg(test)]
    pub(in crate::candidate) operations: Vec<super::operations::paths::Operation>,
    #[cfg(test)]
    pub(in crate::candidate) replay: Vec<super::operations::paths::Segment>,
}

// Keep the pre-operational representation byte-for-byte, including pretty Debug.
#[cfg(test)]
impl std::fmt::Debug for Details {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Details");
        d.field("refresh", &self.refresh)
            .field("impacts", &self.impacts)
            .field("diagnostics", &self.diagnostics)
            .field("claims", &self.claims)
            .field("configuration", &self.configuration)
            .field("coverage", &self.coverage)
            .field("premises", &self.premises)
            .field("declarations", &self.declarations)
            .field("settings", &self.settings)
            .field("activation", &self.activation)
            .field("dependencies", &self.dependencies)
            .field("expansion", &self.expansion);
        if let Some(summary) = self.summary {
            d.field("summary", &summary);
        }
        if !self.operations.is_empty() {
            d.field("operations", &self.operations);
        }
        if !self.replay.is_empty() {
            d.field("replay", &self.replay);
        }
        d.finish()
    }
}

/// Validation on the actual revision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Validation {
    /// Rejected. Only unrestricted inspections can report the internal stage.
    Invalid(Option<Stage>),
    /// Static validation completed.
    Checked,
}

/// Independent aggregate indicators, including hidden claims.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Presence {
    /// Any established violation.
    pub violations: bool,
    /// Any unresolved work within the requested proof.
    pub unknowns: bool,
}

/// Mandatory summary and optional detail, entirely scoped before charging.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Inspection {
    /// True for standalone or synthetic inputs. Managed scratch and
    /// overlay revisions retain the manifest's version authority.
    pub synthetic_versions: bool,
    /// Language and library pair required by this compiler. An invalid
    /// selector is reported separately in its diagnostic.
    pub versions: (&'static str, &'static str),
    /// Actual viewer.
    pub scope: Scope,
    /// Requested projection.
    pub selection: Selection,
    /// Validation status.
    pub status: Validation,
    /// Proof scope, or not checked.
    pub proof: &'static str,
    /// Authorized proof targets. Omitted targets never change the aggregate.
    pub targets: Vec<Identity>,
    /// Aggregate over the requested proof scope, independent of projection.
    pub verdict: Option<Verdict>,
    /// Both violation and uncertainty may be present.
    pub presence: Presence,
    /// All applicable unresolved families.
    pub reasons: Vec<&'static str>,
    /// At least one relevant fact was withheld.
    pub restricted: bool,
    /// At least one permitted record did not fit.
    pub truncated: bool,
    /// Minimum token budget for this summary.
    pub summary_cost: usize,
    /// Actual output charge.
    pub cost: usize,
    /// Permitted facts that fit.
    pub details: Details,
}
