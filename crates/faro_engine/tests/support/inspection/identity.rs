controls!(
    resident,
    "T3.resident",
    "withdraw invalid or failed revisions, repair equals cold",
    |label| reload(label, false),
    "manifest-remove",
    "inaccessible",
    "remove-overlay",
    "close-overlay",
    "move-root",
    "broken",
    "repaired"
);
controls!(
    comparison,
    "T16.comparison",
    "cold and warm source, structure and claim records per 04 comparison cases",
    check_comparison,
    "inline-spread",
    "alias-only",
    "owner-switch",
    "header",
    "comments",
    "unicode",
    "path",
    "newline",
    "whitespace",
    "documentation",
    "selector",
    "default",
    "explicit3",
    "explicit6",
    "gate",
    "premise",
    "exclusion",
    "lock-order",
    "solver",
    "solver-availability",
    "kernel",
    "library",
    "profile",
    "membership",
    "options",
    "state-budget",
    "terminal",
    "webhook-removal",
    "evidence-only"
);
controls!(
    refresh,
    "T16.refresh",
    "empty resident on failure and recovery equals cold",
    |label| reload(label, true),
    "manifest-remove",
    "inaccessible",
    "invalid-body",
    "recovery"
);
controls!(
    isolation,
    "T16.isolation",
    "zero writes and no promotion or reuse",
    check_isolation,
    "source",
    "proposal",
    "cross-version",
    "stale-evidence",
    "stale-origin"
);
use cases::{pair, source};
use engine::catalog::snapshot::{Change, LoadError};
const MANIFEST: &str =
    "[catalog]\nname=\"orders\"\nfaro=\"0.3\"\nroot=\".faro\"\n[libs]\nstd=\"0.3\"\n";
