#![cfg(feature = "m9-stage")]

use faro_syntax::diag::Span;
use faro_syntax::fmt::authored::format as canonical;
use faro_syntax::syntax::authored::{
    Document, Entry, NodeId, Operand, OperationKind, PolicyLiteral, PolicyRole, PolicyType, Role,
    Selector, Setting, SiteRole, Source, parse_document, parse_operation, parse_operation_at,
};
use faro_syntax::syntax::token::TokenKind as K;
use std::{env, fs, io::Write, path::PathBuf};

fn record(test: &str, case: &str) {
    if let Some(dir) = env::var_os("M9_RECORDS") {
        let id = format!("T2.{test}.{case}");
        let mut file = fs::File::create_new(PathBuf::from(dir).join(test).join(&id)).unwrap();
        writeln!(file, "{id}\tok").unwrap();
    }
}

fn document(text: &str) -> Document {
    let result = parse_document(text).result;
    assert!(result.is_ok(), "{text}\n{:?}", result.diagnostics);
    result.value.unwrap()
}

fn slice(text: &str, span: Span) -> &str {
    text.get(span.start..span.end).unwrap()
}

fn written(source: &Source, id: NodeId) -> &str {
    slice(&source.text, source.nodes[id.0].span)
}

fn check_ranges(source: &Source) {
    assert_eq!(source.gaps.len(), source.tokens.len());
    let mut end = 0;
    for (token, gap) in source.tokens.iter().zip(&source.gaps) {
        assert_eq!(*gap, Span::new(end, token.span.start));
        slice(&source.text, *gap);
        slice(&source.text, token.span);
        for c in &token.leading_comments {
            assert!(gap.start <= c.span.start && c.span.end <= gap.end);
            assert_eq!(slice(&source.text, c.span), c.text);
        }
        end = token.span.end;
    }
    assert_eq!(end, source.text.len());
    for (i, node) in source.nodes.iter().enumerate() {
        let tokens = &source.tokens[node.tokens.clone()];
        if let (Some(a), Some(b)) = (tokens.first(), tokens.last()) {
            assert_eq!(node.span, Span::new(a.span.start, b.span.end));
        }
        if let Some(parent) = node.parent {
            assert!(parent.0 < i);
            let owner = &source.nodes[parent.0];
            assert!(owner.tokens.start <= node.tokens.start && node.tokens.end <= owner.tokens.end);
        }
    }
}

// Compare the concrete production tree, keeping child order, roles, grouping,
// raw spellings, exact Markdown and explicit empty lists. Paths count normalized
// children only. Comments are separately keyed to the gap between adjacent
// normalized leaves (full parent path, ordinal and side on both boundaries).
type OwnerPath = Vec<(Role, usize)>;
#[derive(Debug, PartialEq, Eq)]
struct Shape {
    leaves: Vec<(OwnerPath, K, String)>,
    comments: Vec<GapComment>,
    tree: normalized::Tree,
}

#[derive(Debug, PartialEq, Eq)]
struct GapComment {
    before_terminator: bool,
    ordinal: usize,
    left: Option<OwnerPath>,
    right: Option<OwnerPath>,
    text: String,
}

fn plain_body(terms: &[&str]) -> bool {
    matches!(
        terms,
        ["{", "}"]
            | ["{", "returns", "{", "}", "}"]
            | ["{", "returns", "{", "ok", ":", "void", "}", "}"]
    )
}

fn shape(doc: &Document) -> Shape {
    let s = &doc.source;
    let mut leaves = Vec::new();
    let mut comments = Vec::new();
    let mut paths = vec![Vec::new(); s.nodes.len()];
    let mut ordinal = vec![0; s.nodes.len()];
    let mut owners = vec![Vec::new(); s.tokens.len()];
    let mut skip = vec![false; s.tokens.len()];
    let mut optional = vec![false; s.tokens.len()];
    let mut wrappers = vec![false; s.nodes.len()];
    for (id, node) in s.nodes.iter().enumerate() {
        let ts = &s.tokens[node.tokens.clone()];
        let terms = ts
            .iter()
            .filter(|t| !matches!(t.kind, K::Comma | K::Semi))
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>();
        let bare = ts.iter().all(|t| t.leading_comments.is_empty());
        if node.role == Role::OptionalSeparator
            || (node.role == Role::Visibility && terms == ["internal"])
            || (bare
                && node.role == Role::Arguments
                && ts.len() == 2
                && node
                    .parent
                    .is_some_and(|p| s.nodes[p.0].role == Role::Generator)
                && terms == ["(", ")"])
            || (bare && node.role == Role::PortBody && plain_body(&terms))
        {
            skip[node.tokens.clone()].fill(true);
            continue;
        }
        if skip[node.tokens.start] {
            continue;
        }
        let nested = node.parent.is_some_and(|p| wrappers[p.0]);
        if node.role == Role::Type {
            let wrapper = terms.starts_with(&["Option", "<"]);
            wrappers[id] = wrapper;
            let mut last = node.tokens.end - 1;
            if (wrapper || nested) && s.tokens[last].kind == K::Question {
                skip[last] = true;
                last -= 1;
            }
            if wrapper {
                skip[node.tokens.start..node.tokens.start + 2].fill(true);
                if nested {
                    skip[last] = true;
                } else {
                    optional[last] = true;
                }
            }
        }
        if let Some(p) = node.parent {
            let (ancestors, child) = paths.split_at_mut(id);
            child[0].clone_from(&ancestors[p.0]);
            if !nested {
                paths[id].push((node.role, ordinal[p.0]));
                ordinal[p.0] += 1;
            }
        }
        owners[node.tokens.clone()].fill(paths[id].clone());
    }
    for (i, t) in s.tokens.iter().enumerate() {
        for c in &t.leading_comments {
            let before = s
                .nodes
                .iter()
                .any(|n| n.role == Role::OptionalSeparator && n.tokens.start == i);
            comments.push((leaves.len(), c.text.clone(), before));
        }
        if skip[i]
            || (t.kind == K::Comma
                && s.tokens
                    .get(i + 1)
                    .is_some_and(|n| matches!(n.kind, K::RBrace | K::RBracket | K::RParen)))
        {
            continue;
        }
        let (kind, text) = if optional[i] {
            (K::Question, "?".to_owned())
        } else {
            (t.kind, t.text.clone())
        };
        leaves.push((owners[i].clone(), kind, text));
    }
    let comments = comments
        .into_iter()
        .map(|(ordinal, text, before_terminator)| GapComment {
            before_terminator,
            ordinal,
            left: ordinal.checked_sub(1).map(|p| leaves[p].0.clone()),
            right: leaves.get(ordinal).map(|l| l.0.clone()),
            text,
        })
        .collect();
    Shape {
        leaves,
        comments,
        tree: normalized::tree(doc, &paths),
    }
}

fn round_trip(text: &str) -> String {
    let original = document(text);
    check_ranges(&original.source);
    let output = canonical(&original).unwrap();
    let parsed = document(&output);
    check_ranges(&parsed.source);
    assert_eq!(shape(&original), shape(&parsed), "{text}\n{output}");
    assert_eq!(canonical(&parsed).unwrap(), output);
    output
}

fn golden(case: &str, input: &str, expected: &str) {
    assert_eq!(round_trip(input), expected, "{case}");
    record("format", case);
}

