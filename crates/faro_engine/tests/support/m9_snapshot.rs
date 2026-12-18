//! Shared inputs and independently authored expectations. This file is compiled
//! both by the public integration test and by the owning engine unit tests.

use super::Status;
use super::engine::{
    candidate::{Scope, Selection, Stage, Validation, analyze},
    catalog::snapshot::{Change, LoadError, Snapshot, Source},
    diag::Span,
};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

const MANIFEST: &str =
    "[catalog]\nname = \"orders\"\nfaro = \"0.3\"\nroot = \".faro\"\n\n[libs]\nstd = \"0.3\"\n";
const FILE: &str = "namespace App\n";
const PATH: &str = ".faro/app.faro";
const TOML: &str = "faro.toml";
const APP: &str = "app.faro";
const BAD: &str = "faro 0.2\nnamespace App\n";
const GOOD: &str = "faro 0.3\nnamespace App\n";
const OK: Status = Status::Checked;
const INVALID: &str = "E_VERSION_INVALID";
const REQUIRED: &str = "E_VERSION_REQUIRED";
const WRONG: &str = "E_UNSUPPORTED_FARO_VERSION";
const STD: &str = "E_UNSUPPORTED_STD_VERSION";
const PAIR: &str = "E_UNSUPPORTED_FARO_VERSION and E_UNSUPPORTED_STD_VERSION independently";
const FRESH: &str = "fresh full inventory, same byte spans, no stale output on failure";
const NO_CONSENT: &str = "no hidden consent diagnostic";

pub struct Temp {
    pub dir: PathBuf,
}

impl Temp {
    pub fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = loop {
            let path = std::env::temp_dir().join(format!(
                "faro-m9c-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => break fs::canonicalize(&path).unwrap(),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("{error}"),
            }
        };
        fs::create_dir(dir.join(".faro")).unwrap();
        fs::write(dir.join(TOML), MANIFEST).unwrap();
        fs::write(dir.join(PATH), FILE).unwrap();
        Self { dir }
    }