const APP: &str = ".faro/app.faro";
const FILE: &str = "namespace App component c {port run() port work()} invariant bad {false} [enforces:[bad]] flow f for c.run {steps {s:c.work()}}";
struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("faro-m9i-{}-{name}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let temp = Self(fs::canonicalize(dir).unwrap());
        temp.put("faro.toml", MANIFEST);
        fs::create_dir(temp.0.join(".faro")).unwrap();
        temp.put(APP, FILE);
        temp.put(".faro/b.faro", "namespace B lock extra");
        temp
    }
    fn put(&self, path: &str, data: impl AsRef<[u8]>) {
        fs::write(self.0.join(path), data).unwrap();
    }
    fn disk(&self) -> Snapshot {
        Snapshot::load(&self.0).unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn install(
    slot: &mut Option<Analysis>,
    loaded: Result<Snapshot, LoadError>,
) -> Result<(), LoadError> {
    let old = slot.take().unwrap();
    *slot = Some(old.refresh(loaded)?);
    Ok(())
}
fn current(a: &Analysis, cold: &Analysis) {
    for scope in [Scope::Full, Scope::Public] {
        assert_eq!(view(a, &scope), view(cold, &scope));
    }
    if view(a, &Scope::Full).status == Validation::Checked {
        assert_eq!(
            proof(a, ProofOptions::default()),
            proof(cold, ProofOptions::default())
        );
    } else {
        assert!(
            a.assess(&Scope::Full, &ClaimRequest::All, ProofOptions::default())
                .is_err()
        );
    }
}
fn reload(label: &str, refresh: bool) {
    let temp = Temp::new(&format!("{label}-{refresh}"));
    let disk = temp.disk();
    let mut slot = Some(analyze(disk.clone()));
    let initial = proof(slot.as_ref().unwrap(), ProofOptions::default());
    assert_eq!(initial.verdict, Some(Verdict::Violated));
    match label {
        "manifest-remove" | "inaccessible" => {
            let (path, expected, restore) = if label == "manifest-remove" {
                fs::remove_file(temp.0.join("faro.toml")).unwrap();
                ("faro.toml", LoadError::Missing, MANIFEST)
            } else {
                temp.put(APP, [0xff]);
                (APP, LoadError::Unreadable, FILE)
            };
            let result = if refresh {
                disk.with_changes(&[])
            } else {
                Snapshot::load(&temp.0)
            };
            assert_eq!(install(&mut slot, result), Err(expected));
            assert!(slot.is_none());
            temp.put(path, restore);
            slot = Some(analyze(Snapshot::load(&temp.0.join(APP)).unwrap()));
        }
        "remove-overlay" => {
            install(&mut slot, disk.with_changes(&[Change::Delete(APP.into())])).unwrap();
            let empty = proof(slot.as_ref().unwrap(), ProofOptions::default());
            assert_eq!(empty.reasons, ["no_claims"]);
            assert!(empty.details.claims.is_empty());
            assert_eq!(
                install(&mut slot, disk.with_changes(&[Change::Manifest(None)])),
                Err(LoadError::Missing)
            );
            assert!(slot.is_none());
            slot = Some(analyze(temp.disk()));
        }
        "move-root" => {
            fs::create_dir(temp.0.join("other")).unwrap();
            temp.put("other/new.faro", "namespace New lock moved");
            let change = Change::Manifest(Some(MANIFEST.replace(".faro", "other")));
            install(&mut slot, disk.with_changes(std::slice::from_ref(&change))).unwrap();
            let a = slot.as_ref().unwrap();
            assert_eq!(changes(a).refresh.unwrap().parses, Some((0, 1)));
            assert_eq!(proof(a, ProofOptions::default()).reasons, ["no_claims"]);
            let overlay = disk.with_changes(&[change]).unwrap();
            current(slot.as_ref().unwrap(), &analyze(overlay.clone()));
            install(&mut slot, overlay.with_changes(&[Change::CloseManifest])).unwrap();
        }
        "close-overlay" => {
            temp.put(APP, format!("faro 0.2\n{FILE}"));
            let overlay = disk
                .with_changes(&[Change::Put(source(APP, FILE))])
                .unwrap();
            install(&mut slot, Ok(overlay.clone())).unwrap();
            current(slot.as_ref().unwrap(), &analyze(disk));
            install(
                &mut slot,
                overlay.with_changes(&[Change::Close(APP.into())]),
            )
            .unwrap();
            current(slot.as_ref().unwrap(), &analyze(temp.disk()));
            let invalid = view(slot.as_ref().unwrap(), &Scope::Full);
            assert_eq!(invalid.status, Validation::Invalid(Some(Stage::Header)));
            assert_eq!(
                invalid.details.diagnostics[0].code,
                "E_UNSUPPORTED_FARO_VERSION"
            );
            temp.put(APP, FILE);
            install(&mut slot, Snapshot::load(&temp.0)).unwrap();
        }
        "broken" | "repaired" | "invalid-body" | "recovery" => {
            let broken = Change::Put(source(APP, "namespace App component c {"));
            let bad = disk.with_changes(&[broken]).unwrap();
            install(&mut slot, Ok(bad.clone())).unwrap();
            current(slot.as_ref().unwrap(), &analyze(bad.clone()));
            let invalid = view(slot.as_ref().unwrap(), &Scope::Full);
            assert_eq!(invalid.status, Validation::Invalid(Some(Stage::Syntax)));
            assert_eq!(invalid.details.diagnostics[0].code, "E_PARSE");
            assert!(invalid.verdict.is_none() && invalid.details.claims.is_empty());
            let repaired = if matches!(label, "repaired" | "recovery") {
                bad.with_changes(&[Change::Close(APP.into())])
            } else {
                Snapshot::load(&temp.0)
            };
            install(&mut slot, repaired).unwrap();
        }
        _ => unreachable!(),
    }
    current(slot.as_ref().unwrap(), &analyze(temp.disk()));
    recovered(label, refresh, slot.as_ref().unwrap());
}
fn recovered(label: &str, refresh: bool, a: &Analysis) {
    if !refresh && let Some(root) = std::env::var_os("M9_VIEWS") {
        for scope in [Scope::Full, Scope::Public] {
            let r = view(a, &scope);
            let proof = a
                .assess(&scope, &ClaimRequest::All, ProofOptions::default())
                .unwrap()
                .inspect(&scope, &Selection::All, usize::MAX)
                .unwrap();
            assert_eq!(proof.verdict, Some(Verdict::Violated));
            let path = PathBuf::from(&root).join(format!("T3.resident.{label}.{scope:?}"));
            writeln!(fs::File::create_new(path).unwrap(), "{r:?}\n{proof:?}").unwrap();
        }
    }
    let mut files = [
        source("app.faro", FILE),
        source("b.faro", "namespace B lock extra"),
    ];
    for _ in 0..2 {
        let synthetic = analyze(loaded(&files));
        let compare = |mut managed: Inspection, fresh: Inspection| {
            assert!(!managed.synthetic_versions);
            assert!(fresh.synthetic_versions);
            managed.synthetic_versions = true;
            assert_eq!(managed, fresh);
        };
        for scope in [Scope::Full, Scope::Public] {
            compare(view(a, &scope), view(&synthetic, &scope));
        }
        compare(
            proof(a, ProofOptions::default()),
            proof(&synthetic, ProofOptions::default()),
        );
        files.reverse();
    }
}
fn check_comparison(label: &str) {
    if label == "inline-spread" {
        managed_example();
    }
    let p = pair(label);
    let initial = analyze(loaded(&p.before));
    let old = proof(&initial, p.old);
    let warm = initial.refresh(Ok(loaded(&p.after))).unwrap();
    let info = changes(&warm).refresh.unwrap();
    assert_eq!(info.same_source, Some(p.same_source), "{label}");
    assert_eq!(info.same_ownership, Some(p.same_ownership), "{label}");
    assert_eq!(info.same_model, Some(p.same_model), "{label}");
    let hits = p
        .after
        .iter()
        .filter(|f| {
            p.before
                .iter()
                .any(|b| b.path == f.path && b.text == f.text)
        })
        .count();
    assert_eq!(info.parses, Some((hits, p.after.len() - hits)), "{label}");
    let now = proof(&warm, p.new);
    let mut files = p.after;
    for _ in 0..2 {
        let cold = analyze(loaded(&files));
        assert!(same(&now, &proof(&cold, p.new)), "{label}");
        for scope in [Scope::Public, Scope::Full] {
            assert_eq!(view(&warm, &scope), view(&cold, &scope));
        }
        files.reverse();
    }
    match label {
        "state-budget" => {
            assert!(old.details.coverage[0].search.as_ref().unwrap().capped);
            assert!(!now.details.coverage[0].search.as_ref().unwrap().capped);
        }
        "inline-spread" => {
            assert_eq!(now.details.expansion.unwrap().0, 37);
            for v in [old, now] {
                assert_eq!(
                    v.details
                        .claims
                        .iter()
                        .filter(|c| c.verdict == Some(Verdict::Unknown))
                        .map(|c| c.kind)
                        .collect::<Vec<_>>(),
                    ["delivery", "fifo"]
                );
            }
        }
        "owner-switch" => assert_ne!(old.details.dependencies, now.details.dependencies),
        "terminal" | "webhook-removal" => assert!(
            changes(&warm)
                .impacts
                .iter()
                .any(|r| r.kind == ChangeKind::Removed)
        ),
        _ => {}
    }
    verify_comparison(label, &warm, p.new);
}
fn check_isolation(label: &str) {
    let temp = Temp::new(label);
    let base = temp.disk();
    let a = analyze(base.clone());
    let old = proof(&a, ProofOptions::default());
    let sidecar = "proposal.json";
    temp.put(sidecar, "historical v0.2 success");
    let text = match label {
        "cross-version" => format!("faro 0.2\n{FILE}"),
        "stale-evidence" => FILE.replace("false", "true"),
        "stale-origin" => format!("// 雪🛟\n{FILE}"),
        "proposal" => format!("{FILE}\n"),
        "source" => format!("{FILE} // scratch"),
        _ => unreachable!(),
    };
    let overlay = base
        .with_changes(&[Change::Put(source(APP, &text))])
        .unwrap();
    let next = a.refresh(Ok(overlay.clone())).unwrap();
    let mut slot = Some(next);
    current(slot.as_ref().unwrap(), &analyze(overlay));
    let a = slot.as_ref().unwrap();
    if label == "cross-version" {
        assert_eq!(
            view(a, &Scope::Full).status,
            Validation::Invalid(Some(Stage::Header))
        );
    } else {
        assert_eq!(changes(a).refresh.unwrap().same_source, Some(false));
        let report = proof(a, ProofOptions::default());
        if label == "stale-evidence" {
            assert!(!report.presence.violations);
        }
        if label == "stale-origin" {
            assert_ne!(old.details.claims, report.details.claims);
        }
    }
    install(&mut slot, Snapshot::load(&temp.0)).unwrap();
    assert_eq!(proof(slot.as_ref().unwrap(), ProofOptions::default()), old);
    assert_eq!(fs::read_to_string(temp.0.join(APP)).unwrap(), FILE);
    assert_eq!(
        fs::read_to_string(temp.0.join(sidecar)).unwrap(),
        "historical v0.2 success"
    );
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 3);
    assert_eq!(fs::read_dir(temp.0.join(".faro")).unwrap().count(), 2);
}
include!("example.rs");