const GOLDENS: [(&str, &str, &str); 28] = [
    (
        "four-items",
        "[a,b,c,d]lock l",
        "[\n  a,\n  b,\n  c,\n  d,\n]\nlock l",
    ),
    (
        "utf8-offsets",
        "/* Łódź 🥐 */ attrs p=[a]",
        "/* Łódź 🥐 */\nattrs p = [a]",
    ),
    (
        "repeated-tokens",
        "[...p(n:n),/* between */...p(n:n)]lock l",
        "[...p(n: n), /* between */ ...p(n: n)]\nlock l",
    ),
    (
        "before-gap",
        "/* a */ [pure]lock l",
        "/* a */\n[pure]\nlock l",
    ),
    (
        "inside-gap",
        "[...p(/* mid */n:3)]lock l",
        "[...p( /* mid */ n: 3)]\nlock l",
    ),
    (
        "after-gap",
        "[...p()]/* b */lock l",
        "[...p()]\n/* b */\nlock l",
    ),
    (
        "commented-empty",
        "attrs p = [...q(/* keep */)]",
        "attrs p = [...q( /* keep */ )]",
    ),
    (
        "commented-generator",
        "@message M(/* keep */)",
        "@message M( /* keep */ )",
    ),
    (
        "doc-blank",
        "/// A\n///\n/// B\nlock l",
        "/// A\n///\n/// B\nlock l",
    ),
    (
        "nested-bullet",
        "///   - nested bullet\nlock l",
        "///   - nested bullet\nlock l",
    ),
    (
        "doc-prefix",
        "///hello\n[pure]pub lock l",
        "/// hello\n[pure]\npub lock l",
    ),
    (
        "ordinary-comment",
        "// message  \nlock l",
        "// message  \nlock l",
    ),
    ("slash4", "//// kept\nlock l", "//// kept\nlock l"),
    (
        "block-comment",
        "/* x  \n y */ lock l",
        "/* x  \n y */\nlock l",
    ),
    (
        "trailing-comma",
        "attrs p(n:Int=1,)=[...q(n:n,),]",
        "attrs p(n: Int = 1) = [...q(n: n)]",
    ),
    ("final-newline", "lock l", "lock l"),
    ("internal", "internal attrs p=[a]", "attrs p = [a]"),
    (
        "order",
        "attrs q=[b,a] attrs p=[...q,c]",
        "attrs q = [b, a]\n\nattrs p = [...q, c]",
    ),
    ("aliases", "use A::B::{p as q,}", "use A::B::{p as q}"),
    ("option-bool", "type B=Option<Bool>", "type B = Bool?"),
    (
        "option-option-int-bounds",
        "type N=Option<Option<Int(1..10)>>",
        "type N = Int(1..10)?",
    ),
    (
        "void-shorthand",
        "component c { port void_collapsed(x) {returns {ok:void}} }",
        "component c {\n  port void_collapsed(x)\n}",
    ),
    (
        "empty-env",
        "component c{port p(){returns{env_err:[],ok:void}}}",
        "component c {\n  port p() {\n    returns {\n      env_err: [],\n      ok: void,\n    }\n  }\n}",
    ),
    (
        "empty-logic",
        "component c{port p(){returns{logic_err:[]}}}",
        "component c {\n  port p() {\n    returns {\n      logic_err: [],\n    }\n  }\n}",
    ),
    (
        "explicit-argument",
        "[...p,...p()]@message M()",
        "[...p, ...p()]\n@message M",
    ),
    (
        "selected-default",
        "attrs p(n:Int=-3)=[...q(n:n)]",
        "attrs p(n: Int = -3) = [...q(n: n)]",
    ),
    (
        "grouping",
        "invariant safe{(predicate(x))}",
        "invariant safe {\n  (predicate(x))\n}",
    ),
    (
        "flow-order",
        "flow f for c.p { steps { s: c.p() } concurrency { ...a } }",
        "flow f for c.p {\n  steps {\n    s: c.p()\n  }\n\n  concurrency {\n    ...a,\n  }\n}",
    ),
];

#[test]
fn format() {
    check_comparison_boundaries();
    mutation_checks();
    comment_regressions();
    normalized_widths();
    for (width, case) in [(100, "width100"), (101, "width101")] {
        let item = "x".repeat(width - "attrs p = []".len());
        let line = format!("attrs p = [{item}]");
        assert_eq!(line.len(), width);
        let expected = if width == 100 {
            line.clone()
        } else {
            format!("attrs p = [\n  {item},\n]")
        };
        golden(
            case,
            &format!("namespace A {line}"),
            &format!("namespace A\n\n{expected}\n"),
        );
    }
    for (width, case) in [(112, "short112"), (113, "short113")] {
        let item = "x".repeat(width - "[a, b, ]".len());
        let line = format!("[a, b, {item}]");
        assert_eq!(line.len(), width);
        let expected = if width == 112 {
            line.clone()
        } else {
            format!("[\n  a,\n  b,\n  {item},\n]")
        };
        golden(
            case,
            &format!("namespace A {line} lock x"),
            &format!("namespace A\n\n{expected}\nlock x\n"),
        );
    }
    let item = "x".repeat(109);
    golden(
        "indentation",
        &format!("namespace A component c {{ [{item}] port p() }}"),
        &format!("namespace A\n\ncomponent c {{\n  [\n    {item},\n  ]\n  port p()\n}}\n"),
    );
    for (case, input, expected) in GOLDENS {
        golden(
            case,
            &format!("namespace A\n{input}"),
            &format!("namespace A\n\n{expected}\n"),
        );
    }
    golden(
        "namespace-doc",
        "///hello\n///\n///   - nested bullet\nnamespace A",
        "/// hello\n///\n///   - nested bullet\nnamespace A\n",
    );
    for text in [
        "namespace A\n[pure]lock l\n/* tail */",
        "namespace A component c {port p(){returns{ok:/*not plain*/void}}}",
        "namespace A machine M { ['A'] -> self on read }",
        "namespace A type T = Option<Option<Int?>?>?",
        "namespace A type T = Map<Option<Int>, Option<Bool>>",
    ] {
        round_trip(text);
    }
}

const OWNERS: [(&str, Role, SiteRole, &str, &str); 21] = [
    (
        "set-body",
        Role::Entry,
        SiteRole::Definition,
        "attrs p",
        "[...C::p(n: n), flag, on: f(x: n)]",
    ),
    (
        "datastore",
        Role::Entry,
        SiteRole::Bracket,
        "[...d] datastore",
        "[...d]",
    ),
    (
        "schema",
        Role::Schema,
        SiteRole::Bracket,
        "[...s] schema",
        "[...s]",
    ),
    (
        "column",
        Role::SchemaMember,
        SiteRole::Bracket,
        "[...a] id",
        "[...a]",
    ),
    (
        "table-fk",
        Role::SchemaMember,
        SiteRole::Bracket,
        "[...b] fk",
        "[...b]",
    ),
    (
        "lock",
        Role::Entry,
        SiteRole::Bracket,
        "[...l] lock",
        "[...l]",
    ),
    (
        "obligation",
        Role::Entry,
        SiteRole::Bracket,
        "[...o] obligation",
        "[...o]",
    ),
    (
        "invariant",
        Role::Entry,
        SiteRole::Bracket,
        "[...i] invariant",
        "[...i]",
    ),
    (
        "source",
        Role::Entry,
        SiteRole::Bracket,
        "[...src] source",
        "[...src]",
    ),
    (
        "component",
        Role::Entry,
        SiteRole::Bracket,
        "[...c] component",
        "[...c]",
    ),
    (
        "machine",
        Role::Member,
        SiteRole::Bracket,
        "[...m] machine",
        "[...m]",
    ),
    (
        "timer",
        Role::MachineMember,
        SiteRole::Bracket,
        "[...t] ['A'",
        "[...t]",
    ),
    (
        "port",
        Role::Member,
        SiteRole::Bracket,
        "[...p()] port",
        "[...p()]",
    ),
    (
        "flow",
        Role::Entry,
        SiteRole::Bracket,
        "[...f] flow",
        "[...f]",
    ),
    (
        "concurrency",
        Role::Section,
        SiteRole::Concurrency,
        "concurrency",
        "{ ...a }",
    ),
    (
        "retry-step",
        Role::FlowItem,
        SiteRole::Retry,
        "retry:",
        "(...budget)",
    ),
    (
        "retry-transaction",
        Role::FlowItem,
        SiteRole::Retry,
        "tx:",
        "(...budget)",
    ),
    (
        "retry-lock",
        Role::FlowItem,
        SiteRole::Retry,
        "lk:",
        "(...budget)",
    ),
    (
        "unlabeled-transaction",
        Role::FlowItem,
        SiteRole::Retry,
        "transaction(db)",
        "(...budget)",
    ),
    (
        "unlabeled-lock",
        Role::FlowItem,
        SiteRole::Retry,
        "lock(gate)",
        "(...budget)",
    ),
    (
        "generator",
        Role::Entry,
        SiteRole::Bracket,
        "[...g] @message",
        "[...g]",
    ),
];

