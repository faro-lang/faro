//! Owned, authorized rendering inputs. No access to declarations or resolution.
#![expect(
    clippy::redundant_pub_crate,
    reason = "Keep the rendering boundary explicit even if the parent is reopened"
)]
use std::collections::BTreeSet;

/// Stable identity before duplicate replacement.
#[derive(Clone)]
pub(crate) struct NameCandidate {
    pub(crate) fqn: String,
    pub(crate) namespace: String,
    pub(crate) schema: String,
}

/// Ordered schema facts after audience selection.
pub(crate) struct Table {
    pub(crate) name: NameCandidate,
    pub(crate) datastore_label: String,
    pub(crate) columns: Vec<Column>,
    pub(crate) primary: BTreeSet<Vec<String>>,
    pub(crate) unique: BTreeSet<Vec<String>>,
    pub(crate) references: Vec<Reference>,
}

/// A visible constraint in declaration order.
pub(crate) struct Reference {
    pub(crate) local: Vec<String>,
    pub(crate) target: String,
    pub(crate) remote: Vec<String>,
    pub(crate) deferred: bool,
}

/// Never carry an excluded target's identity.
pub(crate) enum ColumnReference {
    Visible(Reference),
    Outside,
}

/// Flags and default belong only to the declaring column.
pub(crate) struct Column {
    pub(crate) name: String,
    pub(crate) nullable: bool,
    pub(crate) primary: bool,
    pub(crate) identity: bool,
    pub(crate) shape: Shape,
    pub(crate) default: Option<DefaultValue>,
    pub(crate) reference: Option<ColumnReference>,
}

/// An explicit null differs from no default.
pub(crate) enum DefaultValue {
    Number(String),
    Bool(bool),
    Tag(String),
    String(String),
    Null,
}

/// Resolved type with distinct outcomes for lossy projections.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    Bool,
    Uuid,
    Integer {
        lo: Option<i128>,
        hi: Option<i128>,
        overflow: bool,
    },
    Decimal {
        precision: String,
        scale: String,
        rounding: String,
    },
    Text {
        lo: Option<String>,
        hi: Option<String>,
        bytes: bool,
    },
    Bytes {
        lo: Option<String>,
        hi: Option<String>,
    },
    Instant {
        millis: bool,
    },
    Enum(Vec<String>),
    Opaque(Option<String>),
    Aggregate,
    Composite,
    /// References inherit storage only, never constraints or annotations.
    BaseOnly(BaseShape),
    Missing,
    Recursive,
    CompositeKey,
    Unsupported,
    Depth,
    Void,
}

/// Fixed-size reference facts. No tag list, label, check or nested target can be retained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BaseShape {
    Bool,
    Uuid,
    Integer {
        lo: Option<i128>,
        hi: Option<i128>,
        overflow: bool,
    },
    Decimal(Option<(u32, u32)>),
    Text,
    Bytes,
    Instant,
    Enum,
    Opaque,
    Aggregate,
    Composite,
    Missing,
    Recursive,
    CompositeKey,
    Unsupported,
    Depth,
    Void,
}

impl Shape {
    /// Discard inherited annotations while preserving the inputs to storage selection.
    pub(crate) fn base(&self) -> BaseShape {
        match self {
            Self::BaseOnly(base) => *base,
            Self::Bool => BaseShape::Bool,
            Self::Uuid => BaseShape::Uuid,
            Self::Integer { lo, hi, overflow } => BaseShape::Integer {
                lo: *lo,
                hi: *hi,
                overflow: *overflow,
            },
            Self::Decimal {
                precision, scale, ..
            } => {
                let digits = |s: &str| s.replace('_', "").parse().ok();
                BaseShape::Decimal(digits(precision).zip(digits(scale)))
            }
            Self::Text { .. } => BaseShape::Text,
            Self::Bytes { .. } => BaseShape::Bytes,
            Self::Instant { .. } => BaseShape::Instant,
            Self::Enum(_) => BaseShape::Enum,
            Self::Opaque(_) => BaseShape::Opaque,
            Self::Aggregate => BaseShape::Aggregate,
            Self::Composite => BaseShape::Composite,
            Self::Missing => BaseShape::Missing,
            Self::Recursive => BaseShape::Recursive,
            Self::CompositeKey => BaseShape::CompositeKey,
            Self::Unsupported => BaseShape::Unsupported,
            Self::Depth => BaseShape::Depth,
            Self::Void => BaseShape::Void,
        }
    }
}
