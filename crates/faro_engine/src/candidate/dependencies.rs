//! Reverse indexes for this revision only. Source dependencies and actual
//! suppliers are separate so a reference never implies selection or access.

use super::{
    binding::SourceGraph,
    graph::Index,
    identity::{DeclId, RefId, SiteId},
    origins::{FrameId, OriginId, Site, Slot},
};
use faro_syntax::syntax::authored::Setting;
use std::collections::BTreeMap;

/// A written source reference or import. Follow it in the checked graph
/// to recover the full route, spelling, author and token sites.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Written {
    Reference(RefId),
    Header(DeclId),
}

/// Index into the shared table of written references.
type UseId = usize;

/// Map a declaration back to every written or expanded occurrence.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Dependencies {
    /// Each reference stored once irrespective of the number of hops.
    pub written: Vec<Written>,
    /// Uses of settled targets, intervening aliases and owners.
    pub resolved: BTreeMap<DeclId, Vec<UseId>>,
    /// Lookups that depended on an accessible product being absent.
    pub absent: BTreeMap<DeclId, Vec<UseId>>,
    /// Written references within one body item, in operand order.
    pub operands: BTreeMap<(Site, usize), Vec<UseId>>,
    /// Back to the exact field or spread containing each operand.
    pub containing: BTreeMap<UseId, (Site, usize)>,
    /// Every list occurrence, including the independent symbolic root.
    pub instances: BTreeMap<Site, Vec<FrameId>>,
    /// All applications of a written field, in visit order.
    pub fields: BTreeMap<(Site, usize), Vec<OriginId>>,
    /// Defaulted slots indexed by definition and formal position.
    pub selected: BTreeMap<(Site, usize), Vec<Slot>>,
    /// Overridden defaults, even for an equal supplied value.
    pub skipped: BTreeMap<(Site, usize), Vec<Slot>>,
    /// Immediate downstream slots reached by forwarding.
    pub forwarded: BTreeMap<Slot, Vec<Slot>>,
    /// Fields directly supplied by each slot.
    pub outputs: BTreeMap<Slot, Vec<OriginId>>,
}

impl Dependencies {
    /// Attach original reference handles by their exact author and half-open
    /// token extents. This includes direct-only inline premises without a Fact.
    pub fn link(&mut self, index: &Index<'_>, sites: &BTreeMap<&SiteId, Site>) {
        let mut refs = BTreeMap::new();
        for (i, written) in self.written.iter().enumerate() {
            if let Written::Reference(id) = written {
                refs.insert((&id.author, id.offset), i);
            }
        }
        for (&site, &id) in sites {
            if let Some((file, items)) = index.input(site) {
                for (ordinal, item) in items.iter().enumerate() {
                    let node = match item {
                        Setting::Named { node, .. } | Setting::Spread { node, .. } => *node,
                        Setting::Flag { .. } => continue,
                    };
                    let span = file.span(node);
                    let key = (id, ordinal);
                    for (_, &reference) in
                        refs.range((&site.owner, span.start)..(&site.owner, span.end))
                    {
                        self.operands.entry(key).or_default().push(reference);
                        self.containing.insert(reference, key);
                    }
                }
            }
        }
    }