#[test]
fn sites() {
    let input = r"namespace A
// 🥐
use A::B::{p as q, r}
attrs p(n: Int(-1_0..5) = -0_1, b: Bool = false) = [...C::p(n: n), flag, on: f(x: n)]
[...d] datastore db: relational {
  [...s] schema t {
    [...a] id: Int
    [...b] fk(id) -> db.t(id)
  }
}
[...l] lock gate
[...o] obligation O
[...i] invariant safe { hook(require_states: f(a.b: ['X'])) }
[...src] source src
[...c] component c {
  [...m] machine M { [...t] ['A', 'B'] -> self on timer(t) }
  [...p()] port p()
}
[...f] flow f for c.p {
  concurrency { ...a }
  steps {
    retry: c.q() retry(...budget)
    tx: transaction(db) { s: c.q() } retry(...budget)
    lk: lock(gate) { s: c.q() } retry(...budget)
    transaction(db) { s: c.q() } retry(...budget)
    lock(gate) { s: c.q() } retry(...budget)
  }
}
[...g] @message attrs { payload: T }
";
    let doc = document(input);
    round_trip(input);
    let s = &doc.source;
    let Entry::Attrs(decl) = &doc.entries[1] else {
        panic!()
    };
    assert_eq!(
        decl.formals[0].ty,
        PolicyType::Int(Some(("-1_0".into(), "5".into())))
    );
    assert_eq!(
        decl.formals[0].default,
        Some(PolicyLiteral::Int("-0_1".into()))
    );
    let Setting::Spread {
        path,
        actuals: Some(args),
        ..
    } = &s.sites[decl.site].items[0]
    else {
        panic!()
    };
    assert_eq!(path.segments, ["C", "p"]);
    assert_eq!(args.args[0].value, Operand::Forward("n".into()));
    assert_eq!(written(s, args.node), "(n: n)");
    for (case, role, spelling) in [
        ("import-group", Role::ImportItem, "p as q"),
        ("formal", Role::Formal, "n: Int(-1_0..5) = -0_1"),
        ("default", Role::Default, "-0_1"),
        ("actual", Role::Actual, "n: n"),
        ("generated-body", Role::MacroBodyItem, "payload: T"),
        ("projected-key", Role::FieldPath, "a.b"),
        (
            "library-operand",
            Role::Argument,
            "require_states: f(a.b: ['X'])",
        ),
    ] {
        assert_eq!(
            s.nodes
                .iter()
                .filter(|n| n.role == role && slice(input, n.span) == spelling)
                .count(),
            1,
            "{case}"
        );
        record("sites", case);
    }
    let owners = OWNERS;
    assert_eq!(s.sites.len(), owners.len());
    for (site, (case, owner, role, prefix, body)) in s.sites.iter().zip(owners) {
        assert_eq!(site.role, role);
        assert_eq!(s.nodes[site.owner.0].role, owner);
        assert_eq!(s.nodes[site.node.0].parent, Some(site.owner));
        assert!(written(s, site.owner).starts_with(prefix));
        assert_eq!(written(s, site.node), body);
        record("sites", case);
    }
}

#[test]
fn recovery() {
    adversarial_recovery();
    documented_recovery();
    location_checks();
    let call = "serializable(relaxed_by: broker_durable)";
    for (case, body, role) in [
        (
            "tree",
            format!("lock good\nattrs p(n: Int = {call}) = [a]"),
            PolicyRole::Default,
        ),
        (
            "absent-tree",
            format!("attrs p(n: Int = {call}) = [a]"),
            PolicyRole::Default,
        ),
        (
            "missing-close",
            format!("attrs p(n: Int = {call}"),
            PolicyRole::Default,
        ),
        (
            "malformed-default",
            format!("attrs p(n: Int = -{call}) = [a]"),
            PolicyRole::Default,
        ),
        (
            "malformed-actual",
            format!("[...p(n: {call})] lock l"),
            PolicyRole::Actual,
        ),
        (
            "nested-gate",
            format!("attrs p(n: Int = outer(inner(x: {call}))) = [a]"),
            PolicyRole::Default,
        ),
        (
            "next-entry",
            format!("attrs p(n: Int = {call}\nlock good"),
            PolicyRole::Default,
        ),
    ] {
        let text = format!("namespace A\n// Łódź 🥐\n{body}");
        let parsed = parse_document(&text);
        assert_eq!(parsed.result.diagnostics[0].code, "E_PARSE");
        assert_eq!(
            parsed.result.value.is_some(),
            matches!(case, "tree" | "next-entry"),
            "{case}"
        );
        if let Some(doc) = &parsed.result.value {
            assert!(canonical(doc).is_err());
            assert_eq!(doc.entries.len(), 1);
            let Entry::Ordinary { node, .. } = &doc.entries[0] else {
                panic!()
            };
            assert_eq!(written(&doc.source, *node), "lock good");
        }
        let evidence = &parsed.recovery;
        let label = evidence
            .iter()
            .find(|r| r.role == PolicyRole::Label && slice(&text, r.span) == "relaxed_by")
            .unwrap();
        let nested = &evidence[label.parent.unwrap()];
        assert_eq!(nested.role, PolicyRole::Call);
        assert_eq!(slice(&text, nested.span), call);
        let mut current = nested;
        while current.role != role {
            current = &evidence[current.parent.unwrap()];
        }
        assert!(slice(&text, current.span).contains(call));
        assert!(!slice(&text, current.span).contains("lock good"));
        let tokens = faro_syntax::syntax::lexer::lex(&text).tokens;
        for site in evidence {
            let ts = &tokens[site.tokens.clone()];
            assert_eq!(ts.first().unwrap().span.start, site.span.start);
            assert_eq!(ts.last().unwrap().span.end, site.span.end);
        }
        record("recovery", case);
    }
    speculative_rollback();
    nesting_limits();
}
fn speculative_rollback() {
    let source = "namespace A invariant ok { predicate(a./*same*/b) == true }";
    let doc = document(source);
    assert!(!doc.source.nodes.iter().any(|n| n.role == Role::Hook));
    assert_eq!(
        doc.source
            .nodes
            .iter()
            .filter(|n| n.role == Role::FieldPath && slice(source, n.span) == "a./*same*/b")
            .count(),
        1
    );
    assert_eq!(round_trip(source).matches("/*same*/").count(), 1);
    record("recovery", "speculative-rollback");
    for input in [
        "namespace A\nattrs p(n:Int=",
        "namespace A\n[...p(x:",
        "namespace A\nattrs x(n:Int = \"relaxed_by: r\") = [a]",
    ] {
        let p = parse_document(input);
        assert!(!p.result.is_ok());
        assert!(
            !p.recovery
                .iter()
                .any(|r| r.role == PolicyRole::Label && slice(input, r.span) == "relaxed_by")
        );
        for site in &p.recovery {
            slice(input, site.span);
        }
    }
}

const OPERATIONS: [(&str, &str, &str); 16] = [
    ("argument", "set argument c.p[q].n = -1_0", "c.p"),
    ("omitted-insert", "set argument M[events].n = 6", "M"),
    (
        "definition",
        "set definition A::p = [...q(), rank: 7]",
        "A::p",
    ),
    ("default", "set default A::p.n = true", "A::p"),
    ("add", "add pub attrs p(n: Int = 3) = [...a(n: n)]", "p"),
    ("delete", "del attrs A::p", "A::p"),
    (
        "concurrency",
        "set argument concurrency A::f[limits].n = 1",
        "A::f",
    ),
    ("retry", "set argument retry f.s[budget].n = 3", "f.s"),
    ("nested", "set argument A::parent[child].n = 2", "A::parent"),
    (
        "shared",
        "set argument App::Policies::p[q].n = 8",
        "App::Policies::p",
    ),
    ("unlabeled", "set argument retry f[budget].n = 2", "f"),
    ("contextual", "set argument retry[p].n = 3", "retry"),
    (
        "argument-description",
        "set argument.description = café $ !",
        "argument",
    ),
    (
        "reserved-key",
        "set c.p.idempotent_by = [input.on, input.true]",
        "c.p",
    ),
    ("empty-list", "set f.relaxed_by = []", "f"),
    ("enumeration", "set f.relaxed_by = [...local]", "f"),
];