    fn load(&self) -> Snapshot {
        Snapshot::load(&self.dir).unwrap()
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.dir).unwrap();
    }
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Check {
    pub code: &'static str,
    pub path: &'static str,
    pub span: Span,
    pub related: Vec<(&'static str, Span)>,
}

impl Check {
    const fn new(code: &'static str, path: &'static str, span: Span) -> Self {
        Self {
            code,
            path,
            span,
            related: Vec::new(),
        }
    }

    fn with(mut self, path: &'static str, span: Span) -> Self {
        self.related.push((path, span));
        self
    }
}

pub struct Case {
    pub id: String,
    pub expected: &'static str,
    pub status: Result<Status, &'static str>,
    pub checks: Vec<Check>,
    pub manifest: Option<String>,
    pub files: BTreeMap<String, String>,
}

impl Case {
    fn new(suite: &str, name: &str, expected: &'static str) -> Self {
        Self {
            id: format!("{suite}.{name}"),
            expected,
            status: Ok(OK),
            checks: Vec::new(),
            manifest: Some(MANIFEST.into()),
            files: BTreeMap::from([(APP.into(), FILE.into())]),
        }
    }

    fn invalid(&mut self, stage: Stage, check: Check) {
        self.status = Ok(Status::Invalid(stage));
        self.checks.push(check);
    }

    fn file(&mut self, path: &str, text: &str) {
        self.files.insert(path.into(), text.into());
    }

    fn header(&mut self, path: &'static str, code: &'static str, span: Span) {
        let selector = find(MANIFEST, "\"0.3\"");
        self.invalid(
            Stage::Header,
            Check::new(code, path, span).with(TOML, selector),
        );
    }
}

type Loaded = Result<Snapshot, LoadError>;

fn find(text: &str, token: &str) -> Span {
    let i = text.find(token).unwrap();
    Span::new(i, i + token.len())
}

fn last(text: &str, token: &str) -> Span {
    let i = text.rfind(token).unwrap();
    Span::new(i, i + token.len())
}

fn put(path: &str, text: &str) -> Change {
    Change::Put(Source {
        path: path.into(),
        text: text.into(),
    })
}

fn check(snapshot: &Snapshot, status: Status) {
    assert_eq!(
        analyze(snapshot.clone())
            .inspect(&Scope::Full, &Selection::All, usize::MAX)
            .unwrap()
            .status,
        match status {
            Status::Checked => Validation::Checked,
            Status::Invalid(stage) => Validation::Invalid(Some(stage)),
        }
    );
}

fn submit(case: &Case, input: Loaded, run: &mut impl FnMut(&Case, Loaded)) {
    assert!(!case.id.is_empty() && !case.expected.is_empty());
    assert_eq!(
        matches!(case.status, Ok(Status::Invalid(_))),
        !case.checks.is_empty()
    );
    if let Ok(snapshot) = &input {
        let cold = analyze(snapshot.clone());
        let warm = analyze(snapshot.clone())
            .refresh(Ok(snapshot.clone()))
            .unwrap();
        for scope in [Scope::Full, Scope::Public] {
            let a = cold.inspect(&scope, &Selection::All, usize::MAX).unwrap();
            assert_eq!(a.synthetic_versions, case.manifest.is_none(), "{}", case.id);
            assert_eq!(
                a,
                warm.inspect(&scope, &Selection::All, usize::MAX).unwrap()
            );
        }
    }
    run(case, input);
}

fn selectors(case: &Case, v: &super::engine::candidate::Inspection) {
    assert_eq!(case.checks.len(), v.details.diagnostics.len());
    for (index, (check, d)) in case.checks.iter().zip(&v.details.diagnostics).enumerate() {
        let (key, expected) = match check.code {
            "E_UNSUPPORTED_LIBRARY" => ("library", "std"),
            _ if check.path != TOML => ("header", "0.3"),
            STD => ("std", "0.3"),
            REQUIRED
                if index == 1
                    || case.id.ends_with("no-std")
                    || case.id.ends_with("absent-libs") =>
            {
                ("std", "0.3")
            }
            INVALID if case.id.ends_with("-std") => ("std", "0.3"),
            _ => ("faro", "0.3"),
        };
        let text = if check.path == TOML {
            case.manifest.as_ref().unwrap()
        } else {
            &case.files[check.path]
        };
        let observed = if check.span.start == check.span.end {
            "<missing>"
        } else {
            &text[check.span.start..check.span.end]
        };
        assert_eq!(d.code, check.code);
        assert_eq!(
            d.message,
            format!("{key} requires {expected}, observed {observed}"),
            "{}",
            case.id
        );
        let at = d.primary.as_ref().unwrap();
        assert_eq!(
            (at.path.as_str(), at.start, at.end),
            (check.path, check.span.start, check.span.end)
        );
    }
}

fn versions(owner: &str, run: &mut impl FnMut(&Case, Loaded)) {
    let overlay = owner.ends_with("_overlay");
    let pair = owner.starts_with("pair");
    let family = format!("T3.{}", owner.replace('_', "-"));
    let mut execute = |case: Case| {
        replay_versions(&case, overlay, run);
    };
    if pair {
        pairs(&family, &mut execute);
        return;
    }
    for name in [
        "exact",
        "omitted-headers",
        "all-headers",
        "mixed-headers",
        "comments",
        "layout",
    ] {
        let mut case = Case::new(&family, name, "accept");
        match name {
            "omitted-headers" => case.file("b.faro", "namespace B"),
            "mixed-headers" => case.file("b.faro", "faro 0.3\nnamespace B"),
            "all-headers" => {
                case.file(APP, GOOD);
                case.file("b.faro", "faro 0.3\nnamespace B");
            }
            "comments" => {
                case.manifest = Some(MANIFEST.replace(" = \"0.3\"", "\t=  \"0.3\"  # 🙂"));
            }
            "layout" => case.manifest = Some(format!("{MANIFEST}[layout]\nfaro = \"legacy\"\n")),
            _ => {}
        }
        execute(case);
    }
    missing(&family, &mut execute);
    for (name, value) in [
        ("0.1", "0.1"),
        ("0.2", "0.2"),
        ("0.4", "0.4"),
        ("patch0", "0.3.0"),
        ("patch1", "0.3.1"),
        ("patch01", "0.3.01"),
        ("0.30", "0.30"),
        ("prefix", "v0.3"),
        ("range", ">=0.3"),
    ] {
        wrong(&family, name, value, true, &mut execute);
    }
    for (name, value) in [
        ("std02", "0.2"),
        ("std04", "0.4"),
        ("std-patch0", "0.3.0"),
        ("std-patch1", "0.3.1"),
        ("std-patch01", "0.3.01"),
        ("std-trailing-zero", "0.30"),
        ("std-prefix", "v0.3"),
        ("std-range", "~0.3"),
    ] {
        wrong(&family, name, value, false, &mut execute);
    }
    header_cases(&family, &mut execute);
    malformed_assignments(&family, &mut execute);
}

fn pairs(family: &str, run: &mut impl FnMut(Case)) {
    for (name, value) in [
        ("both02", "0.2"),
        ("both-patch", "0.3.01"),
        ("reverse-order", "0.4"),
    ] {
        let mut c = Case::new(family, name, PAIR);
        let reverse = name == "reverse-order";
        let template = if reverse {
            "[libs]\nstd = \"0.3\"\n[catalog]\nname = \"orders\"\nfaro = \"0.3\"\n"
        } else {
            MANIFEST
        };
        let text = template.replace("0.3", value);
        let token = format!("\"{value}\"");
        let (a, b) = if reverse { (STD, WRONG) } else { (WRONG, STD) };
        c.invalid(Stage::Manifest, Check::new(a, TOML, find(&text, &token)));
        c.invalid(Stage::Manifest, Check::new(b, TOML, last(&text, &token)));
        c.manifest = Some(text);
        // Failing selectors take precedence even over a broken leading header.
        c.file(APP, "faro ???");
        run(c);
    }
}

fn missing(family: &str, run: &mut impl FnMut(Case)) {
    for name in [
        "missing-both",
        "absent-catalog",
        "absent-libs",
        "no-language",
        "no-std",
        "explicit-headers",
    ] {
        let mut c = Case::new(family, name, REQUIRED);
        let mut text = MANIFEST.to_string();
        let both = matches!(name, "missing-both" | "explicit-headers");
        if both || name == "no-language" {
            text = text.replace("faro = \"0.3\"\n", "");
        }
        if both || name == "no-std" {
            text = text.replace("std = \"0.3\"\n", "");
        }
        if name == "absent-catalog" {
            text = "[libs]\nstd = \"0.3\"\n".into();
        }
        if name == "absent-libs" {
            text.truncate(text.find("[libs]").unwrap());
        }
        if name == "explicit-headers" {
            c.file(APP, GOOD);
        }
        let end = text.len();
        if both || name == "no-language" {
            let at = text.find("[libs]").unwrap();
            c.invalid(
                Stage::Manifest,
                Check::new(REQUIRED, TOML, Span::new(at, at)),
            );
        }
        if both || matches!(name, "no-std" | "absent-catalog" | "absent-libs") {
            c.invalid(
                Stage::Manifest,
                Check::new(REQUIRED, TOML, Span::new(end, end)),
            );
        }
        c.manifest = Some(text);
        run(c);
    }
}

fn wrong(family: &str, name: &str, value: &str, language: bool, run: &mut impl FnMut(Case)) {
    let (key, code) = if language {
        ("faro", WRONG)
    } else {
        ("std", STD)
    };
    let mut c = Case::new(family, name, code);
    let value = format!("\"{value}\"");
    let text = MANIFEST.replace(&format!("{key} = \"0.3\""), &format!("{key} = {value}"));
    c.invalid(Stage::Manifest, Check::new(code, TOML, find(&text, &value)));
    c.manifest = Some(text);
    run(c);
}

fn header_cases(family: &str, run: &mut impl FnMut(Case)) {
    for (name, source, code, token) in [
        ("header02", BAD, WRONG, "0.2"),
        ("header04", "faro 0.4\nnamespace App", WRONG, "0.4"),
        ("header-patch", "faro 0.3.0\nnamespace App", WRONG, "0.3.0"),
        ("broken-body", "faro 0.2\nnamespace App\nlock", WRONG, "0.2"),
        (
            "unused",
            "// unused 🙂\nfaro 0.2\nnamespace Unused",
            WRONG,
            "0.2",
        ),
        (
            "repeated-header",
            "faro 0.3\nfaro 0.3\nnamespace App",
            INVALID,
            "faro",
        ),
        (
            "malformed-header",
            "faro v0.3\nnamespace App",
            INVALID,
            "v0",
        ),
        (
            "quoted-header",
            "faro \"0.3\"\nnamespace App",
            INVALID,
            "\"0.3\"",
        ),
        ("missing-header-number", "faro\nnamespace App", INVALID, ""),
    ] {
        let mut c = Case::new(family, name, code);
        let path = if name == "unused" { "unused.faro" } else { APP };
        c.file(path, source);
        let span = if token.is_empty() {
            Span::new(4, 4)
        } else {
            last(source, token)
        };
        c.header(path, code, span);
        run(c);
    }
}

fn malformed_assignments(family: &str, run: &mut impl FnMut(Case)) {
    for (name, key, value) in [
        ("duplicate-language", "faro", "0.4"),
        ("duplicate-std", "std", "0.4"),
        ("duplicate-equal", "faro", "0.3"),
    ] {
        let mut c = Case::new(family, name, INVALID);
        let base = format!("{key} = \"0.3\"");
        let text = MANIFEST.replace(&base, &format!("{base}\n{key} = \"{value}\""));
        let start = text.find(&format!("{base}\n{key}")).unwrap();
        let next = start + base.len() + 1;
        c.invalid(
            Stage::Manifest,
            Check::new(INVALID, TOML, Span::new(next, next + key.len()))
                .with(TOML, Span::new(start, start + key.len())),
        );
        c.manifest = Some(text);
        run(c);
    }
    for (name, key, value) in [
        ("unquoted-language", "faro", "0.3"),
        ("unquoted-std", "std", "0.3"),
        ("escaped-language", "faro", r#""0.\u0033""#),
        ("escaped-std", "std", r#""0.\u0033""#),
        ("malformed-language", "faro", "\"0.3"),
        ("malformed-std", "std", "'0.3'"),
    ] {
        let mut c = Case::new(family, name, INVALID);
        let text = MANIFEST.replace(&format!("{key} = \"0.3\""), &format!("{key} = {value}"));
        let span = if key == "std" {
            last(&text, value)
        } else {
            find(&text, value)
        };
        c.invalid(Stage::Manifest, Check::new(INVALID, TOML, span));
        c.manifest = Some(text);
        run(c);
    }
    let mut c = Case::new(family, "dotted-key", INVALID);
    let text = MANIFEST.replace("faro = ", "catalog.faro = ");
    c.invalid(
        Stage::Manifest,
        Check::new(INVALID, TOML, find(&text, "catalog.faro")),
    );
    c.manifest = Some(text);
    run(c);
    let mut c = Case::new(family, "extra-key", "E_UNSUPPORTED_LIBRARY");
    let text = format!("{MANIFEST}another = \"0.3\"\n");
    c.invalid(
        Stage::Manifest,
        Check::new("E_UNSUPPORTED_LIBRARY", TOML, find(&text, "another")),
    );
    c.manifest = Some(text);
    run(c);
}

fn loads(run: &mut impl FnMut(&Case, Loaded)) {
    for name in [
        "missing-manifest",
        "managed-scratch-removed",
        "discovery",
        "standalone",
        "synthetic",
        "managed-scratch",
        "repair",
        "closed-overlay",
        "restored-root",
        "unreadable-manifest",
        "root-escape",
        "inaccessible-inventory",
    ] {
        let temp = Temp::new();
        let dir = &temp.dir;
        let manifest = dir.join(TOML);
        let mut c = Case::new("T3.load", name, "accept");
        let base = temp.load();
        let input = match name {
            "missing-manifest" | "managed-scratch-removed" => {
                fs::remove_file(manifest).unwrap();
                c.expected = "E_NO_CATALOG";
                c.status = Err("E_NO_CATALOG");
                if name == "missing-manifest" {
                    Snapshot::load(dir)
                } else {
                    base.with_changes(&[])
                }
            }
            "discovery" => Snapshot::load(&dir.join(PATH)),
            "standalone" => {
                fs::remove_file(manifest).unwrap();
                c.manifest = None;
                Snapshot::standalone(&dir.join(PATH))
            }
            "synthetic" => {
                c.manifest = None;
                Snapshot::synthetic(&[Source {
                    path: APP.into(),
                    text: FILE.into(),
                }])
            }
            "managed-scratch" => base.with_changes(&[]),
            "repair" => {
                fs::write(manifest, MANIFEST.replace("std = \"0.3\"", "std = \"0.2\"")).unwrap();
                let broken = temp.load();
                check(&broken, Status::Invalid(Stage::Manifest));
                broken.with_changes(&[Change::Manifest(Some(MANIFEST.into()))])
            }
            "closed-overlay" => {
                let broken = base.with_changes(&[put(PATH, BAD)]).unwrap();
                check(&broken, Status::Invalid(Stage::Header));
                broken.with_changes(&[Change::Close(PATH.into())])
            }
            "restored-root" => {
                fs::create_dir(dir.join("new")).unwrap();
                fs::write(dir.join("new/app.faro"), BAD).unwrap();
                let moved = base
                    .with_changes(&[Change::Manifest(Some(MANIFEST.replace(".faro", "new")))])
                    .unwrap();
                check(&moved, Status::Invalid(Stage::Header));
                moved.with_changes(&[Change::CloseManifest])
            }
            "root-escape" => {
                c.expected = "load_error";
                c.status = Err("E_OUTSIDE_ROOTS");
                base.with_changes(&[Change::Manifest(Some(MANIFEST.replace(".faro", "..")))])
            }
            "unreadable-manifest" | "inaccessible-inventory" => {
                c.expected = "load_error";
                c.status = Err("E_CATALOG_LOAD");
                if name == "unreadable-manifest" {
                    fs::write(manifest, [0xff]).unwrap();
                } else {
                    fs::write(dir.join(".faro/unreadable.faro"), [0xff]).unwrap();
                }
                Snapshot::load(dir)
            }
            _ => unreachable!(),
        };
        submit(&c, input, run);
    }
}

fn revisions(run: &mut impl FnMut(&Case, Loaded)) {
    for name in [
        "disk",
        "cold",
        "warm",
        "overlay-put",
        "overlay-delete",
        "overlay-add",
        "overlay-remove",
        "overlay-repair",
        "overlay-close",
        "bad-header-after-close",
        "root-move",
        "same-metadata",
        "reverse-paths",
        "broken-header-and-body",
    ] {
        let temp = Temp::new();
        let dir = &temp.dir;
        let path = dir.join(PATH);
        let mut c = Case::new("T3.revision", name, FRESH);
        let base = temp.load();
        let loaded = match name {
            "disk" => Snapshot::load(dir),
            "cold" | "warm" | "broken-header-and-body" => {
                let text = if name == "broken-header-and-body" {
                    "faro 0.2\nnamespace App\nlock"
                } else {
                    BAD
                };
                fs::write(&path, text).unwrap();
                c.file(APP, text);
                c.header(APP, WRONG, find(text, "0.2"));
                if name == "warm" {
                    base.with_changes(&[])
                } else {
                    Snapshot::load(dir)
                }
            }
            key if key.starts_with("overlay-") || key == "bad-header-after-close" => {
                overlay_revision(name, &temp, &base, &mut c)
            }
            "root-move" => {
                fs::create_dir(dir.join("new")).unwrap();
                fs::write(dir.join("new/b.faro"), BAD).unwrap();
                let manifest = MANIFEST.replace(".faro", "new");
                c.manifest = Some(manifest.clone());
                c.files.clear();
                c.file("c.faro", "namespace C");
                base.with_changes(&[
                    put("new/c.faro", "namespace C"),
                    Change::Delete("new/b.faro".into()),
                    Change::Manifest(Some(manifest)),
                    put(PATH, BAD),
                ])
            }
            "same-metadata" => {
                fs::write(&path, GOOD).unwrap();
                let old = temp.load();
                let before = fs::metadata(&path).unwrap();
                fs::write(&path, BAD).unwrap();
                fs::File::options()
                    .write(true)
                    .open(&path)
                    .unwrap()
                    .set_modified(before.modified().unwrap())
                    .unwrap();
                let after = fs::metadata(&path).unwrap();
                assert_eq!(
                    (before.len(), before.modified().unwrap()),
                    (after.len(), after.modified().unwrap())
                );
                check(&old, OK);
                c.file(APP, BAD);
                c.header(APP, WRONG, find(BAD, "0.2"));
                old.with_changes(&[])
            }
            "reverse-paths" => {
                let extra = "faro 0.4\nnamespace B";
                c.file(APP, BAD);
                c.file("b.faro", extra);
                c.header(APP, WRONG, find(BAD, "0.2"));
                c.header("b.faro", WRONG, find(extra, "0.4"));
                base.with_changes(&[put(".faro/b.faro", extra), put(PATH, BAD)])
            }
            _ => unreachable!(),
        };
        check(&base, OK);
        submit(&c, loaded, run);
    }
}

fn operand_case(case: &mut Case, text: &str, code: &'static str, primary: &str, related: &str) {
    let source = format!("namespace App\n// Łódź 📜\n{text}");
    case.file(APP, &source);
    case.manifest = None;
    case.invalid(
        Stage::Syntax,
        Check::new(code, APP, last(&source, primary)).with(APP, last(&source, related)),
    );
}

fn synthetic(c: &Case, run: &mut impl FnMut(&Case, Loaded)) {
    let input = Snapshot::synthetic(&[Source {
        path: APP.into(),
        text: c.files[APP].clone(),
    }]);
    submit(c, input, run);
}

fn malformed(run: &mut impl FnMut(&Case, Loaded)) {
    for (name, ty) in [
        ("open-low", "Int(..3)"),
        ("open-high", "Int(1..)"),
        ("string-type", "Text"),
        ("nested-type", "List<Int>"),
    ] {
        let mut c = Case::new("T5.malformed", name, "E_POLICY_TYPE");
        let formal = format!("p: {ty}");
        operand_case(
            &mut c,
            &format!("attrs policy({formal}) = [rank: p]"),
            "E_POLICY_TYPE",
            ty,
            &formal,
        );
        synthetic(&c, run);
    }
    for (name, value) in [
        ("call", "f()"),
        ("projection", "input.id"),
        ("arithmetic", "1 + 1"),
        ("nonliteral", "x"),
    ] {
        let mut c = Case::new("T5.malformed", name, "E_POLICY_DEFAULT");
        let formal = format!("p: Int = {value}");
        operand_case(
            &mut c,
            &format!("attrs policy({formal}) = [rank: p]"),
            "E_POLICY_DEFAULT",
            value,
            &formal,
        );
        synthetic(&c, run);
    }
    for (name, actual) in [
        ("positional", "2"),
        ("projected", "n: input.id"),
        ("expression", "n: 1 + 1"),
        ("nested-call", "n: f(x: g())"),
    ] {
        let mut c = Case::new("T5.malformed", name, "E_POLICY_CALL");
        let spread = format!("...ranked({actual})");
        operand_case(
            &mut c,
            &format!("[{spread}] lock gate"),
            "E_POLICY_CALL",
            &spread,
            actual,
        );
        synthetic(&c, run);
    }
    let mut c = Case::new("T5.malformed", "empty-formals", "E_POLICY_CALL");
    let text = "attrs fixed() = [rank: 1]";
    operand_case(&mut c, text, "E_POLICY_CALL", text, "()");
    synthetic(&c, run);
}

fn ownership(owner: &str, run: &mut impl FnMut(&Case, Loaded)) {
    let key = "relaxed_by";
    if owner == "actuals" {
        for (name, grant, suffix) in [
            ("call", key, ")"),
            ("exclusion", "without_relaxations", ")"),
            ("missing-close", key, ""),
        ] {
            let mut c = Case::new("T11.actuals", name, "E_POLICY_CALL plus E_HIDDEN_CONSENT");
            let actual = format!("n: A::outer(on: inner({grant}: r))");
            let spread = format!("...P::q({actual}{suffix}");
            let text = if suffix.is_empty() {
                format!("[{spread}")
            } else {
                format!("[{spread}] lock gate")
            };
            operand_case(&mut c, &text, "E_POLICY_CALL", &spread, &actual);
            c.checks.push(
                Check::new("E_HIDDEN_CONSENT", APP, find(&c.files[APP], grant))
                    .with(APP, find(&c.files[APP], &actual)),
            );
            synthetic(&c, run);
        }
        return;
    }
    if owner == "decoys" {
        for (name, value) in [
            ("string", "\"relaxed_by: first\""),
            ("comment", "f(/* without_relaxations: x */)"),
        ] {
            let mut c = Case::new("T11.decoys", name, NO_CONSENT);
            let formal = format!("p: Int = {value}");
            operand_case(
                &mut c,
                &format!("attrs p({formal}) = [rank: p]"),
                "E_POLICY_DEFAULT",
                value,
                &formal,
            );
            synthetic(&c, run);
        }
        return;
    }
    for (name, head, end) in [
        ("default-tree", "lock good\n", ") = [rank: p]"),
        ("default-no-tree", "", ""),
    ] {
        let mut c = Case::new(
            "T11.recovery",
            name,
            "E_POLICY_DEFAULT plus E_HIDDEN_CONSENT at buried grant",
        );
        let default = "serializable(relaxed_by: broker_durable)";
        let formal = format!("p: Int = {default}");
        operand_case(
            &mut c,
            &format!("{head}attrs p({formal}{end}"),
            "E_POLICY_DEFAULT",
            default,
            &formal,
        );
        c.checks.push(
            Check::new("E_HIDDEN_CONSENT", APP, find(&c.files[APP], key))
                .with(APP, find(&c.files[APP], default)),
        );
        synthetic(&c, run);
    }
}

pub fn run(owner: &str, mut run: impl FnMut(&Case, Loaded)) {
    match owner {
        "version_disk" | "version_overlay" | "pair_disk" | "pair_overlay" => {
            versions(owner, &mut run);
        }
        "load" => loads(&mut run),
        "revision" => revisions(&mut run),
        "malformed" => malformed(&mut run),
        "actuals" | "decoys" | "recovery" => ownership(owner, &mut run),
        _ => panic!("unknown owner {owner}"),
    }
}

fn overlay_revision(name: &str, temp: &Temp, base: &Snapshot, c: &mut Case) -> Loaded {
    let dir = &temp.dir;
    let path = dir.join(PATH);
    match name {
        "overlay-put" => {
            c.file(APP, BAD);
            c.header(APP, WRONG, find(BAD, "0.2"));
            base.with_changes(&[put(PATH, BAD)])
        }
        "overlay-add" | "overlay-remove" => {
            let text = "faro 0.2\nnamespace B";
            let other = ".faro/b.faro";
            let added = base.with_changes(&[put(other, text)]).unwrap();
            if name == "overlay-add" {
                c.file("b.faro", text);
                c.header("b.faro", WRONG, find(text, "0.2"));
                Ok(added)
            } else {
                check(&added, Status::Invalid(Stage::Header));
                added.with_changes(&[Change::Close(other.into())])
            }
        }
        "overlay-delete" => {
            fs::write(dir.join(".faro/b.faro"), BAD).unwrap();
            let broken = temp.load();
            check(&broken, Status::Invalid(Stage::Header));
            broken.with_changes(&[Change::Delete(".faro/b.faro".into())])
        }
        "overlay-repair" | "overlay-close" | "bad-header-after-close" => {
            fs::write(&path, BAD).unwrap();
            let broken = temp.load();
            check(&broken, Status::Invalid(Stage::Header));
            let fixed = broken.with_changes(&[put(PATH, GOOD)]).unwrap();
            check(&fixed, OK);
            check(&broken, Status::Invalid(Stage::Header));
            if name == "overlay-repair" {
                c.file(APP, GOOD);
                Ok(fixed)
            } else {
                if name == "overlay-close" {
                    fs::write(&path, FILE).unwrap();
                } else {
                    c.file(APP, BAD);
                    c.header(APP, WRONG, find(BAD, "0.2"));
                }
                fixed.with_changes(&[Change::Close(PATH.into())])
            }
        }

        _ => unreachable!(),
    }
}

fn replay_versions(case: &Case, overlay: bool, run: &mut impl FnMut(&Case, Loaded)) {
    let mut files: Vec<_> = case.files.iter().collect();
    let mut previous = None;
    for reverse in [false, true] {
        let root = Temp::new();
        let original = root.load();
        let text = case.manifest.as_ref().unwrap();
        let mut changes = vec![Change::Manifest(Some(text.clone()))];
        for (name, source) in &files {
            changes.push(put(&format!(".faro/{name}"), source));
        }
        if !overlay {
            fs::write(root.dir.join(TOML), text).unwrap();
            fs::remove_file(root.dir.join(PATH)).unwrap();
            for (name, source) in &files {
                fs::write(root.dir.join(".faro").join(name), source).unwrap();
            }
        }
        let load = || {
            if overlay {
                root.load().with_changes(&changes)
            } else {
                Snapshot::load(&root.dir)
            }
        };
        let warm = analyze(original).refresh(load()).unwrap();
        let snapshot = load().unwrap();
        let cold = analyze(snapshot.clone());
        let pair = [Scope::Full, Scope::Public].map(|scope| {
            let project = |a: &super::engine::candidate::Analysis| {
                a.inspect(&scope, &Selection::All, usize::MAX).unwrap()
            };
            let view = project(&cold);
            assert_eq!(view, project(&warm), "{}", case.id);
            assert!(!view.synthetic_versions);
            assert_eq!(view.versions, ("0.3", "0.3"));
            if scope == Scope::Full {
                selectors(case, &view);
            }
            view
        });
        if let Some(first) = previous {
            assert_eq!(first, pair, "{}", case.id);
        }
        previous = Some(pair);
        if !reverse {
            submit(case, Ok(snapshot), run);
        }
        files.reverse();
    }
}