    /// Index checked author-scope decisions, including unused aliases and
    /// definitions. No lookup is reopened during expansion.
    pub fn new(source: &SourceGraph) -> Self {
        let mut result = Self::default();
        for (alias, target) in &source.table.imports {
            let id = result.written.len();
            result.written.push(Written::Header(alias.clone()));
            result.resolved.entry(target.clone()).or_default().push(id);
        }
        let items = source
            .table
            .uses
            .iter()
            .map(|(alias, lookup)| (Written::Header(alias.clone()), lookup));
        let references = source
            .references
            .iter()
            .map(|(id, r)| (Written::Reference(id.clone()), &r.lookup));
        for (written, lookup) in items.chain(references) {
            // CheckedGraph admits only settled references.
            if let Some(route) = lookup.settled() {
                let id = result.written.len();
                result.written.push(written);
                for target in route.hops.iter().chain([&route.target]) {
                    result.resolved.entry(target.clone()).or_default().push(id);
                }
                for product in &route.absent {
                    result.absent.entry(product.clone()).or_default().push(id);
                }
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        candidate::{
            identity::{Kind, Origin, Top},
            substitute::Contributions,
        },
        catalog::snapshot::{Snapshot, Source},
    };

    fn expand(files: &[(&str, &str)]) -> Contributions {
        let sources: Vec<_> = files
            .iter()
            .map(|(path, text)| Source {
                path: (*path).into(),
                text: (*text).into(),
            })
            .collect();
        let input = Snapshot::synthetic(&sources).unwrap();
        let expected = if files.iter().any(|(path, _)| *path == "app.faro") {
            &["E_LIB_HIDDEN_ASSUMPTION"][..]
        } else {
            &[]
        };
        crate::candidate::check_destination(&input, expected);
        crate::candidate::expanded(&input).unwrap().1
    }

    #[test]
    fn generation_and_same_display_authored_references_stay_separate() {
        let mut files = [
            ("app.faro", "namespace App\npub @std::bus::message Topic"),
            (
                "app/topic.faro",
                "namespace App::Topic\npub obligation Pending",
            ),
            (
                "reader.faro",
                "namespace Reader\nimport App as Owner\nimport App::Topic as Nested\ninvariant i { obligation.active(Owner::Topic::Pending) }\ninvariant j { obligation.active(Nested::Pending) }",
            ),
        ];
        let result = expand(&files);
        files.reverse();
        assert_eq!(result, expand(&files));
        let deps = result.dependencies;
        let generated = DeclId::file(&["App".into()])
            .child(Kind::Generator, "Topic", Origin::Instance)
            .child(
                Kind::Top(Top::Obligation),
                "Pending",
                Origin::Product {
                    rule: "std::bus::message",
                    version: "0.3",
                    role: "Pending",
                },
            );
        let authored = DeclId::file(&["App".into(), "Topic".into()]).child(
            Kind::Top(Top::Obligation),
            "Pending",
            Origin::Authored,
        );
        for (target, name) in [(&generated, "i"), (&authored, "j")] {
            let ids = &deps.resolved[target];
            assert_eq!(ids.len(), 1);
            let Written::Reference(reference) = &deps.written[ids[0]] else {
                panic!()
            };
            assert_eq!(reference.author.name(), name);
        }
        assert!(deps.absent.is_empty());
    }

    #[test]
    fn omitted_product_competitor_is_a_dependency_only_when_accessible() {
        let result = expand(&[
            (
                "topic.faro",
                "namespace Topic\npub attrs Pending = [rank: 1]",
            ),
            (
                "app.faro",
                "namespace App\nuse Topic::Pending as choose\n[terminal: true] @std::bus::message Topic\nattrs unused = [...choose]",
            ),
        ]);
        let deps = result.dependencies;
        assert_eq!(deps.absent.len(), 1);
        let (member, ids) = deps.absent.first_key_value().unwrap();
        assert_eq!(member.name(), "Pending");
        assert_eq!(member.parent().unwrap().kind(), Kind::Generator);
        assert!(!deps.resolved.contains_key(member));
        let chosen = DeclId::file(&["Topic".into()]).child(Kind::Set, "Pending", Origin::Authored);
        assert_eq!(ids.len(), 2);
        assert_eq!(&deps.resolved[&chosen], ids);
        let hidden = expand(&[
            ("app.faro", "namespace App\n@std::bus::message Topic"),
            (
                "app/topic.faro",
                "namespace App::Topic\npub attrs Pending = [rank: 1]",
            ),
            (
                "reader.faro",
                "namespace Reader\n[...App::Topic::Pending] lock gate",
            ),
        ]);
        assert!(hidden.dependencies.absent.is_empty());
        assert!(!hidden.dependencies.resolved.contains_key(member));
    }

    #[test]
    fn resource_homonyms_and_unused_facade_aliases_keep_definition_identity() {
        let files = [
            (
                "a.faro",
                "namespace A\npub attrs serialized = [...guarded]\nattrs guarded = [atomic: lock(gate)]\npub lock gate",
            ),
            (
                "f.faro",
                "namespace F\npub import A::{serialized as writable, serialized as other}",
            ),
            (
                "b.faro",
                "namespace B\nimport F as Api\nuse Api::{writable as policy}\nlock gate\nattrs guarded = [atomic: none]\ncomponent ledger { [...policy] port write() [...guarded] port preview() }",
            ),
        ];
        let result = expand(&files);
        let deps = result.dependencies;
        let a = DeclId::file(&["A".into()]);
        let gate = a.child(Kind::Top(Top::Lock), "gate", Origin::Authored);
        let ids = &deps.resolved[&gate];
        assert_eq!(ids.len(), 1);
        let Written::Reference(reference) = &deps.written[ids[0]] else {
            panic!()
        };
        assert_eq!(
            reference.author,
            a.child(Kind::Set, "guarded", Origin::Authored)
        );
        assert_eq!(
            deps.resolved
                .keys()
                .filter(|id| id.name() == "gate")
                .count(),
            1
        );
        let uses = &deps.resolved[&a.child(Kind::Set, "serialized", Origin::Authored)];
        assert_eq!(uses.len(), 4);
        assert!(
            uses.iter()
                .any(|id| matches!(&deps.written[*id], Written::Header(h) if h.name()=="other"))
        );
        let site = result
            .arena
            .sites
            .iter()
            .position(|site| site.owner == reference.author)
            .unwrap();
        assert_eq!(deps.containing[&ids[0]], (site, 0));
        assert_eq!(&deps.operands[&(site, 0)], ids);
        assert_eq!(deps.fields[&(site, 0)].len(), 3);
        assert_eq!(deps.instances[&site].len(), 3);
    }
}