#[test]
fn operations() {
    for (index, (case, line, owner)) in OPERATIONS.into_iter().enumerate() {
        use faro_syntax::fmt::{render_field_path, render_path};
        let result = parse_operation_at(index + 7, line);
        assert!(result.is_ok(), "{line}: {:?}", result.diagnostics);
        let op = result.value.unwrap();
        assert_eq!(op.index, index + 7);
        assert_eq!(slice(line, op.span), line);
        assert_eq!(op.source.text, line);
        check_ranges(&op.source);
        let actual = match op.kind {
            OperationKind::Argument {
                owner,
                spread,
                formal,
                value,
            } => {
                assert!(line.contains(&format!("[{}].{formal} =", render_path(&spread))));
                if case == "argument" {
                    assert_eq!(value, PolicyLiteral::Int("-1_0".into()));
                }
                match owner {
                    Selector::Plain(fp) => {
                        assert!(!matches!(case, "concurrency" | "retry" | "unlabeled"));
                        render_field_path(&fp)
                    }
                    Selector::Concurrency(path) => {
                        assert_eq!(case, "concurrency");
                        render_path(&path)
                    }
                    Selector::Retry(fp) => {
                        assert!(matches!(case, "retry" | "unlabeled"));
                        render_field_path(&fp)
                    }
                }
            }
            OperationKind::Definition { owner, site } => {
                assert_eq!(op.source.sites[site].items.len(), 2);
                render_path(&owner)
            }
            OperationKind::Default {
                owner,
                formal,
                value,
            } => {
                assert_eq!(formal, "n");
                assert_eq!(value, PolicyLiteral::Bool(true));
                render_path(&owner)
            }
            OperationKind::AddAttrs(decl) => {
                assert_eq!(decl.formals.len(), 1);
                decl.name
            }
            OperationKind::DeleteAttrs(path) => render_path(&path),
            OperationKind::Set {
                target,
                field,
                value,
                ..
            } => {
                use faro_syntax::syntax::{ast::AttrVal, opline::OpValue};
                match case {
                    "argument-description" => {
                        assert_eq!(field, "description");
                        assert_eq!(*value, OpValue::RawText("café $ !".into()));
                    }
                    "empty-list" => assert!(
                        matches!(*value,OpValue::AttrVal(AttrVal::List{items,..}) if items.is_empty())
                    ),
                    "enumeration" => assert!(
                        matches!(*value,OpValue::AttrVal(AttrVal::List{items,..}) if matches!(items.as_slice(),[AttrVal::Spread(_)]))
                    ),
                    "reserved-key" => assert_eq!(field, "idempotent_by"),
                    _ => panic!(),
                }
                render_field_path(&target)
            }
            _ => panic!(),
        };
        assert_eq!(actual, owner);
        record("operations", case);
    }
    whole_retry();
}
fn whole_retry() {
    let whole = parse_operation("set f.s.retry = (...budget(), on: ['Busy'])")
        .value
        .unwrap();
    assert_eq!(whole.source.sites[0].role, SiteRole::Retry);
    assert_eq!(
        written(&whole.source, whole.source.sites[0].node),
        "(...budget(), on: ['Busy'])"
    );
    for line in [
        "set f.s.retry = on: ['Busy']",
        "set argument retry f.1[p].n = 1",
        "set default A::p.n += 1",
        "set definition p = []",
        "add @m M(...p)",
    ] {
        let result = parse_operation(line);
        assert!(result.value.is_none());
        assert_eq!(result.diagnostics[0].code, "E_OP_PARSE");
    }
}

fn inherited_ops() {
    use faro_syntax::syntax::ast::{BaseType, TypeExpr};
    use faro_syntax::syntax::opline::OpValue;
    let valid = [
        "add datastore db: relational",
        "add relaxation fast_net: \"Network is fast.\"",
        "add column db.t.flag: Bool = false",
        "add struct Receipt",
        "add field Receipt.note: Text(1..32, bytes)?",
        "add type UserId = distinct Uuid",
        "add extern fn hash(x: Bytes(32..32)) -> Bytes(32..32)",
        "add extern_fn noop() -> void",
        "add obligation Obl",
        "add source src",
        "add component comp",
        "add invariant inv { bounded_counter(c.M.n, 0..1) }",
        "add machine c.M = two_phase_lease(per: db.t.id)",
        "add counter c.M.n: Int(0..4) = 0",
        "add transition c.M t1: 'A' -> 'B' on p",
        "add @tx_rw(db.t) [pure] pub port c.p(x: Int) { returns { ok: void } }",
        "add port c.void_p()",
        "add flow f for c.p",
        "add component c2 like c",
        "add pub @webhook Hook(signature: none) { payload: { id: Uuid } }",
        "add @std::bus::message Msg()",
        "set c.p.params += x: Int",
        "set c.p.params -= x",
        "set c.p.ok.when = input.x > 0",
        "set c.p.ok.discharges += [O1, O2]",
        "set c.p.ok.discharges_if_active -= O1",
        "set c.p.ok.transforms = [O1] => O2",
        "set c.p.logic_err = ['A', 'B' when input.x == 0]",
        "set c.p.env_err = []",
        "set c.p.requires = input.x >= 0",
        "set c.p.ensures = result == true",
        "set f.s1.retry = on: ['DbUnavailable'], max_attempts: 2",
        "set db.t.col = Int(1..10)",
        "set db.t.col = Uuid?",
        "set f.relaxed_by = [...local, App::r]",
    ];
    let invalid = [
        "add lock l\nadd lock m",
        "bogus lock l",
        "add 123 x",
        "add lock l extra_body",
        "set bare = 1",
        "set c.p.ok == 1",
        "set c.p.description += hi",
        "set c.p.params = x: Int",
        "set c.p.ok += Int",
        "del a b",
        "set db.t.col = !!!",
    ];
    for line in valid {
        let parsed = parse_operation(line);
        // Whole retry was the one accepted bare-clause form retired in 04.
        if line.starts_with("set f.s1.retry") {
            assert_eq!(parsed.diagnostics[0].code, "E_OP_PARSE");
        } else {
            assert!(parsed.is_ok(), "{line} {:?}", parsed.diagnostics);
        }
    }
    for line in invalid {
        let parsed = parse_operation(line);
        assert!(!parsed.is_ok(), "{line}");
        assert_eq!(parsed.diagnostics[0].code, "E_OP_PARSE");
    }
    assert!(
        matches!(parse_operation("set db.t.col = Uuid?").value.unwrap().kind,
        OperationKind::Set {value,..} if matches!(*value, OpValue::Type(TypeExpr{base:BaseType::Uuid,optional:true})))
    );
}

fn section6(block: &str) {
    use faro_syntax::syntax::opline::{OpInlineBody, OpKind, OpValue, SetOp};
    let operations = block
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with("//"))
        .map(|line| parse_operation(line).value.unwrap().kind)
        .collect::<Vec<_>>();
    assert_eq!(operations.len(), 18);
    assert!(
        matches!(&operations[4],OperationKind::Add{kind:OpKind::Transaction,body:Some(body),..}
        if matches!(&**body,OpInlineBody::ScopedWrap{step_ids,..} if step_ids==&["s3_update_pwd","s4_revoke_sessions"]))
    );
    assert!(
        matches!(&operations[9],OperationKind::Set{field,op:SetOp::AddAssign,value,..}
        if field=="ok.creates" && matches!(&**value,OpValue::Paths(p) if p.len()==1))
    );
    let desc = parse_operation(
        "set settlement_worker.handle_webhook.description = Raw text with $ & # allowed!",
    )
    .value
    .unwrap();
    assert!(matches!(desc.kind,OperationKind::Set{field,value,..}
        if field=="description" && matches!(*value,OpValue::RawText(ref s) if s=="Raw text with $ & # allowed!")));
}

// Reuse the exact raw fixtures without registering the shipping tests twice.
fn inherited_fixture(start: &str, end: &str) -> &'static str {
    include_str!("v02_opline_and_fmt.rs")
        .split_once(start)
        .unwrap()
        .1
        .split_once(end)
        .unwrap()
        .0
}

fn inherited_recovery() {
    use faro_syntax::syntax::ast::TopEntryKind;
    let stray = parse_document("namespace T\n/// orphan\n}\nlock kept_lock\n").result;
    assert!(!stray.is_ok());
    let partial = stray.value.unwrap();
    assert!(
        partial
            .entries
            .iter()
            .any(|e| matches!(e,Entry::Ordinary{declaration,..}
        if matches!(&declaration.kind,TopEntryKind::Lock(l) if l.name=="kept_lock")))
    );
    assert!(canonical(&partial).is_err());
    let inner = "namespace T\ncomponent c { port p() { returns { /// bad1\n ok: void } } }\nflow f for c.p { concurrency { /// bad2\n per: input.id } steps { s1: c.p() catch { /// bad3\n 'E' => rethrow } } }\n";
    let errors = parse_document(inner).result.diagnostics;
    assert_eq!(
        errors
            .iter()
            .filter(|e| e.code == "E_UNATTACHED_DOC_COMMENT")
            .count(),
        3,
        "{errors:?}"
    );
    for text in [
        "pub use std::patterns::tx_rw",
        "pub relaxations { r: \"x\" }",
        "lock flow",
    ] {
        assert!(
            !parse_document(&format!("namespace T\n{text}"))
                .result
                .is_ok()
        );
    }
}

#[test]
fn v02() {
    let blocks = include_str!("../../../docs/lang/03-faro-v0.2-syntax-spec.md")
        .split("```faro\n")
        .skip(1)
        .map(|s| s.split_once("```").unwrap().0)
        .collect::<Vec<_>>();
    assert_eq!(blocks.len(), 8);
    section6(blocks[2]);
    record("v02", "section6");
    inherited_ops();
    record("v02", "additional-operations");
    let prototype =
        include_str!("../../../examples/webhook-showcase/.faro/app/payments/settlement.faro")
            .replacen("faro 0.2", "faro 0.3", 1);
    assert_eq!(round_trip(&prototype), prototype);
    record("v02", "settlement-prototype");
    let messy = inherited_fixture("const MESSY_FMT_INPUT: &str = r#\"", "\"#;")
        .replacen("faro 0.2", "faro 0.3", 1);
    let output = round_trip(&messy);
    assert!(output.starts_with("// header comment\nfaro 0.3\n\n"));
    for expected in [
        "a: Bool?",
        "b: Int(1..10)?",
        "  port void_collapsed(x)\n",
        "env_err: []",
        "/// Doc line 1\n///\n///   - nested bullet\nnamespace App::FmtTest\n",
        "/* trailing block comment */\n",
    ] {
        assert!(output.contains(expected), "{expected} in {output}");
    }
    assert!(!output.contains("Option<") && !output.contains("internal "));
    record("v02", "normalization");
    for (name, block) in ["webhooks", "settlement", "oauth", "checkout", "iam"]
        .into_iter()
        .zip(&blocks[3..])
    {
        let text = if name == "checkout" {
            format!("namespace App::Checkout\n{block}")
        } else {
            block.replacen("faro 0.2", "faro 0.3", 1)
        };
        round_trip(&text);
        record("v02", &format!("section8-{name}"));
    }
    let combo = round_trip(inherited_fixture("const REVIEW_COMBO: &str = r\"", "\";"));
    for expected in [
        "type Payload = {",
        "}?",
        "['Unseen', 'Claimed'] -> 'Unseen' on release_claim",
        "in: 'B' -> 'C' on q",
        "retry: c.b()",
    ] {
        assert!(combo.contains(expected), "{expected}");
    }
    inherited_recovery();
    record("v02", "recovery");
    let deep = inherited_fixture("let src = r\"faro 0.2", "\";");
    let expr = format!("faro 0.3{deep}");
    assert_eq!(round_trip(&expr), expr);
    record("v02", "precedence");
    let utf8 = "namespace T\nrelaxations {\n  r: \"\"\"café 🚀\"\"\"\n}\n";
    assert_eq!(
        round_trip(utf8),
        "namespace T\n\nrelaxations {\n  r: \"\"\"café 🚀\"\"\"\n}\n"
    );
    record("v02", "utf8");
}

fn nesting_limits() {
    for expr in [
        format!("{}x{}", "(".repeat(1_000), ")".repeat(1_000)),
        format!("{}x", "!".repeat(1_000)),
        format!("{}x", "x implies ".repeat(1_000)),
        format!("{}x", "x + ".repeat(10_000)),
        format!("{}x{}", "f(".repeat(1_000), ")".repeat(1_000)),
        format!("x{}", "()".repeat(2_000)),
    ] {
        let text = format!("namespace A invariant deep {{ {expr} }}\nlock good");
        let p = parse_document(&text);
        assert_eq!(p.result.diagnostics[0].code, "E_PARSE");
        assert!(p.result.value.is_some_and(|doc| doc.entries.len() == 1));
    }
    let long = format!("namespace A invariant path {{ x{} }}", ".y".repeat(5_000));
    let out = canonical(&document(&long)).unwrap();
    assert_eq!(out.matches(".y").count(), 5_000);
    for text in [
        format!(
            "namespace A type T = {}Bool{}",
            "Option<".repeat(1_000),
            ">".repeat(1_000)
        ),
        format!(
            "namespace A flow f for c.p {{ steps {{ {}s: c.p(){} }} }}",
            "lock(g) { ".repeat(500),
            " }".repeat(500)
        ),
    ] {
        let p = parse_document(&text);
        assert!(!p.result.is_ok());
    }
}

fn check_comparison_boundaries() {
    let compare = |a: &str, b: &str| {
        let read = |body: &str| shape(&document(&format!("namespace A {body}")));
        read(a) == read(b)
    };
    assert!(compare("@message M", "@message M()"));
    assert!(!compare("@message M", "@message M(/* pair */)"));
    assert!(!compare("[...p] lock l", "[...p()] lock l"));
    assert!(!compare("@decorator lock l", "@decorator() lock l"));
    assert!(!compare("[x: f] lock l", "[x: f()] lock l"));
    assert!(compare("[x, y,] lock l", "[x, y] lock l"));
    for body in [
        "[a b] lock l",
        "[a;b] lock l",
        "[a,,b] lock l",
        "@message M(,)",
    ] {
        assert!(
            !parse_document(&format!("namespace A {body}"))
                .result
                .is_ok()
        );
    }
    let mut altered = document("namespace A [a,b] lock l");
    let original = shape(&altered);
    let comma = altered
        .source
        .tokens
        .iter_mut()
        .find(|t| t.kind == K::Comma)
        .unwrap();
    comma.kind = K::Semi;
    comma.text = ";".into();
    assert_ne!(original, shape(&altered));
    assert!(canonical(&altered).is_err());
}

// Compare parsed AST values independently of the source tape. Canonical
// handles are ranks of normalized structural owner paths. Ordinary nodes with
// spans use the same path ranks, so swapping identical siblings is observable.
mod normalized {
    use super::{Document, Entry, NodeId, OwnerPath, Role, Setting, Source, Span};
    use faro_syntax::syntax::{ast as a, ast_flow as f, authored::SettingsSite, token::Comment};
    use std::collections::{BTreeMap, BTreeSet};

    #[derive(Debug, PartialEq, Eq)]
    /// An independent comparison of actual declaration, site and operand values.
    pub struct Tree {
        version: Option<String>,
        namespace: a::Path,
        description: Option<String>,
        entries: Vec<Entry>,
        sites: Vec<SettingsSite>,
        owners: Vec<OwnerPath>,
    }

    struct Owners<'a> {
        source: &'a Source,
        links: Vec<NodeId>,
        comments: BTreeMap<usize, usize>,
    }

    /// Erase positions and normalize only the documented equivalences.
    pub fn tree(doc: &Document, paths: &[OwnerPath]) -> Tree {
        let owners = paths
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let source = &doc.source;
        let mapper = Owners {
            source,
            links: paths
                .iter()
                .map(|p| NodeId(owners.binary_search(p).unwrap()))
                .collect(),
            comments: source
                .tokens
                .iter()
                .flat_map(|t| &t.leading_comments)
                .enumerate()
                .map(|(i, c)| (c.span.start, i))
                .collect(),
        };
        let mut entries = doc.entries.clone();
        let mut sites = source.sites.clone();
        for entry in &mut entries {
            match entry {
                Entry::Attrs(attrs) => {
                    mapper.link(&mut attrs.node);
                    visibility(&mut attrs.vis);
                    for formal in &mut attrs.formals {
                        mapper.link(&mut formal.node);
                    }
                }
                Entry::Ordinary {
                    node, declaration, ..
                } => {
                    mapper.link(node);
                    mapper.ordinary(declaration);
                }
            }
        }
        for site in &mut sites {
            mapper.link(&mut site.owner);
            mapper.link(&mut site.node);
            for item in &mut site.items {
                match item {
                    Setting::Flag { node, .. } | Setting::Named { node, .. } => mapper.link(node),
                    Setting::Spread { node, actuals, .. } => {
                        mapper.link(node);
                        if let Some(list) = actuals {
                            mapper.link(&mut list.node);
                            for arg in &mut list.args {
                                mapper.link(&mut arg.node);
                            }
                        }
                    }
                }
            }
        }
        Tree {
            version: doc.version.clone(),
            namespace: doc.namespace.clone(),
            description: doc.description.clone(),
            entries,
            sites,
            owners,
        }
    }

    fn visibility(vis: &mut Option<a::Visibility>) {
        if *vis == Some(a::Visibility::Internal) {
            *vis = None;
        }
    }

    impl Owners<'_> {
        fn link(&self, id: &mut NodeId) {
            *id = self.links[id.0];
        }

        fn anchor(&self, span: &mut Span, role: Role) {
            let id = self
                .source
                .nodes
                .iter()
                .position(|n| n.role == role && n.span.start == span.start)
                .unwrap();
            let rank = self.links[id].0;
            *span = Span::new(rank, rank + 1);
        }

        fn comments(&self, comments: &mut [Comment]) {
            for c in comments {
                let rank = self.comments[&c.span.start];
                c.span = Span::new(rank, rank + 1);
            }
        }

        fn fields(&self, fields: &mut [a::FieldDecl]) {
            for field in fields {
                self.anchor(&mut field.span, Role::Field);
                self.comments(&mut field.comments);
                self.ty(&mut field.ty);
            }
        }

        fn ty(&self, ty: &mut a::TypeExpr) {
            while let a::BaseType::Option(inner) = &ty.base {
                *ty = inner.as_ref().clone();
                ty.optional = true;
            }
            match &mut ty.base {
                a::BaseType::List { elem, .. } => self.ty(elem),
                a::BaseType::Map { key, value, .. } => {
                    self.ty(key);
                    self.ty(value);
                }
                a::BaseType::Record {
                    fields,
                    trailing_comments,
                } => {
                    self.fields(fields);
                    self.comments(trailing_comments);
                }
                _ => {}
            }
        }

        fn params(&self, params: &mut [a::Param]) {
            for p in params {
                self.anchor(&mut p.span, Role::Parameter);
                if let Some(ty) = &mut p.ty {
                    self.ty(ty);
                }
            }
        }

        fn generator(&self, m: &mut a::MacroDecl) {
            self.anchor(&mut m.span, Role::Generator);
            self.comments(&mut m.trailing_comments);
            for item in m.body.iter_mut().flatten() {
                self.anchor(&mut item.span, Role::MacroBodyItem);
                self.comments(&mut item.comments);
                if let a::MacroBodyKind::Field(ty) = &mut item.kind {
                    self.ty(ty);
                }
            }
        }

        fn ordinary(&self, e: &mut a::TopEntry) {
            self.anchor(&mut e.span, Role::Entry);
            self.comments(&mut e.comments);
            for m in &mut e.macro_attrs {
                self.anchor(&mut m.span, Role::Decorator);
            }
            visibility(&mut e.vis);
            match &mut e.kind {
                a::TopEntryKind::Import(_) | a::TopEntryKind::Use(_) => {}
                a::TopEntryKind::Relaxations(r) => {
                    r.span = Span::default();
                    self.comments(&mut r.trailing_comments);
                    for d in &mut r.entries {
                        self.anchor(&mut d.span, Role::Relaxation);
                        visibility(&mut d.vis);
                        self.comments(&mut d.comments);
                    }
                }
                a::TopEntryKind::Datastore(d) => self.datastore(d),
                a::TopEntryKind::Struct(d) => {
                    d.span = Span::default();
                    self.comments(&mut d.trailing_comments);
                    self.fields(&mut d.fields);
                }
                a::TopEntryKind::Type(d) => {
                    d.span = Span::default();
                    if let a::TypeRhs::Alias(ty) | a::TypeRhs::Distinct(ty) = &mut d.rhs {
                        self.ty(ty);
                    }
                }
                a::TopEntryKind::ExternFn(d) => {
                    d.span = Span::default();
                    self.params(&mut d.params);
                    self.ty(&mut d.ret);
                }
                a::TopEntryKind::Lock(d)
                | a::TopEntryKind::Obligation(d)
                | a::TopEntryKind::Source(d) => d.span = Span::default(),
                a::TopEntryKind::Invariant(d) => {
                    d.span = Span::default();
                    self.comments(&mut d.body_comments);
                    self.comments(&mut d.trailing_comments);
                    if let a::InvariantBody::Pattern(p) = &mut d.body {
                        self.anchor(&mut p.span, Role::Hook);
                    }
                }
                a::TopEntryKind::Machine(m) => self.machine(m),
                a::TopEntryKind::Component(c) => {
                    c.span = Span::default();
                    self.comments(&mut c.trailing_comments);
                    for member in &mut c.members {
                        self.anchor(&mut member.span, Role::Member);
                        visibility(&mut member.vis);
                        self.comments(&mut member.comments);
                        for m in &mut member.macro_attrs {
                            self.anchor(&mut m.span, Role::Decorator);
                        }
                        match &mut member.kind {
                            a::CompMemberKind::Machine(m) => self.machine(m),
                            a::CompMemberKind::Macro(m) => self.generator(m),
                            a::CompMemberKind::Port(p) => self.port(p),
                        }
                    }
                }
                a::TopEntryKind::Flow(flow) => self.flow(flow),
                a::TopEntryKind::Macro(m) => self.generator(m),
            }
        }

        fn datastore(&self, d: &mut a::DatastoreDecl) {
            d.span = Span::default();
            self.comments(&mut d.trailing_comments);
            for schema in &mut d.schemas {
                self.anchor(&mut schema.span, Role::Schema);
                self.comments(&mut schema.comments);
                self.comments(&mut schema.trailing_comments);
                visibility(&mut schema.vis);
                for m in &mut schema.members {
                    self.anchor(&mut m.span, Role::SchemaMember);
                    self.comments(&mut m.comments);
                    match &mut m.kind {
                        a::SchemaMemberKind::Fk(fk) => fk.span = Span::default(),
                        a::SchemaMemberKind::Column(c) => {
                            c.span = Span::default();
                            self.ty(&mut c.ty);
                        }
                        _ => {}
                    }
                }
            }
        }

        fn machine(&self, m: &mut a::MachineDecl) {
            m.span = Span::default();
            match &mut m.tail {
                a::MachineTail::Pattern(p) => self.anchor(&mut p.span, Role::Hook),
                a::MachineTail::Inline {
                    members,
                    trailing_comments,
                } => {
                    self.comments(trailing_comments);
                    for member in members {
                        match member {
                            a::MachineMember::Counter(c) => {
                                self.anchor(&mut c.span, Role::MachineMember);
                                self.comments(&mut c.comments);
                                self.ty(&mut c.ty);
                            }
                            a::MachineMember::Transition(t) => {
                                self.anchor(&mut t.span, Role::MachineMember);
                                self.comments(&mut t.comments);
                            }
                        }
                    }
                }
            }
        }

        fn port(&self, p: &mut a::PortDecl) {
            p.span = Span::default();
            self.params(&mut p.params);
            let Some(b) = &mut p.body else {
                return;
            };
            let bare = self
                .source
                .tokens
                .iter()
                .filter(|t| t.span.start >= b.span.start && t.span.end <= b.span.end)
                .all(|t| t.leading_comments.is_empty());
            if bare
                && b.requires.is_none()
                && b.ensures.is_none()
                && b.returns.as_ref().is_none_or(|r| {
                    r.logic_err.is_none()
                        && r.env_err.is_none()
                        && r.ok.as_ref().is_none_or(|ok| {
                            ok.ty.base == a::BaseType::Void
                                && !ok.ty.optional
                                && ok.guard.is_none()
                                && ok.obl_mods.is_empty()
                        })
                })
            {
                p.body = None;
                return;
            }
            self.anchor(&mut b.span, Role::PortBody);
            self.comments(&mut b.requires_comments);
            self.comments(&mut b.returns_comments);
            self.comments(&mut b.ensures_comments);
            self.comments(&mut b.trailing_comments);
            if let Some(r) = &mut b.returns {
                self.anchor(&mut r.span, Role::Returns);
                self.comments(&mut r.ok_comments);
                self.comments(&mut r.logic_err_comments);
                self.comments(&mut r.env_err_comments);
                self.comments(&mut r.trailing_comments);
                if let Some(ok) = &mut r.ok {
                    self.anchor(&mut ok.span, Role::Channel);
                    self.ty(&mut ok.ty);
                }
                for outcome in r.logic_err.iter_mut().chain(&mut r.env_err).flatten() {
                    self.anchor(&mut outcome.span, Role::Outcome);
                }
            }
        }

        fn items(&self, items: &mut [f::FlowStepItem]) {
            for item in items {
                let (comments, span, catch) = match item {
                    f::FlowStepItem::Step(s) => (&mut s.comments, &mut s.span, &mut s.catch),
                    f::FlowStepItem::Transaction(b) | f::FlowStepItem::Lock(b) => {
                        self.items(&mut b.items);
                        self.comments(&mut b.trailing_comments);
                        (&mut b.comments, &mut b.span, &mut b.catch)
                    }
                };
                self.comments(comments);
                self.anchor(span, Role::FlowItem);
                if let Some(catch) = catch {
                    catch.span = Span::default();
                    self.comments(&mut catch.trailing_comments);
                    for arm in &mut catch.arms {
                        arm.span = Span::default();
                        self.comments(&mut arm.comments);
                    }
                }
            }
        }

        fn block(&self, block: &mut f::StepBlock) {
            self.anchor(&mut block.span, Role::Section);
            self.comments(&mut block.comments);
            self.comments(&mut block.trailing_comments);
            self.items(&mut block.items);
        }

        fn flow(&self, flow: &mut f::FlowDecl) {
            self.anchor(&mut flow.span, Role::Flow);
            self.comments(&mut flow.trailing_comments);
            if let Some(c) = &mut flow.concurrency {
                self.anchor(&mut c.span, Role::Section);
                self.comments(&mut c.comments);
                self.comments(&mut c.inner_comments);
                self.comments(&mut c.trailing_comments);
            }
            if let Some(b) = &mut flow.steps {
                self.block(b);
            }
            match &mut flow.compensate {
                Some(f::CompensateSection::Steps(b)) => self.block(b),
                Some(f::CompensateSection::Pattern {
                    comments,
                    call,
                    span,
                }) => {
                    self.anchor(span, Role::Section);
                    self.anchor(&mut call.span, Role::Hook);
                    self.comments(comments);
                }
                None => {}
            }
        }
    }
}

fn mutation_checks() {
    use faro_syntax::syntax::ast::{ImportTail, TopEntryKind};
    let d = document(
        "/// App\nnamespace A\nuse A::B as P\n/// define\nattrs p(n: Int = 1) = [...P::q(n: n), on: 2]\n// note\n/// doc\n[pure] lock g\n[pure] lock g",
    );
    let before = shape(&d);
    let rejects = |change: fn(&mut Document)| {
        let mut after = d.clone();
        change(&mut after);
        assert_eq!(after.source.tokens, d.source.tokens);
        assert_ne!(before.tree, shape(&after).tree);
    };
    rejects(|t| t.description = None);
    rejects(|t| {
        let Entry::Attrs(a) = &mut t.entries[1] else {
            panic!()
        };
        a.description = None;
    });
    rejects(|t| {
        let Entry::Attrs(a) = &mut t.entries[1] else {
            panic!()
        };
        a.formals[0].default = None;
    });
    rejects(|t| {
        let Entry::Ordinary { declaration, .. } = &mut t.entries[0] else {
            panic!()
        };
        let TopEntryKind::Use(i) = &mut declaration.kind else {
            panic!()
        };
        i.tail = ImportTail::Plain;
    });
    rejects(|t| {
        let Setting::Spread {
            actuals: Some(args),
            ..
        } = &mut t.source.sites[0].items[0]
        else {
            panic!()
        };
        args.args[0].value = Operand::Forward("different".into());
    });
    rejects(|t| {
        let Setting::Spread { actuals, .. } = &mut t.source.sites[0].items[0] else {
            panic!()
        };
        *actuals = None;
    });
    rejects(|t| {
        let Setting::Named { key, .. } = &mut t.source.sites[0].items[1] else {
            panic!()
        };
        *key = "off".into();
    });
    rejects(|t| t.source.sites[1].owner = t.source.sites[2].owner);
    rejects(|t| {
        let Entry::Ordinary { declaration, .. } = &mut t.entries[2] else {
            panic!()
        };
        declaration.description = None;
    });
    rejects(|t| {
        let Entry::Ordinary { declaration, .. } = &mut t.entries[2] else {
            panic!()
        };
        declaration.comments.clear();
    });
    let mut same = document("namespace A component c {port p() port p()}");
    let original = shape(&same);
    let Entry::Ordinary { declaration, .. } = &mut same.entries[0] else {
        panic!()
    };
    let TopEntryKind::Component(c) = &mut declaration.kind else {
        panic!()
    };
    c.members.swap(0, 1);
    assert_ne!(original.tree, shape(&same).tree);
    assert_ne!(
        shape(&document("namespace A [a, /* note */ a] lock x")).comments,
        shape(&document("namespace A [/* note */ a, a] lock x")).comments
    );
}

fn comment_regressions() {
    use faro_syntax::syntax::ast::TopEntryKind;
    let input = "namespace A\r\n// Łódź\r\nlock l\r\ncomponent c { /* member */ port p() }";
    let doc = document(input);
    let Entry::Ordinary { declaration, .. } = &doc.entries[0] else {
        panic!()
    };
    assert_eq!(declaration.comments.len(), 1);
    assert_eq!(slice(input, declaration.comments[0].span), "// Łódź");
    let Entry::Ordinary { declaration, .. } = &doc.entries[1] else {
        panic!()
    };
    let TopEntryKind::Component(c) = &declaration.kind else {
        panic!()
    };
    assert_eq!(c.members[0].comments.len(), 1);
    assert_eq!(
        round_trip(input),
        "namespace A\n\n// Łódź\nlock l\n\ncomponent c {\n  /* member */\n  port p()\n}\n"
    );
    for sep in [",", ";"] {
        assert_eq!(
            round_trip(&format!(
                "namespace A type T = {{ x: Int /* note */{sep} }}"
            )),
            "namespace A\n\ntype T = {\n  x: Int /* note */,\n}\n"
        );
        assert_eq!(
            round_trip(&format!(
                "namespace A type T = {{ x: Int{sep} /* note */ }}"
            )),
            "namespace A\n\ntype T = {\n  x: Int,\n  /* note */\n}\n"
        );
        round_trip(&format!(
            "namespace A type T = {{ x: Int /* before */{sep} /* after */ y: Bool }}"
        ));
    }
    assert_ne!(
        shape(&document("namespace A type T = { x: Int /* note */, }")).comments,
        shape(&document("namespace A type T = { x: Int, /* note */ }")).comments
    );
    for input in [
        "namespace A struct T { x:Int /* left */; /* right */ y:Int }",
        "namespace A @message M { x:Int /* note */, }",
    ] {
        round_trip(input);
    }
    let long = "x".repeat(90);
    assert_eq!(
        round_trip(&format!("namespace A attrs p = [a, /*{long}*/ b]")),
        format!("namespace A\n\nattrs p = [\n  a,\n  /*{long}*/\n  b,\n]\n")
    );
    assert_eq!(
        round_trip("namespace A type T = List<{ /// docs\nx: Int }>"),
        "namespace A\n\ntype T = List<{\n  /// docs\n  x: Int,\n}>\n"
    );
    round_trip(
        "namespace A component c { port p(x: Map<Int, { /// nested\n field: Option<Bool> }>) }",
    );
}

fn adversarial_recovery() {
    use PolicyRole::{Actual, Call, Declaration, Default, Formal, Group, Label, Spread};
    for reserved in ["source", "type", "lock", "flow", "pub"] {
        let call = format!("f(\n{reserved}:x, relaxed_by:r)");
        let text = format!("namespace A\nattrs p(a:Bool, n:Int={call})=[a]");
        let p = parse_document(&text);
        assert_eq!(p.result.diagnostics.len(), 1);
        let rows = p
            .recovery
            .iter()
            .map(|r| (r.role, r.parent, slice(&text, r.span)))
            .collect::<Vec<_>>();
        assert_eq!(
            rows,
            [
                (Declaration, None, &text["namespace A\n".len()..]),
                (Formal, Some(0), "a:Bool"),
                (Label, Some(1), "a"),
                (Formal, Some(0), format!("n:Int={call}").as_str()),
                (Label, Some(3), "n"),
                (Default, Some(3), call.as_str()),
                (Call, Some(5), call.as_str()),
                (Label, Some(6), reserved),
                (Label, Some(6), "relaxed_by"),
                (Group, Some(0), "[a]")
            ]
        );
    }
    let body = "attrs p = [...A::q(n: f(relaxed_by:x))]";
    let text = format!("namespace A {body}");
    let p = parse_document(&text);
    let rows = p
        .recovery
        .iter()
        .map(|r| (r.role, r.parent, slice(&text, r.span)))
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        [
            (Declaration, None, body),
            (Group, Some(0), "[...A::q(n: f(relaxed_by:x))]"),
            (Spread, Some(1), "...A::q(n: f(relaxed_by:x))"),
            (Actual, Some(2), "n: f(relaxed_by:x)"),
            (Label, Some(3), "n"),
            (Call, Some(3), "f(relaxed_by:x)"),
            (Label, Some(5), "relaxed_by")
        ]
    );
    for good in [
        "pub lock good",
        "[pure] lock good",
        "/// doc\nlock good",
        "@message Good",
        "pub(in A) attrs p=[a]",
    ] {
        for bad in ["attrs p(n:Int=bad(\n", "attrs p(n:Int=bad())=[a] "] {
            let text = format!("namespace A\n{bad}{good}");
            let parsed = parse_document(&text);
            assert_eq!(parsed.result.diagnostics.len(), 1, "{text}");
            let doc = parsed.result.value.unwrap();
            assert_eq!(doc.entries.len(), 1);
            let node = match &doc.entries[0] {
                Entry::Attrs(a) => a.node,
                Entry::Ordinary { node, .. } => *node,
            };
            assert_eq!(written(&doc.source, node), good);
            assert!(
                parsed
                    .recovery
                    .iter()
                    .all(|r| r.span.end <= text.len() - good.len())
            );
        }
    }
    let accepted = format!(
        "namespace A invariant i {{ {}x * 1 }}",
        "x * 1 + ".repeat(64)
    );
    round_trip(&accepted);
}

fn location_checks() {
    use faro_syntax::syntax::authored::DiagnosticSites;
    for (sections, code, primary, related) in [
        (
            "steps {} concurrency {} compensate {}",
            "E_EMPTY_FLOW",
            "run",
            vec!["steps", "concurrency", "compensate"],
        ),
        (
            "steps {} steps {}",
            "E_DUPLICATE_SECTION",
            "steps",
            vec!["steps"],
        ),
        (
            "concurrency {} concurrency {}",
            "E_DUPLICATE_SECTION",
            "concurrency",
            vec!["concurrency"],
        ),
        (
            "compensate = f() compensate {}",
            "E_DUPLICATE_SECTION",
            "compensate",
            vec!["compensate"],
        ),
    ] {
        let text = format!("namespace A\n/* β */ flow run for c.p {{ {sections} }}");
        let p = parse_document(&text);
        let token = |start: usize, name: &str| Span::new(start, start + name.len());
        let target = token(text.rfind(primary).unwrap(), primary);
        let sites = related
            .iter()
            .map(|n| token(text.find(n).unwrap(), n))
            .collect();
        let d = &p.result.diagnostics[0];
        assert_eq!((d.code, d.span), (code, target));
        assert_eq!(
            p.locations,
            [DiagnosticSites {
                code,
                primary: target,
                related: sites
            }]
        );
        let mut wrong = p.locations[0].clone();
        wrong.primary = wrong.related[0];
        assert_ne!(p.locations[0], wrong);
    }
}

fn normalized_widths() {
    assert_eq!(
        round_trip("namespace A\ninternal // keep\nattrs p = [a]"),
        "namespace A\n\n// keep\nattrs p = [a]\n"
    );
    for width in [100, 101] {
        let prefix = "pub /* keep */ attrs p = [";
        let flag = "a".repeat(width - prefix.len() - 1);
        let text = format!("namespace A\n{prefix}{flag}]");
        let body = if width == 100 {
            format!("{prefix}{flag}]")
        } else {
            format!("{prefix}\n  {flag},\n]")
        };
        assert_eq!(round_trip(&text), format!("namespace A\n\n{body}\n"));
    }
    for width in [112, 113] {
        let flag = "a".repeat(width - "[ /*x*/ /*y*/ ]".len());
        let text = format!("namespace A\n[{flag} /*x*/, /*y*/] lock l");
        let body = if width == 112 {
            format!("[{flag} /*x*/ /*y*/ ]")
        } else {
            format!("[\n  {flag} /*x*/,\n  /*y*/\n]")
        };
        assert_eq!(
            round_trip(&text),
            format!("namespace A\n\n{body}\nlock l\n")
        );
    }

    for lead in [
        "internal // keep\n",
        "internal /* keep */ ",
        "/// explanation\ninternal // keep\n",
    ] {
        let prefix = lead.replace("internal ", "");
        for width in [100, 101] {
            let flag = "a".repeat(width - "attrs p = []".len());
            let text = format!("namespace A\n{lead}attrs p = [{flag}]");
            let body = if width == 100 {
                format!("attrs p = [{flag}]")
            } else {
                format!("attrs p = [\n  {flag},\n]")
            };
            assert_eq!(
                round_trip(&text),
                format!("namespace A\n\n{}\n{body}\n", prefix.trim_end())
            );
        }
    }
    for (written, tail, broken) in [
        (" /*x*/,", " /*x*/ ", " /*x*/,"),
        (", /*x*/", " /*x*/ ", ",\n  /*x*/"),
        (" /*x*/, /*y*/", " /*x*/ /*y*/ ", " /*x*/,\n  /*y*/"),
        (" /*x*/ /*y*/,", " /*x*/ /*y*/ ", " /*x*/ /*y*/,"),
        (
            " /*x*/, /*y*/ b",
            " /*x*/, /*y*/ b",
            " /*x*/,\n  /*y*/\n  b,",
        ),
    ] {
        for width in [100, 101] {
            let flag = "a".repeat(width - "attrs p = []".len() - tail.len());
            let text = format!("namespace A\nattrs p = [{flag}{written}]");
            let inline = format!("attrs p = [{flag}{tail}]");
            assert_eq!(inline.len(), width);
            let expected = if width == 100 {
                inline
            } else {
                format!("attrs p = [\n  {flag}{broken}\n]")
            };
            assert_eq!(round_trip(&text), format!("namespace A\n\n{expected}\n"));
        }
    }
}

fn documented_recovery() {
    for broken in [
        "/// broken\nattrs p(n:Int=bad())=[a]",
        "/// broken\npub attrs p(n:Int=bad())=[a]",
    ] {
        let text = format!("namespace A\n{broken}\nlock good");
        let p = parse_document(&text);
        assert_eq!(p.result.diagnostics.len(), 1);
        let doc = p.result.value.unwrap();
        let [Entry::Ordinary { node, .. }] = doc.entries.as_slice() else {
            panic!()
        };
        assert_eq!(written(&doc.source, *node), "lock good");
    }
    for prefix in ["", "/// broken\n", "@d ", "/// broken\n@d() "] {
        let text = format!("namespace A\n{prefix}[...p(n: wrong())] lock bad\nlock good");
        let doc = parse_document(&text).result.value.unwrap();
        let [Entry::Ordinary { node, .. }] = doc.entries.as_slice() else {
            panic!()
        };
        assert_eq!(written(&doc.source, *node), "lock good");
    }
}
