# Faro v0.3 syntax and attribute semantics

**Locked v0.3 specification · M8 complete · 2026-12-16 · documentation only.** The [locked v0.2 specification](03-faro-v0.2-syntax-spec.md) remains the shipping reference. This document specifies a delta against its sections 3–7. The audit describes source at `092f31d` separately from the required v0.3 behavior. Examples and discriminating cases are hand derivations. No v0.3 parser, migration or proof run is implied.

Use [M8](../roadmap/milestones/m8.md) for scope, [design principles](design-principles.md) for rationale and the [decision index](../architecture/decisions/README.md) for accepted constraints. Start with the [two-file example](#two-file-example), [grammar](#grammar-delta), [binding](#binding-and-visibility), [assumption ownership](#assumption-ownership), [expansion](#parameter-binding-and-deterministic-expansion) or [field audit](#field-audit). For observable results see [diagnostics](#diagnostics-and-observable-behavior), [provenance](#scoped-provenance), [edits](#edit-ownership-and-impact), [identity](#identity-and-reuse) and [approval](#pending-proposals-and-replay). For existing catalogs see [version acceptance](#version-acceptance), [migration](#migration-and-tooling-observations) and [release checks](#coordinated-cutover).

## Two-file example

File A, `app/platform/policies.faro`

```faro
namespace App::Platform::Policies

pub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]

pub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]

pub attrs reliable_events(attempts: Int = 3) = [
  ...ordered_events,
  delivery: at_least_once,
  max_attempts: attempts,
]
```

File B, `app/orders.faro`

```faro
namespace App::Orders

use std::bus::message
use App::Platform::Policies::standard_database as global_database
use App::Platform::Policies::{reliable_events as events}

relaxations {
  broker_durable: "Acknowledged publishes survive broker failover."
}

struct OrderCreatedEvent {
  order_id: Uuid
}

[...global_database]
datastore orders_db: relational {
}

[...events(attempts: 5), relaxed_by: [broker_durable]]
@message OrderCreated {
  payload: OrderCreatedEvent
}
```

Read A as three public immutable declarations. `attempts` is a typed formal, `3` its default and `max_attempts` a destination key. The bare spread refers to another set in A. In B, two file-local aliases bind a set apiece. The first prefix applies to a datastore, the second to a generator with a name, zero invocation arguments and one typed body member. The following two entries can replace the last two declarations in B.

```faro
[isolation: read_committed, commit_outcome: unknown_on_err]
datastore orders_db: relational {
}

[
  ordering: partition_fifo,
  per: payload.order_id,
  delivery: at_least_once,
  max_attempts: 5,
  relaxed_by: [broker_durable],
]
@message OrderCreated {
  payload: OrderCreatedEvent
}
```

These are distinct presentations of the same requested behavior. Formatting B keeps both imports and both spreads. The grouping key resolves through `OrderCreatedEvent.order_id`. The attempt counter is bounded by 5. Neither the opt-in nor the generated pending-obligation check proves dispatch or order. Both requested guarantees are unresolved in the generic model. This example defines a message contract without a producer flow or source, so it supplies no execution evidence.

| Edit to the example | Parse, format and expected observation |
|---|---|
| Remove the first policy import and use `[...App::Platform::Policies::standard_database]` | One qualified spread, retained verbatim. Same target and both settings. A private target fails visibility even with this spelling. |
| Replace the grouped import with `use App::Platform::Policies::reliable_events` and write `...reliable_events()` | One unaliased item import and one empty call. Keep both spellings. Same result as `...events()` below. |
| Replace `...events(attempts: 5)` with `...events()` | Empty actual list selects 3. Both retain `partition_fifo`, `payload.order_id`, `at_least_once` and direct consent. Changing the default to 4 affects this consumer, while the explicit 5 stays 5. Both reference the changed definition. |
| Omit `relaxed_by` or use `[]` as its value | Valid syntax. Missing or empty caller consent fails on the generator even when the file declares relaxations. |
| Move `relaxed_by: [broker_durable]` into `reliable_events`, or into another set it spreads | Reject the attempted grant in either definition and identify the affected use. Even a visible public relaxation from another file would fail here. |
| Add `p: Int = serializable(relaxed_by: broker_durable)` to the formals | A call in a default cannot smuggle an opt-in. Reject even if every caller supplies `p`, independently of the type mismatch. The same restriction applies to forwarded values. |
| Add `max_attempts: 1` beside `...events()` | Duplicate after substitution. Identify B's local key, A's key and the spread. Even `3` conflicts. |
| Rename the payload field to `tenant_id` | The declaration still parses. Fail the application to `OrderCreated` and point to `per` in `ordered_events`. A missing field on a named payload matters just as on an inline record. |
| Change `reliable_events` to `pub(in App::Platform)` | Reject either alias or full reference from `App::Orders`. Restrict diagnostic context to the viewer's scope. |

Invalid semantic cases retain their authored structure for diagnosis. Formatting cannot make them valid by deleting or substituting fields.

## Grammar delta

Inherit [v0.2 §5](03-faro-v0.2-syntax-spec.md#L231) lexical classes, names, types, records, expressions and unchanged productions. Replace `File` as below. The optional [header](#version-acceptance) contains one decimal token spelled exactly `0.3`. Replace `TopEntry`, `BracketAttrs`, `MacroAttr`, `MacroDecl`, `PatternCall`, `AttrList` and `AttrVal` as below. Remove `import`, `use` and `MacroDecl` from the inherited `TopEntryTail` to obtain `OrdinaryTail`. `ImportSpec` keeps the v0.2 production and the nonempty group rule. `UseSpec` names an item or items in a group. `Word` includes a reserved word in a key position. Quoted tokens are literal and `?`, `*` denote optionality and repetition.

```ebnf
File           ::= ("faro" "0.3")? DocComment* "namespace" Path TopEntry* EOF
TopEntry       ::= DocComment* (Vis? "attrs" IDENT Formals? "=" BracketAttrs
                             | "use" UseSpec
                             | Vis? "import" ImportSpec
                             | MacroAttr* BracketAttrs? Vis? (OrdinaryTail | MacroDecl))
Vis            ::= "internal" | "pub" ("(" ("parent" | "in" Path) ")")?
UseSpec        ::= Path ("as" IDENT | "::" "{" ImportItem ("," ImportItem)* ","? "}")?
ImportItem     ::= IDENT ("as" IDENT)?
Formals        ::= "(" Formal ("," Formal)* ","? ")"
Formal         ::= IDENT ":" PolicyType ("=" PolicyLiteral)?
PolicyType     ::= "Bool" | "Int" ("(" SignedInt ".." SignedInt ")")?
PolicyLiteral  ::= SignedInt | "true" | "false"
BracketAttrs   ::= "[" Settings "]"
Settings       ::= Setting ("," Setting)* ","?
Setting        ::= Word ":" AttrVal | IDENT | SetSpread
                 | "atomic" ":" "lock" "(" Path ","? ")"
                 | "scope" ":" "flow"
SetSpread      ::= "..." Path Actuals?
Actuals        ::= "(" (Actual ("," Actual)* ","?)? ")"
Actual         ::= IDENT ":" (PolicyLiteral | IDENT)
AtPath         ::= AT_IDENT ("::" Word)*
MacroAttr      ::= AtPath Arguments?
MacroDecl      ::= AtPath IDENT Arguments? ("{" MacroBodyItem* "}")?
PatternCall    ::= Path Arguments
Arguments      ::= "(" AttrList? ")"
AttrList       ::= AttrItem ("," AttrItem)* ","?
AttrItem       ::= Word ":" AttrVal | FieldPath ":" AttrVal | AttrVal
AttrVal        ::= "[" (ListElement ("," ListElement)* ","?)? "]" ("=>" Path)?
                 | "*" | "{" (Word ":" AttrVal ("," Word ":" AttrVal)* ","?)? "}"
                 | RangeSpec | FaroExpr
ListElement    ::= AttrVal | "..." "local"
FlowItem       ::= "concurrency" "{" Settings? "}"
                 | "steps" "{" FlowStepItem* "}"
                 | "compensate" ("=" PatternCall | "{" FlowStepItem* "}")
Retry          ::= "retry" "(" Settings ")"
```

Each flow must have a normal step outside compensation. As in the [flow parser](../../crates/faro_syntax/src/syntax/parser/flows.rs#L33), each of `concurrency`, `steps` and `compensate` may occur at most once in a flow, in any order. Reject two `concurrency` blocks even with disjoint keys, two `steps` blocks even with distinct labels and any second `compensate` section, including a block paired with a pattern.

Use `Retry?` in place of each optional retry clause in `StepDecl` and `FlowStepItem`. Component members still use the inherited prefix sequence and generator production, subject to target validation. This is the parse envelope. The tables below close the valid targets and signatures. The [scalar parameter and call rules](#scalar-parameters) further constrain set signatures and invocations. The broader `AttrVal` in `Arguments` does not apply to `Actuals`.

### Reading a prefix

1. Attach exact `///` documentation before the entire declaration. Skip regular line and block comments during lookahead. Accept `attrs` contextually as a top-level introducer after optional visibility. `struct attrs { attrs: Int }` and `payload.attrs` keep identifier meaning. No nested sets, attributes on a set, decorated sets, assignments after declaration or executable bodies.
2. Scan all of `@Path` before inspecting the next token. A non-reserved identifier immediately after it is the generated **name**. `@message attrs` therefore names a generator instance. A following `(`, `[`, another `@`, visibility or a reserved declaration keyword indicates a decorator before the declaration. After the bracket or visibility slot only a generator can start with `@`. Built-in decorators target ports, built-in generators are top-level. `@message() OrderCreated` is a misplaced decorator. `@message OrderCreated()` is a zero-argument generator, normalized to `@message OrderCreated`. `@message OrderCreated(delivery: at_least_once)` fails the v0.3 signature. Other call families retain their required parentheses.
3. Only a declaration prefix, a set's right-hand side, `concurrency {…}` or `retry(…)` can contain a set spread. A spread uses a `::` path, never a dot projection. Inside a relaxation list `...local` instead enumerates that declaration's namespace where permitted. Inside a settings list `...local` names a set called `local`. No ordinary value, call, property argument, body, row, list or step argument can splice a set.
4. Distinguish `Word:` keys from simple flags. After `atomic:` recognize the reserved `lock` call and after `scope:` the bare reserved `flow`. The [v0.2 tokens](../../crates/faro_syntax/src/syntax/token.rs#L172) cannot start these [ordinary identifier expressions](../../crates/faro_syntax/src/syntax/expr.rs#L551), despite [lock extraction](../../crates/faro_engine/src/check/e0_resolve/collect.rs#L655) and [default flow scope](../../crates/faro_engine/src/check/e3/model/primitives.rs#L190). These two settings alone gain the narrow value forms. Neither keyword becomes an ordinary identifier. A named argument can also use a projected key where the library signature permits it (`require_states`). Scan the candidate path and test for `:`, otherwise parse a positional value. Prefer a list or record at the start of an attribute value and a range for `..n` or signed integer followed by `..`. `*` as a complete cell is a wildcard only in a conservation row. `=>` after a list is the outbox transformation mapping in library arguments. The ordinary expression and type rules still govern function calls, multiplication and record types.
5. A balanced bracket followed by `->` in transition position is a state set. `['A', 'B'] -> self on read` thus needs no prefix. Retain the trailing error-channel split on `.logic_err('T')` and `.env_err('T')`. A whole invariant body of shape `Path(…)` followed by `}` takes the pattern branch. `(predicate(x))` forces an expression. A step named `retry:` has a label, while `retry(…)` after a step is a policy.

### Target and name rules

- Allow exactly one optional nonempty bracket prefix on datastores, schemas, columns, table FKs, locks, obligations, invariants, sources, components, machines, timer transitions, ports, flows and generators with applicable fields below. Do not allow it on namespace, imports, `use`, `relaxations`, relaxation entries, structs, record fields, types, `extern fn`, parameters, table `pk`/`unique`, counters, ordinary transitions, step labels or blocks. A target with only caller-owned fields cannot receive a valid set unless it gains a shareable field. No arbitrary flags, keys or positional values.
- Preserve [visibility](../../crates/faro_engine/src/check/e0_resolve/visibility_helpers.rs#L14). Omitted and explicit `internal` are local to the defining namespace/file. `pub` is public, `pub(parent)` reaches the parent subtree and `pub(in P)` the named subtree. The defining namespace always sees its own declarations. Nested visibility cannot exceed its container. Keep public-signature checks, including the existing opaque `Id` exemption. Scoped output must also observe `@boundary`. For public-signature checking only, permit a public column to reference a private schema through a direct `Fk<db.t(k)>` under all of these conditions. The source schema and its relational datastore are both `pub`. The source column is non-null, outside the primary key and nondeferrable. The author resolves the complete reference by ordinary rules to a different schema in that datastore with omitted or `internal` visibility. The referenced column is non-null, constitutes the entire primary key and directly names a `type T = opaque` declaration. That type and every dependency and forwarding hop needed to expose it must be visible to the entire source column audience. Exempt only the target schema and its key column at this occurrence. Keep ordinary signature checks everywhere else, including nested types. An ineligible reference gets no exception. Preserve the exact bound table and column, nominal table key, opaque type identity, physical representation and immediate FK enforcement. Grant no additional naming, navigation or storage rights. Fully authorized views retain the relationship and full DDL must enforce it immediately. A viewer lacking access to the target receives only the permitted opaque identity and ordinary visible column facts, without target details. Omit the relationship from restricted DDL and mark the projection restricted. Apply the same restrictions to every derived view. `Id` alone creates no FK.
- `use A::B::p as q` introduces an item alias. `use A::B::{p as q, r}` introduces two bindings. `import A::B as B` introduces a namespace alias. An accessible fully qualified set needs no import. Only in spread position may an imported set use its bare binding. Existing library hooks remain distinct. Ordinary bare cross-file items and private facade bypasses remain invalid. Preserve `pub import` facades. Never resolve a collision by traversal order.
- Resolve ordinary definition names at the definition, explicit actuals at their caller and contextual paths against the consuming declaration. Check final target type, range and combination after binding. Preserve list order and reject duplicate effective keys, collisions, shadowing and cycles. A shared definition cannot change a caller's assumption set, including through nested calls, defaults or exclusions. Required consent belongs directly to the consumer. These are constraints from [ADR 001](../architecture/decisions/001-named-attribute-sets.md) and [ADR 008](../architecture/decisions/008-explicit-assumption-ownership.md). See [binding](#binding-and-visibility) and [assumption ownership](#assumption-ownership). Check [expansion limits](#cycles-and-expansion-limits) before substitution.

### Canonical form and rejection checks

Retain two-space indentation, a final newline, the 100-column layout and the existing short prefix exception (up to three items within 112 bytes including indentation). Keep declaration and argument order, names, grouping, qualification, aliases, explicit defaults and comments. Collapse redundant `internal`. Place a short set literal on the declaration line if the complete line fits 100 bytes. Otherwise break the list, indent each item and include a trailing comma. Accept one trailing comma on nonempty comma lists and omit it inline. Keep `///` attached above the prefix. Preserve `//`, `////` and `/* … */` at their owning item or gap and break lines as necessary. If removing generator `()` would lose a comment, retain the commented pair. The two-file example illustrates the expected layout. In particular the 115-byte inline form of `reliable_events` breaks across lines. An empty datastore with braces retains a separate closing line, matching the [formatter](../../crates/faro_syntax/src/fmt/decls.rs#L48).

| Input fragment | Expected reading or rejection |
|---|---|
| `internal attrs policy(n: Int = 3,) = [max_attempts: n,]` | Format as `attrs policy(n: Int = 3) = [max_attempts: n]`. Reject `attrs policy(n = 3)`, `attrs policy = {…}` and a missing `=`. |
| `[...events(attempts: 5,),]` | One spread with one named actual. Format as `[...events(attempts: 5)]`. Reject `[...events.limit]`, `[delivery: ...events]`, `[events()]` and `[...p][...q]`. |
| `use A::B::{p as q,}` | Format as `use A::B::{p as q}`. Reject `use A::B::{}`, `use A::B::{p} as q`, `import A::B::{p}` and `use A::B::OrdinaryType` as a route to a bare type. |
| `@tx_rw(db.t) [pure] port update()` | Parse decorator and flag. Reject incompatible effects after lowering. `[pure] @tx_rw(db.t) port update()` has a misplaced decorator. `pub [pure] port p()` has misplaced visibility. |
| `[atomic: lock(gate)] port write()` | With a visible lock `gate`, match `attrs guarded = [atomic: lock(gate)]` and `[...guarded] port write()`. Reject `lock()`, `lock(a, b)` and a nonlock argument. |
| `[scope: flow] obligation O` | Match `attrs local_scope = [scope: flow]` and `[...local_scope] obligation O`, also the omitted scope. Reject `scope: flow()`, `scope: lock(gate)` or the spread on a port. |
| `[...p] struct T {}`, `component c { attrs p = [pure] }`, `[] lock l` | Reject the target, nested declaration and empty prefix respectively. A dangling `///` or one inside a settings list has no declaration owner. |
| `[relaxed_by: [...events()]]`, `f(...events)`, `[...local()]` as a relaxation value | Reject calls or ordinary set references in values. `[...local]` as a relaxation list is legal only for the sites specified below. |
| `retry(...budget(n: 2), on: ['Busy'])` | A settings spread followed by a tag list, without argument splicing. Reject `retry()` and `retry(max_attempts: 0)`. |
| `concurrency { ...limits, }` | A settings spread in the flow body. Retain multiline block layout. Reject `concurrency(...limits)`. |
| `@message Name { payload = T }` | Parsed assignment, invalid typed payload. `message! Name` remains retired. |

## Binding and visibility

The following rules apply to the complete catalog. The [v0.2 collector](../../crates/faro_engine/src/check/e0_resolve/collect.rs#L48) already rejects duplicate ordinary declarations. Its [alias maps](../../crates/faro_engine/src/check/e0_resolve/collect.rs#L547) and [library imports](../../crates/faro_engine/src/expand/file.rs#L47) can keep the first or the last insertion. [Qualified lookup](../../crates/faro_engine/src/check/e0_resolve/mod.rs#L229) tries a catalog namespace before a local generated name and then an alias. In v0.3 every authored reference must have exactly one accessible route.

### Collecting names

1. Index one file per exact, case-sensitive namespace path. Reject duplicate namespaces as on [disk](../../crates/faro_engine/src/catalog/mod.rs#L386) and in [overlays](../../crates/faro_engine/src/catalog/overlay.rs#L298). Collect all declarations and import headers before checking bodies. Forward references across files and within a file work equally. Mutual file references alone do not prevent name binding. A chain of aliases must terminate at a declaration. Independently, [E1](../../crates/faro_engine/src/check/e1_graph.rs#L51) rejects cycles of `import` edges, including `pub import`, with `E_NAMESPACE_IMPORT_CYCLE`. A `use` or fully qualified reference adds no such edge. A cycle of set spreads remains invalid by any route.
2. In each file use one table for top-level items including relaxation entries and sets, named generator instances, namespace aliases, facade exports and local `use` names, including library hooks. A generator reserves its name once for the resulting component. Index generated children under that owner according to the actual signature and settings. For example, `OrderCreated::Payload` is a type and `OrderCreated::Pending` exists only for a nonterminal message. Neither introduces bare `Payload` or `Pending`. Resolve nested fields, schemas and members inside their containers.
3. Reject every duplicate binding of the same local spelling, even if unused, of different kinds, or referring to the same declaration. Permit two **different** aliases of one declaration. Reject duplicate set formals and a formal shadowing an enclosing file binding. A qualified reference cannot repair a conflicting declaration. Renaming or removing a binding can.
4. Check every import and group member, including unused ones. Check each definition's references for existence, kind and visibility independently of consumers wherever its signature determines them. Defer contextual checks to each application. Reject unresolved and cyclic facade chains. There is no partial binding of a failed group. The result and the set of errors must be invariant under file, declaration and import order. Retain all conflicting sites, ordered for reporting by namespace, relative path and source offset within that text.

### Routes to one declaration

A namespace `import` starts at an absolute catalog namespace. For a grouped `pub import` resolve the source namespace the same way, then publish the named members with their chosen local spellings. Without `as` it binds its final segment, otherwise only the alias. A qualified item path can start at an absolute catalog namespace, a local namespace alias or the owner of a generated child. Follow exported names and namespace aliases segment by segment. A namespace alias starts in its exact imported file. Continue through its bindings, never by appending segments to the imported namespace to find another file. A simple name has only its file binding. There is no enclosing-namespace search.

Count only complete routes accessible **where the reference is written**. Check the author's file scope against each route, including every forwarding hop, container and end declaration, before testing ambiguity or considering a [conditional generated member](#conditional-generated-members). A hidden competitor contributes no candidate, dependency, cycle, charge or diagnostic alongside an accessible route. Independently validate the declarations and imports themselves. With no accessible route report the internal visibility or unresolved error, subject to [scoped lookup](#projection-before-disclosure). With one, check the required kind. Reject multiple accessible routes even when they converge or only one has the right kind. Never choose by longest prefix, declaration order or expected result.

`use` binds a local item name, never a namespace prefix. A group uses its common namespace path and resolves each member as a separate `use`. Its prefix may traverse a local namespace alias or a public facade. The only new exception to [v0.2 qualification](03-faro-v0.2-syntax-spec.md#L76) is using the imported **set** name as the head of a spread, including a called spread. No `pub use`, bare ordinary item import, transitive export of a `use` alias or `use` of a namespace. A local `import N::{p}` remains invalid even for a set. Use a visible `pub import` group to expose an item from a facade. A re-exported set can be spread under that file binding. Continue to require qualification for cross-file ordinary references, including inside the facade.

For the next cases add a file at `app/platform/api.faro`.

```faro
namespace App::Platform::Api

pub import App::Platform::Policies as Defaults
pub import App::Platform::Policies::{standard_database as database}
```

Each row replaces the datastore prefix and its policy import independently. Keep the datastore in B except for the first row. Every row must bind the set declared as `App::Platform::Policies::standard_database` in A. The effective isolation is `read_committed` and the commit outcome is `unknown_on_err`. The store itself belongs to the file where it is declared. Preserve each spelling and its route for navigation.

| Route | Binding in the file using the set | Prefix |
|---|---|---|
| Local in A | None, also works before the set declaration | `[...standard_database]` |
| Absolute in B | None | `[...App::Platform::Policies::standard_database]` |
| Item | `use App::Platform::Policies::standard_database` | `[...standard_database]` |
| Renamed item | `use App::Platform::Policies::standard_database as db_policy` | `[...db_policy]` |
| Group | `use App::Platform::Policies::{standard_database as db_policy, ordered_events}` | `[...db_policy]` |
| Namespace | `import App::Platform::Policies` | `[...Policies::standard_database]` |
| Renamed namespace | `import App::Platform::Policies as P` | `[...P::standard_database]` |
| Re-exported item | `import App::Platform::Api as F` | `[...F::database]` |
| Group through F | `import App::Platform::Api as F` and `use F::{database as db_policy}` | `[...db_policy]` |
| Re-exported namespace | `import App::Platform::Api as F` and `use F::Defaults::standard_database as d` | `[...d]` |

**Facades.** Each forwarding namespace must itself see the next binding and final target. An item re-export must have an audience contained in the audience permitted by every hop and the original item. Compare actual namespace subtrees, including the defining namespace's own access. A namespace export grants access to the namespace name only. Check each requested descendant against the caller and every forwarding namespace, including the originating visibility of any generated child and its parent. An ordinary local namespace import needs no public visibility in its own file. Outside callers cannot traverse that private alias. Preserve the [multi-hop tests](../../crates/faro_engine/tests/v02_expand_e0_e1.rs#L1474), [scoped completion test](../../crates/faro_engine/tests/ide_engine.rs#L237) and [ACME facade](../../examples/acme-platform/.faro/app/security/authentication/mod.faro#L6).

Change A's set to `pub(parent)`, equivalent here to `pub(in App::Platform)`. The unqualified `pub import` of the item in Api now widens access and fails at the facade. Narrow that export to `pub(parent) import`. An `App::Platform::Reader` can still follow either facade route. B cannot use the item via either route, a direct alias, a group or the absolute path. With `internal` only A can use it and Api cannot re-export it. For generated names, if B publicly exposes `OrderCreated` and its public signature, an accessible facade alias `Created` also reaches `Created::Payload` subject to the same checks. `...Created::Payload` always fails the set-kind check.

**Recovery after a failed group.** In the [IDE fixture](../../crates/faro_engine/tests/ide_engine.rs#L247), `pub import App::Sec::Inner::{PublicId, ParentOnly}` widens `ParentOnly`. The entire group fails. Completion for an outside viewer may suggest the independently public `PublicId` as a recovery hint while the file is invalid. No name from this group binds successfully until repair. Never suggest the restricted `ParentOnly` or private `SecretId` to that viewer.

**Private dependencies.** Check a set's reference to a helper set at the definition. A public wrapper may use a private helper. It does not export the helper name. The wrapper's parameter types and ordinary identities exposed by its defaults or resulting settings, including nested resource references, must be visible to its entire declared audience subject to the existing public-signature rules. An exported setting cannot name a private lock through a private helper. Apply this check transitively, independently of existing callers. A caller-supplied value or contextual projection is checked where supplied or applied. Apply [ADR 009](../architecture/decisions/009-semantic-identity-and-edit-ownership.md) to every route, including ambiguity errors. Retain the full chain internally. Indicate restricted origins without revealing hidden names, paths, spans or source to a scoped viewer.

### Distinct owners with the same displayed path

Keep the exact namespace segment sequence **separate** from the ordered chain of declaration kinds, names and enclosing owners. Distinguish authored declarations from generated products by generator instance and member role. Track the generating rule and its version with the evidence. Bind a generator's own internal references directly to its products, including obligation modifiers, payload types and generated checks. Never look them up again by displayed text. Bind authored operands by the ordinary rules at their own sites.

Consider two independent files.

```faro
namespace App

use std::bus::message

relaxations {
  pub broker_durable: "Acknowledged publishes survive broker failover."
}

[relaxed_by: [broker_durable]]
pub @message Topic
```

```faro
namespace App::Topic

pub obligation Pending
```

Both obligations print as `App::Topic::Pending`. Keep both. The async obligation belongs to the message `Topic` in `App`. The flow obligation belongs directly to namespace `App::Topic`. The generated consume, discharge and `NoSilentDrop` references use only the former. Opening or discharging one does not change the other. Compare their active states, leak checks, triggers, traces and origins in both file orders.

- In a third file `namespace Reader` write `import App as Owner` and `import App::Topic as Nested`. An authored `obligation.active(Owner::Topic::Pending)` selects the generated obligation. `obligation.active(Nested::Pending)` selects the authored one. The fully visible absolute operand `App::Topic::Pending` fails with `E_AMBIGUOUS_ROUTE`. Show the namespace boundary and owner for each. If only one is accessible, select it. Switching the operand between aliases changes the binding even though the displayed absolute path and kind agree.
- Add `terminal: true` to the prefix. The generated obligation and check disappear. The authored obligation remains, and a fresh absolute reference resolves to it alone. The old `Owner::Topic::Pending` fails. Do not retarget a saved selector, origin, review or proof. Preserve `Nested::Pending`.
- With both present and visible, reject `set App::Topic::Pending.description = Follow up` with `E_EDIT_TARGET` before checking generated ownership or editability. Use `set Pending.description = Follow up` in the explicit namespace `App::Topic` for the authored declaration. With only the generated target present and visible, the absolute edit fails with `E_PATTERN_OWNED`. Edit the authorized invocation where supported.

Use structural identity throughout lookup, expansion, origins, model state, claim and proof keys, reverse references, navigation, patch selection and review. A joined display string cannot key these records, even with kind attached. Compare the v0.2 [origin recorder](../../crates/faro_engine/src/expand/file.rs#L632) and [ownership check](../../crates/faro_engine/src/query/patch/mod.rs#L327).

### Library names and negative controls

Bind a library invocation through a file's explicit `use` or the full registered `std::…` path. For example, `use std::bus::message as emit` permits `@emit OrderCreated`. `@std::bus::message OrderCreated` needs no import. Aliasing removes the original short spelling unless separately imported. Treat a competing accessible catalog route for a registered library item as an ambiguity, too. Resolve the whole standard path and check its invocation kind. This retires [implicit short generator names](../../crates/faro_engine/src/expand/mod.rs#L220) and [suffix matching](../../crates/faro_engine/src/expand/file.rs#L173), including for property helpers and decorators. An unknown standard member fails. A user-macro import cannot acquire standard behavior by matching the last word. User-defined library expansion remains unsupported.

Reject a library binding that competes with an expression intrinsic in any shared invocation position, before argument checking. For example, `use std::props::require_states as is_some` conflicts with the intrinsic in `requires: is_some(input.x)` for `x: Uuid?`. In v0.2 [expansion](../../crates/faro_engine/src/expand/file.rs#L283) can intercept that call before [intrinsic evaluation](../../crates/faro_engine/src/check/e2_interval/eval.rs#L472). Rename the hook with `use std::props::require_states as states_ok` and write `states_ok(c.M: 'Open')` for the property. Leave `is_some(input.x)` for the intrinsic. Alternatively remove the conflicting `use` and invoke `std::props::require_states(c.M: 'Open')` directly. A fully qualified call alone cannot repair a conflicting binding.

| Independent variation | Required result |
|---|---|
| Add `attrs message = [rank: 1]` or `lock message` alongside B's `use std::bus::message` | Collision in either order. Alias the hook and update its invocation, or remove the conflicting `use` and write `@std::bus::message`. The set alone cannot serve as `@message`. |
| Bind `events` by both a group and a simple import, or also declare `component events {}` | Collision even if both imports name A's same set. A namespace alias or a facade member of that name also conflicts. |
| In B write `import App::Platform::Policies as P` while namespace `P` independently declares `standard_database` | With the absolute item private, `...P::standard_database` still binds A's public set exactly as if the competitor were absent. Compare binding success, visible origins, scoped diagnostics and work charged for the spread. A public competitor, even `pub lock standard_database`, gives `E_AMBIGUOUS_ROUTE`. Rename the alias. |
| `use App::Platform::Policies::{standard_database, missing}` | Unknown member. A valid namespace alone is insufficient. |
| `use App::Platform::Policies::gate` with the public lock below, or `use App::Platform::Policies::{gate as g}` | Wrong kind. Refer to `P::gate` after a namespace import. Neither `...g` nor a bare lock reference is authorized. |
| `use std::bus::message` followed by `...message`, or `...F` for a namespace alias | Wrong kind. A set alias cannot serve as an ordinary value, type, macro, relaxation or namespace either. |
| Two facades export each other's `missing` with no originating item | Cyclic forwarding fails without a selected target. A private item remains inaccessible through any number of hops. |

### Declaration, caller and target

Add these entries to A in the [two-file example](#two-file-example). The public set refers forward to a helper, which itself refers forward to a lock.

```faro
pub attrs serialized = [...guarded]
attrs guarded = [atomic: lock(gate)]
pub lock gate
```

In B, add the following import and declarations. The local `guarded` and `gate` deliberately differ.

```faro
use App::Platform::Policies::serialized as protected_write

lock gate
attrs guarded = [atomic: none]

component ledger {
  [...protected_write]
  port write()

  [...guarded]
  port preview()
}
```

Resolve the nested spread in A, then its lock in A. The inline equivalent in B is `[atomic: lock(App::Platform::Policies::gate)]`. Holding **B's** lock cannot block the write under this setting. A different actor holding **A's** lock can. The preview has no atomicity. Making A's `gate` private would invalidate the public wrapper. A's helper is already private. B cannot use `...App::Platform::Policies::guarded` directly. A boundary view can identify the public wrapper and lock but must mark the intervening owner as restricted. Removing A's lock leaves an unresolved reference even though B has one. Moving the helper reference into B would instead select B's helper. Never search the application for missing definition-site names.

| Reference | Binding |
|---|---|
| A set reference, ordinary resource or declaration in the body | Resolve in the defining file, including its imports and visibility. Keep the resolved identity when substituting. In `reads: [db.t]` both the store and its schema belong to that route. |
| A formal and its uses | A formal belongs to that set. Bind a value reference to its declared formal before substitution. A setting key like `max_attempts:` and a named argument label like `attempts:` belong to the receiving signature. They cannot be replaced by a formal. |
| A supplied value | Bind where that argument is written. In `attrs dispatch(n: Int = 5) = [...events(attempts: n)]` in B, `events` is B's import and `n` is B's formal. With `...dispatch(n: 2)` the nested application gets 2. Forwarding never reinterprets the supplied value as a name in A. |
| An omitted argument with default | Keep the default's definition scope. `...events()` gets A's 3 even when wrapped in B. Only [literal defaults](#scalar-parameters) are valid. No caller binding can replace a default by name. |
| A contextual value | Resolve at each final target. Check generator `payload` and its entire field chain, concurrency `input` paths and the input names in `idempotent_by` there. Enum-like settings, tags and external resource labels retain their field-specific meaning. Do not look them up as sets. |

For instance, keep B's `OrderCreated` and add `struct ReturnEvent { return_id: Uuid }`. Reusing the same prefix on `@message Returned { payload: ReturnEvent }` fails at `payload.order_id` in A's `ordered_events` via `reliable_events`. A valid earlier application cannot cache a successful projection for `Returned`. A missing or wrong-kind resource fails even when replacing it by a same-spelled local resource would have passed.

**Contextual roots.** Classify a setting's path at its written site before looking up ordinary names, checking exports or charging expansion work. In `per`, unqualified `payload.` always starts a generator projection and unqualified `input.` always starts a flow entry projection. The webhook `dedup_key` likewise requires unqualified `payload.`. Preserve this classification through nested sets. Check the entire projection at each eligible consumer. A missing field or wrong target fails without a second attempt as an ordinary path. A formal colliding with the root remains invalid under the [scalar rules](#scalar-parameters). This restriction is specific to these settings.

For example, suppose A also has private stores named `payload` and `input`, each with a schema `events` and column `id: Uuid`. Compare the following independent variations. Unlike the [v0.2 fallback search](../../crates/faro_engine/src/check/e0_resolve/visibility_helpers.rs#L226), declaration order and the existence of a matching column cannot change these interpretations.

| Setting in A | Classification and check |
|---|---|
| `pub attrs by_event = [per: payload.events.id]` | Contextual, no private store dependency. Accept on a message whose payload has `events: { id: Uuid }`. Reject on `OrderCreatedEvent` as originally written and on a lock. |
| `pub attrs by_input = [per: input.events.id]` | Contextual. Accept in concurrency for an entry port with `events: { id: Uuid }`. Reject for a port missing that field and on a source. |
| `attrs by_store = [per: App::Platform::Policies::payload.events.id]` | Ordinary qualified column. Resolve in A and allow a local lock to use it. A public wrapper would expose a private dependency and fails. Use the same qualification for the `input` store. |

The two contextual paths above each cost one short atom, regardless of the eventual payload type or entry port. Each example set therefore costs three units including entry and key. For an ordinary resource count the resolved absolute path, even if its written alias is shorter. If that path exceeds 64 bytes, the additional blocks count at every occurrence. The same classification and visibility rules apply inline, where no spread work is charged.

## Assumption ownership

Treat a relaxation as its declaring namespace and item identity. Keep each written contribution and exclusion with its origin even when several paths identify one premise. Form membership sets by identity. No alias, occurrence in prose or shared setting creates a relaxation. For each check distinguish the owner's requested condition, its resolved premises, their activation in the executing flow and the behavior actually used. [ADR 008](../architecture/decisions/008-explicit-assumption-ownership.md) requires all four distinctions.

### Contributions and activation

- Write `relaxed_by`, `without_relaxations`, `unless_relaxed_by` and conditional settings directly at their allowed targets. Reject them in a set, nested spread, default or forwarded value, including any grant buried inside a call. A policy cannot add an exclusion either. Reject `attrs risky = [isolation: serializable(relaxed_by: db_ok)]` at its definition even if unused. An attempted grant is invalid even if the caller already names the same premise.
- In port, source and concurrency lists and timer inhibition lists, allow explicit visible relaxation paths and `...local`. Only ports and concurrency admit `without_relaxations`. Expand each list in its owner's namespace. An empty list contributes nothing. Both `@message` and `@webhook` require a direct nonempty list of individually named premises. A scalar, `[]`, `[...local]`, missing list, wrong kind, hidden or unresolved path fails for both, even if inherited elsewhere. Keep a valid list on the generated interface as its owner's contribution. Do not copy any special authorization onto unrelated generated operations.
- A port contributes its positive list (empty if absent) minus its own exclusions. For a flow without an explicit positive list, take all local relaxation declarations plus **only the target port's effective contribution**. An explicit flow list replaces both, even when empty. Finally subtract flow exclusions. A called step, source, datastore, peer or imported policy cannot augment this result. This differs from [v0.2 E3](../../crates/faro_engine/src/check/e3/model/contracts.rs#L300), which reads the target's raw positive list. Compare the [E0 subtraction](../../crates/faro_engine/src/check/e0_resolve/relaxations.rs#L25).
- A setting with a nested `relaxed_by` call argument takes one visible relaxation path or a nonempty explicit list of paths. All must be active in the flow executing the operation. Treat a port's own exclusions as a veto on its hooks even when the flow acquired the premise independently. A flow exclusion applies throughout that flow. A source's list records dependencies without adding to flow inheritance. A valid inactive premise selects the stated pessimistic behavior. Invalid binding is an input error, never a request to weaken the setting.

### Two namespaces and an exclusion

The following files distinguish the flow target from a port called by a step. Both declare `clock_ok`. Only `App::Gateway` declares `link_ok`.

```faro
namespace App::Gateway

relaxations {
  pub clock_ok: "The gateway clock is synchronized."
  pub link_ok: "The link stays up during submission."
  audit_ok: "Gateway auditing is available."
}

pub component sender {
  [relaxed_by: [...local], without_relaxations: [clock_ok]]
  pub port submit(id: Uuid)
}
```

```faro
namespace App::Billing

import App::Gateway as G

relaxations {
  clock_ok: "The billing clock is synchronized."
}

attrs local = [max_actors: 1]

component ledger {
  [relaxed_by: [G::clock_ok]]
  port record(id: Uuid)
}

flow submit_bill for G::sender.submit {
  concurrency {
    ...local,
  }
  steps {
    record_bill: ledger.record(id: input.id)
      return ok()
  }
}
```

Here `...local` in `concurrency` is a spread of the set named `local`. It supplies one actor. In a relaxation list `...local` enumerates relaxation declarations in the file owning the list. It never follows imports, facade exports or policies. The target port first includes all three gateway premises, then removes the gateway clock. The [required normal step](../../crates/faro_engine/src/check/e0_resolve/flows.rs#L98) passes the entry ID to a local void port. It adds a single [dependency](../../crates/faro_engine/src/check/e1_graph.rs#L145) from `sender` to `ledger`. The called port names the gateway clock but cannot restore it to the flow.

| Change to the concurrency settings, retaining the spread | Active premises in the full model |
|---|---|
| No relaxation fields | Billing's clock, gateway link and gateway audit |
| `without_relaxations: [G::link_ok]` | Billing's clock and gateway audit |
| `relaxed_by: [...local]` | Billing's clock only |
| `relaxed_by: []` | None |
| `relaxed_by: [G::clock_ok, G::link_ok], without_relaxations: [G::link_ok]` | Gateway clock only. The port's own exclusion still vetoes that premise for a hook on `submit`. |
| `relaxed_by: [G::audit_ok]` | Inaccessible reference, invalid even though the default inherited that premise internally |
| `relaxed_by: [...G::local]` or `without_relaxations: [missing]` | Invalid spread or unresolved exclusion. Neither selects a fallback. |

A private inherited identity remains available for checks owned in its declaring scope. It gives the caller no new naming rights. Show a restricted contribution to a billing viewer, preserving its effect without disclosing its identity or source. An explicit replacement can discard inherited contributions together. This rule for port inheritance is independent of the export checks on a shared set.

### Consent for a specific effect

These three direct bracket settings use ordinary attribute calls. The receiving declaration owns the choice and all operands. Require each named argument exactly once and reject unknown or positional arguments. In addition to the activation rules above, each premise in these calls must appear **by explicit path** on that same declaration's positive `relaxed_by` list. Compare resolved identities. A `...local` contribution, a flow's inheritance or a generic nonempty list alone cannot supply this association. A valid gate can remain inactive. A mismatched operand, missing required consent or wrong target is invalid.

| Target and field | v0.3 role and signature | v0.2 evidence | v0.3 control |
|---|---|---|---|
| External port `retry_effect` | A direct `retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: r)`, optional | [Port model](../../crates/faro_engine/src/check/e3/model/primitives_ports.rs#L59) records a flag and positive premises. [Activation](../../crates/faro_engine/src/check/e3/explore/eval_pred.rs#L77) accepts an empty set. [Exploration](../../crates/faro_engine/src/check/e3/explore/actor_outcomes.rs#L178) can skip logic errors | Require exact ordered `idempotent_by` inputs and complete external resource set. Omitted or inactive keeps repeat effects. A different key retains a second effect even with active consent. |
| Authored external port `external_failure` | A direct `external_failure: none(resources: [smtp], relaxed_by: r)`, required only with explicit `env_err: []` | [Port check](../../crates/faro_engine/src/check/e0_resolve/ports.rs#L206) tests raw attributes | Require exact external resource set. Reject omission of the environment channel, a gate alongside actual environment outcomes or a gate on a nonexternal port. |
| Nonterminal `@message.dead_letter_failure` | A direct `dead_letter_failure: none(dlq: DeadLetters, relaxed_by: r)`, optional | [Generated compensation](../../crates/faro_engine/src/expand/macros_bus.rs#L370) has no failure branch | Require the named, visible `dlq` target after binding. Reject a different destination, absent route, terminal message or gate on a webhook. Without this gate keep the failure gap visible. |

Verify each binding against the receiving declaration's final fields, including decorator operands. `keys` names a nonempty tuple of distinct port inputs. `resources` names a nonempty set of distinct external labels, compared as exact label paths on this port. Neither a shared label nor a matching key establishes physical identity between two ports. `dlq` names a message and compares by declaration identity. These repeated operands prevent a policy edit from transferring the consumer's permission to another key, resource or route. Reject a mismatch before proof. A change to a declaration behind an unchanged identity still requires review of its affected consumers.

**Input keys.** In both `idempotent_by` and `retry_effect`'s `keys`, each element is a bare `IDENT` or exactly `input.Word`, naming one parameter of the receiving port. Use the latter for reserved [parameter names](03-faro-v0.2-syntax-spec.md#L72). For `port charge(on: Uuid, true: Bool, id: Uuid)`, compare `idempotent_by: [input.on, input.true, id]` inline or via a set with direct `keys: [input.on, input.true, input.id]`. Both resolve to the same ordered tuple. Resolve this contextual `input.` only at the port. Never follow imports, ordinary names or nested record fields. A formal colliding with the root or used as a bare element fails the [formal rule](#scalar-parameters). A field label following the dot is never a formal. Preserve the authored spelling and compare by resolved input identity.

Reject duplicate inputs including `[id, input.id]`, deeper projections and bare literals such as `true` with `E_ATTR_TYPE` in `idempotent_by` or `E_GATE_INVALID` in `keys`. A bare `on` cannot start an expression and gives `E_PARSE`. A missing input gives `E_INVALID_PROJECTION`. Locate the offending element, or the applying spread with the defining element related, and relate the port. A well-formed but reordered tuple fails `E_CONSENT_MISMATCH`. During migration, compare the old key list with the actual signature and write reserved names explicitly at both sites. Never reinterpret a literal as a parameter.

**Retry control.** The following gateway can time out after an applied debit.

```faro
namespace App::Payments

relaxations {
  clock_ok: "The gateway clock is synchronized."
  debit_once: "The provider applies one debit per request ID on a retry."
}

attrs debit = [external: [psp], idempotent_by: [id]]

component gateway {
  [
    ...debit,
    relaxed_by: [clock_ok, debit_once],
    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),
  ]
  port charge(id: Uuid, account: Uuid) {
    returns {
      ok: void
      env_err: ['Timeout']
    }
  }
}
```

Compare inline `external: [psp], idempotent_by: [id]`. In both forms, on the same actor's retry of this operation after an applied timeout, require active `debit_once` and a proven equal complete key before assuming suppression of the repeated external debit. Preserve local updates, obligation checks and possible logic and environment errors. A fresh call, a different port or actor, a different key or an unapplied first attempt gains no suppression from that history. If applied status or equality is uncertain, preserve the possible repeat. If the external effect cannot be separated from other outcomes, retain uncertainty and report `UNKNOWN(reason)` for dependent claims. An assumed suppression cannot serve as proof of the corresponding requirement.

Remove the call but keep both premises active. The second debit remains possible. Remove only `debit_once` from the outer list or replace it with `...local` while retaining the call and reject the missing explicit association. Exclude it on the port or executing flow and keep the repeated debit possible. With the original gate restored, changing only the policy to `[external: [backup], idempotent_by: [id]]` or to `[external: [psp], idempotent_by: [account]]` fails the direct check. Compare the [old retry regression](../../crates/faro_engine/tests/m2d_review_regressions.rs#L896), which relied on `...local`.

**Mixed local and external effects.** Record application separately for each effect from the **first** attempt onward. A datastore rollback restricts only that store's writes. Neither a timeout nor rollback implies that an external debit failed. Conversely an applied debit alone establishes no local commit. Preserve all combinations permitted by the operation, guards and effective settings unless the model independently establishes a dependency. Stage and roll back local transaction effects under the usual rules. Preserve independent external effects and the obligations attached to the observed outcome. Apply outcome modifiers before retry routing. A retry or subsequent rollback cannot silently erase an outstanding external obligation.

For [ACME charge](../../examples/acme-platform/.faro/app/commerce/checkout.faro#L177), start Uncharged with the hold Held, valid actor and amount, active [known rollback](../../examples/acme-platform/.faro/app/commerce/checkout.faro#L30) and no assumed suppression. On the first `'GatewayTimeout'` keep the local payment unchanged, permit both an applied and an unapplied remote debit, and create the declared `ChargeObligation` in either case. It is active before the [second attempt](../../examples/acme-platform/.faro/app/commerce/checkout.faro#L384). A second debit is possible on the applied branch. With an active matching gate and a proven equal complete key, suppress only that repeat. On the unapplied branch a first debit remains possible. Preserve possible errors, the local update on success and the handler on exhaustion. With unknown local commit, also consider a local application on timeout. A remote debit count and the store-backed `net_captures` counter need separate evidence.

The shipping [timeout branches](../../crates/faro_engine/src/check/e3/explore/actor_outcomes_env.rs#L77) can [apply normal machine transitions together](../../crates/faro_engine/src/check/e3/explore/actor_outcomes_env.rs#L324), [retry before outcome modifiers](../../crates/faro_engine/src/check/e3/explore/actor_outcomes_env.rs#L162) and [exclude mixed ports from transaction staging](../../crates/faro_engine/src/check/e3/explore/actor_tx.rs#L66). If the split is unavailable, report `UNKNOWN(unsupported_semantics)` for dependent claims. Never treat a merged application as a witness or use its missing combinations to establish safety.

**Two callers of one external port.** Add `mail_up: "The mail service responds without environmental failure."` to the same relaxation block and the following port inside `gateway`.

```faro
[
  external: [smtp],
  relaxed_by: [mail_up],
  external_failure: none(resources: [smtp], relaxed_by: mail_up),
]
port notify() {
  returns {
    ok: void
    env_err: []
  }
}
```

Flow A with `relaxed_by: [mail_up]` can rely on the absence of the declared external failure for that call. Flow B with `without_relaxations: [mail_up]` cannot. B keeps possible failure and `UNKNOWN(reason)` where no failure behavior is modeled. Neither caller acquires a delivery guarantee. Repeat with `attrs mail = [external: [smtp]]` and `...mail`. The same results must hold. An empty list, an exclusion alone or deleting the call while retaining the list fails validation. An actual environment tag restores the ordinary case once the special gate is removed.

**Dead-letter control.** In B of the [two-file example](#two-file-example), add `route_up: "The dead-letter operation completes without environmental failure."` to the relaxation block and use the following entries in place of its message.

```faro
[terminal: true, relaxed_by: [broker_durable]]
@message DeadLetters {
  payload: OrderCreatedEvent
}

[
  ...events(attempts: 5),
  dlq: DeadLetters,
  relaxed_by: [broker_durable, route_up],
  dead_letter_failure: none(dlq: DeadLetters, relaxed_by: route_up),
]
@message OrderCreated {
  payload: OrderCreatedEvent
}
```

Only an active `route_up` with this direct binding can exclude the corresponding environment failure on `OrderCreated.dead_letter`. Keep the successful path's conditional discharge. Remove the call or exclude `route_up` and a claim relying on that discharge remains unknown when failure is unmodeled, even with both generators' positive lists. Replacing `dlq: DeadLetters` with a spread that names the same message preserves the check. Redirecting the shared route fails it. No consent proves routing, durable transfer, dispatch or order. In [ACME](../../examples/acme-platform/.faro/app/pipeline/events.faro#L38), the presence of `dlq_durable` on `RawTelemetry` alone grants no exception.

### Peer and joint events

Compute each actor's effective premises from its own flow, including in the peer position. Apply that flow's crash policy and its operations' gates. Keep actor bounds, selected peers and enforced invariants explicit for the entry being checked. Reverse the entry and peer in the [mixed-flow control](#sources-flow-selection-and-retry) and the two-caller case above. The effective behavior of a given actor's calls must stay the same. A permission to suppress a crash for A never suppresses a crash for B.

For an indivisible event shared across flows, require a common authorization across all flows participating in that execution, including affected participants that have finished a step or have yet to run. Use the intersection of those flows' active premises for the event. Do not extend this rule to two distinct transactions merely because they touch the same resource. With no participants or unresolved participation, do not suppress a fault. Preserve possible outcomes and report `UNKNOWN(reason)` wherever coverage depends on an unresolved choice.

Timer inhibition is **any** listed premise in that intersection, unlike ordinary all-of gates. For `unless_relaxed_by: [r, s]`, A alone with `r` inhibits the timer. A with `r` and B with `s` share no inhibitor and expiry remains possible. If both have `s`, inhibit and report `s`. The [v0.2 timer test](../../crates/faro_engine/src/check/e3/explore/sources.rs#L544) instead checks for any listed premise in an entry-wide set. Distinguish shared event coverage from a self-only execution.

### Lifting an assumption

Use the same scratch-only activation override for `assume.lift`, [sensitivity](../../crates/faro_engine/src/query/sensitivity/mod.rs#L560), repair comparisons and evaluation. Validate the source being compared, including any independently specified candidate operations, **before** the override. Resolve requested premises by authorized identity under the [binding and projection rules](#projection-before-disclosure). Reject an ambiguous, inaccessible, missing or wrong-kind target with the applicable lookup diagnostic at the request. Fail the whole request without a partial comparison.

For each executing flow subtract the lifted identities from the active set **after** ordinary inheritance, replacement and exclusions, **before** evaluating any gate or shared intersection. This includes aliases, explicit positives, inherited contributions and peer flows. Deactivating one input to an all-of gate can disable that gate without deactivating its other inputs elsewhere. A different common timer inhibitor can still suffice. Apply the same rule to every selected identity in a [defaults bundle](../../crates/faro_engine/src/query/sensitivity/mod.rs#L675). Identify the exact selection and report omissions. A previously unexercised gate alone cannot justify an unchanged verdict.

Keep declarations, generated shape, positive associations, explicit grants, vetoes, requirement keys, claims and triggers intact. In particular, never strip [port keys](../../crates/faro_engine/src/query/what_if/lift.rs#L116) or [generator premises](../../crates/faro_engine/src/query/what_if/lift.rs#L202). Record the override separately with affected actors, gates, `W_INACTIVE_GATE` where applicable and actual fallbacks. Recheck behavior-dependent validation. If a hypothetical setting makes a handler invalid, return the applicable static diagnostic for that variant without a model verdict. Do not repair the handler in the comparison. A lift cannot fix invalid input.

Compare identical inventories and bounds on the same candidate with and without the override. Reassess coverage, witnesses and unknowns for the changed behavior. Distinguish invalid or skipped comparisons, unsupported behavior and incomplete runs from a demonstrated difference or completed unchanged check. Include the override identities and scope in verification records. Keep speculative results separate from baseline evidence and ineligible for promotion, even when lifting an already inactive premise.

- For the [debit](#consent-for-a-specific-effect), use a caller with both premises active and a retry on `'Timeout'`. Compare inline and spread forms through both what-if and sensitivity. In every run preserve `idempotent_by: [id]`, the matching explicit gate, both positive entries and the idempotence claim. Preserve both first-attempt timeout possibilities and any associated obligations before retry. Lifting `clock_ok` alone leaves suppression available after an applied debit with a proven equal key. Lifting `debit_once` disables suppression and permits that same repeat. After an unapplied timeout the first debit remains possible in all three runs. With a port or flow veto already in place, neither lift can restore suppression. Without a gate no lift creates one. The generic model's unsupported idempotence claim remains `UNKNOWN(unsupported_semantics)` throughout.
- Lift `broker_durable` alone for [B](#two-file-example). Its direct nonempty list stays valid, even with no caller. Preserve the generated checks, delivery and FIFO claims and their coverage gaps. In the [dispatched variation](#a-dispatched-message) an executing flow cannot activate that premise under the override. Preserve the independent quiescent leak and `VIOLATED` alongside the unknowns.

## Parameter binding and deterministic expansion

A set has one immutable signature and one ordered body. Each spread creates a fresh binding. Keep the written call, the definition, the selected actual or default, and every forwarding site associated with the resulting setting. Formatting preserves the call and its named argument order. It never writes back an expanded body or fills in omitted values.

### Scalar parameters

Apply the [grammar](#grammar-delta) for `Formal` and `Actual` even when a parser can recover a broader value. Keep the invalid source available for diagnostics, including attempts to hide consent in malformed calls.

- Every integer setting, inline or shared, and every policy `Int` has the signed 128-bit domain `−2^127` through `2^127 − 1`. Read a [decimal integer token](../../crates/faro_syntax/src/syntax/lexer.rs#L305) with its optional minus as one signed value. Ignore digit separators for comparison. Check overflow on the signed result, including the minimum value. `Int(lo..hi)` requires two in-domain literal endpoints with `lo ≤ hi`, inclusive. `Int(3..3)` admits 3 alone. Reject `Int(1..)`, `Int(5..1)` and overflow. This follows the width used by [E2](../../crates/faro_engine/src/check/e2_interval/mod.rs#L52). Policy bounds do not widen a destination such as lock rank or message attempts.
- `Bool` accepts only `true` and `false`. No conversions, optional types, type aliases, decimals, tags, strings, collections, resource parameters or executable expressions. Fixed values in the body still use the destination vocabulary, for example `on: ['Busy']`.
- Check **every** default at its declaration even if all callers supply the argument. A default must be a literal of the declared kind and within its range. Reject `attrs bad(a: Int = 2, b: Int = a) = [rank: b]`, self references, later references and computed defaults. No declaration-time evaluation of arbitrary expressions.
- A definition without formals omits parentheses and requires a bare spread. With one or more formals, parentheses are mandatory at every spread, including `...events()` when all arguments default. Reject `attrs fixed() = [rank: 1]`, `...standard_database()` and `...events`. The separate generator rule still normalizes `@message OrderCreated()`.
- Supply each named actual at most once in any order. Reject unknown names, positional arguments and missing required arguments. Bind in formal declaration order. Use the exact actual when present, otherwise the callee's own default. Required and defaulted formals may interleave. The only identifier actual is a bare formal of the immediately enclosing set, resolved at that call site. Separate invocations share no bindings.
- A formal can stand for a whole scalar setting value of its kind or a forwarded actual. It cannot replace a key, flag, call name, tag, field projection, resource, path segment, list element, relaxation or grant. A matching formal in a value position cannot fall back to an ordinary reference when its kind is wrong. For instance `attrs bad(p: Int) = [external: [p]]` fails. A named argument label is always a signature slot. Likewise `attrs bad(payload: Int) = [per: payload.order_id]` conflicts with the contextual root, and `attrs bad(unordered: Bool) = [ordering: unordered]` cannot use a formal as a keyword. Rename the formal.

For a lock use `attrs ranked(n: Int(1..9), again: Bool = false) = [rank: n, reentrant: again]`.

| Application | Binding or rejection |
|---|---|
| `[...ranked(n: 2)] lock gate` | Inline `[rank: 2, reentrant: false]`. The set supplied both fields. |
| `...ranked(again: true, n: 9)` | Inline `rank: 9, reentrant: true`. Nesting in separate operations by the owner is permitted. |
| `...ranked()` or `...ranked(again: false)` | Missing required `n`. |
| `...ranked(n: 2, n: 2)` or `...ranked(n: 2, other: true)` | Repeated or unknown argument, even when the value would fit. |
| `...ranked(2)`, `...ranked(n: input.id)` or `...ranked(n: 1 + 1)` | Invalid actual form. |
| `...ranked(n: true)` or `...ranked(n: 2, again: 0)` | Wrong scalar kind. |
| `...ranked(n: 0)` or `...ranked(n: 10)` | Outside the formal's range before lock validation. |
| Change the default to `again: Bool = 0` | Invalid declaration even for the application explicitly supplying `true`. |

### Nested forwarding

Use the [two-file example](#two-file-example) unchanged first. `...global_database` contributes the two explicit store settings, both equal to their omitted defaults. `...events()` selects 3 and `...events(attempts: 5)` selects 5. Both use the same `ordered_events` definition, and `relaxed_by` stays directly on B's message.

In a **separate variant**, replace A's `reliable_events` with these two entries, retaining `ordered_events` and B's aliases.

```faro
pub attrs retry_budget(attempts: Int = 3) = [max_attempts: attempts]

pub attrs reliable_events(attempts: Int = 5) = [
  ...ordered_events,
  delivery: at_least_once,
  ...retry_budget(attempts: attempts),
]
```

In `attempts: attempts` the label identifies the inner signature slot. The value comes from the outer invocation. The inner default is skipped whenever that value is forwarded, including when the outer value came from its own default.

| Prefix spread in B | Outer binding | Inner binding | Resulting `max_attempts` |
|---|---|---|---|
| `...events()` | default 5 | supplied 5 | 5 |
| `...events(attempts: 5)` | explicit 5 | supplied 5 | 5 |
| `...events(attempts: 2)` | explicit 2 | supplied 2 | 2 |
| `...events()` after changing the inner default to 4 | default 5 | supplied 5 | 5 |
| `...events()` after replacing the nested call with `...retry_budget()` in the original variant | default 5, unused | default 3 | 3 |

The first two rows reproduce the [inline five-attempt message](#two-file-example) exactly. Expand `ordered_events` first to `ordering: partition_fifo, per: payload.order_id`, then `delivery: at_least_once`, then `max_attempts: 5`, finally B's `relaxed_by: [broker_durable]`. At attempt 3 an ordinary nack can still requeue. In the original three-attempt case that nack yields `'MaxRetriesExhausted'`. Both keep the same limits on delivery and FIFO evidence.

For retry in B add `use App::Platform::Policies::retry_budget`. With an applicable environment error and handler, `retry(on: ['Busy'], ...retry_budget())` expands to `retry(on: ['Busy'], max_attempts: 3)`. With no `max_attempts` setting the retry policy instead selects 2 and a message selects 1. The [attempt matrix](#sources-flow-selection-and-retry) applies to both explicit literals and forwarded values. For example, 17 and 255 pass both unrestricted `Int` bindings but fail on the message. They succeed on retry. Zero and 256 fail at both destinations. With unrestricted `n: Int`, `rank: n` given `9_223_372_036_854_775_808` passes the formal but exceeds signed 64-bit rank. Conversely `max_actors: 3` in `concurrency` is valid but exceeds E3 coverage.

**When a range is checked.** Require the same scalar kind on a forwarding edge. A wider outer integer type can forward into a narrower one. Check the actual number at each invocation. Change the inner type to `Int(1..16)`. A call forwarding 17 now fails at the inner binding, before destination validation. A nested literal `...retry_budget(attempts: 17)` in that variant is invalid even in an unused outer set. A default outside its own declared range is likewise invalid. An unrestricted `Int = 17` default is legal. Its use on a message fails only when selected and applied. Overriding it with 5 succeeds.

**Unused definitions.** Consider `attrs budget(n: Int = 0) = [max_attempts: n]` in isolation. Its default satisfies the formal type. Checking the definition alone leaves `n` symbolic. These variants are independent.

| Definition | Required result before any receiving declaration |
|---|---|
| `attrs broken = [...budget(n: 0)]` | Reject. The substituted `max_attempts: 0` is legal nowhere, just like a literal 0 in the body. |
| `attrs chosen = [...budget()]` | Reject. This call selects the zero default and produces the same invalid setting. |
| `attrs override_zero = [...budget(n: 5)]` | Accept. The zero default is unselected. The effective setting is 5. |
| `attrs later = [...budget(n: 17)]` | Accept because retry admits 17. Applying `later` to a message fails. |
| `attrs forward(m: Int) = [...budget(n: m)]` | Check the integer kind. If another unused definition spreads `...forward(m: 0)`, reject that definition because the final output is now concrete. |

**Hidden grants.** Even with a visible `broker_durable`, reject `attrs hidden = [commit_outcome: known_rollback(relaxed_by: broker_durable)]`, `attrs wrapped = [...hidden]` as a route to that grant, and `...retry_budget(attempts: known_rollback(relaxed_by: broker_durable))`. The last also violates the scalar argument rule. The [default control](#two-file-example) fails before any caller can bypass it. A Boolean cannot be forwarded into an assumption position. Expanding `retry_budget` never satisfies a generator's required local list.

### Conditional generated members

An accessible generated child can make an otherwise unique absolute route ambiguous. Resolve this without assuming that all possible children exist, and without allowing a spread to select the very shape needed to bind it.

1. Reserve generator owners and index the unconditional members. For each written reference, discard inaccessible routes through any hop, owner or member before recording even potential conditional routes. Use the declared visibility and owner of each possible product. An inaccessible child cannot demand a selector or create a provisional edge. A child can never be a set. No provisional child may satisfy a binding or supply a budget identity. For the set dependency graph only, retain the unique candidate set behind a spelling that also has a potential child route. This is a provisional edge, without authority to expand the spread or ignore a competing route. Unconditional competing routes fail immediately. Check ordinary set cycles on the resulting graph.
2. Before charging work, settle any lookup whose result depends on a conditional member. Only these lookups demand early selection of a generator's member set. A message uses `terminal`, default false. A webhook's `verify_signature` depends on `signature` and the presence of `replay_window_ms`. Use the same omission rules as the [generator audit](#generators). Include unused imports and definitions in lookup checks.
3. On the acyclic provisional graph, summarize just the fields controlling the demanded membership. Process children before parents. For each such field keep a producer count saturated at two, one literal or formal reference when unique and the route dependencies of that contribution. Substitute one forwarded scalar or selected default per edge as needed. A repeated contribution remains repeated. Do not copy bodies or enumerate paths. Store dependency edges to existing summaries. Reject a missing required, malformed or duplicate selector **needed for this lookup** here. Other expanded duplicates, including a repeated `terminal` with no early lookup depending on it, still follow the budget checks.
4. If choosing G's members depends on binding a contributing spread whose route needs H's members, record G → H, including intermediate calls and imports. Reject self-dependency and indirect cycles with the participating selector, lookup and spread sites. Use the same deterministic [cycle witness rule](#cycles-and-expansion-limits) on generator identities. Never try alternative shapes until one binds. Process acyclic dependencies in prerequisite order. Use finite graph traversal without recursion through unchecked chains.
5. Remove absent routes, including provisional children. Confirm visibility of **actual** members before counting accessible routes, then check kind. A unique remaining route must be valid in its own right. Only then charge the resolved identities. Recheck the selected signature with the complete expanded declaration. If invalid, no provisional member, binding or proof can survive.

**Two routes named `Topic::Pending`.** In a separate file declare `namespace Topic` and `pub attrs Pending(stop: Bool) = [terminal: stop]`. In B of the [two-file example](#two-file-example), keep the standard message import, payload type and local consent. Substitute the following generator for `OrderCreated`.

```faro
[...Topic::Pending(stop: true), relaxed_by: [broker_durable]]
@message Topic {
  payload: OrderCreatedEvent
}
```

The path might name the absolute set or the local generator's conditional obligation. Reject both `true` and `false`. Binding that spread would depend on the very `terminal` value it supplies. `use Topic::Pending as choose` with `...choose(stop: true)` has the same dependency at the import path. Instead write `import Topic as Policies` and `...Policies::Pending(stop: true)`, removing the ambiguous import. The namespace import starts at the absolute namespace. With this independent route either Boolean works. The value determines whether the local obligation exists.

Now set `terminal` on `Topic` directly and move the original spread to a second message `Other` with its own consent. This lookup is independent of the shape it controls. If `Topic` is terminal, only the set exists at that spelling and the spread works. Otherwise it is ambiguous even though only one candidate is callable. The same outcomes hold for the item alias. Without the absolute set, an ordinary reference requiring the obligation succeeds only in the nonterminal case. For an indirect cycle add a namespace `Other` exporting the same set signature and make `Topic` take `...Other::Pending(stop: true)` while `Other` takes `...Topic::Pending(stop: true)`. Reject the two-generator dependency before expansion.

As a visibility control, move the lookup to a file that cannot access the competing generator in `App`, using the [coincident path](#distinct-owners-with-the-same-displayed-path) with `pub attrs Pending = [rank: 1]` in `App::Topic` instead of the authored obligation. With an internal `App` generator, `[...App::Topic::Pending] lock gate` binds the set regardless of terminal status. The lookup makes no early demand on the hidden selector. Export the generator and only terminal mode permits the spread.

For the duplicate control, supply `terminal` twice to `Topic`, once through a set. With a lookup of `Topic::Pending`, the duplicate prevents early membership selection and fails before charging work. Without any lookup requiring that decision, run the usual budget checks first. A duplicate `max_attempts` always follows those checks. All three are errors, never grounds for choosing one producer.

### Order of validation and expansion

The shipping [pipeline](../../crates/faro_engine/src/check/mod.rs#L126) expands libraries before E0. [Message extraction](../../crates/faro_engine/src/expand/macros_bus.rs#L31) reads invocation arguments and [retry extraction](../../crates/faro_engine/src/check/e3/model/pred.rs#L698) can silently change a value. The following order governs v0.3. It defines observable results independently of caching or internal pass structure.

1. **Check the source graph.** Parse and [collect names](#collecting-names), resolve set and library identities, and check every definition, including unused private sets. Validate formal types, defaults, spread signatures, parentheses, supplied literals, forwarding kinds, authorization and visibility. Check fixed fields against the union of permitted shareable signatures. Reject a key or literal valid nowhere, such as `max_atempts` or `max_attempts: 0`. A fixed `max_attempts: 17` is valid for retry. Check each field independently at this stage, without inferring the eventual target from its neighbors. Classify [contextual roots](#declaration-caller-and-target) before resource lookup. Check ordinary references in their defining scope. Reserve generator owners and defer accessible shape-dependent bindings to the conditional-member check.
2. **Check set cycles, conditional members and budgets** in that order. Resolve [conditional routes](#conditional-generated-members) and apply the [limits](#cycles-and-expansion-limits) before materializing any expanded list. Only a valid graph advances.
3. **Expand settings.** Validate each definition symbolically with distinct formal placeholders. Bind nested calls even inside a symbolic root. Check every concrete argument against its formal range. Recheck **each concrete output** after substitution against the union of shareable domains for that field, even in an unused definition. For a placeholder check the scalar kind now and defer value checks until a call supplies a number or Boolean. A definition root does not call itself with its defaults. At a receiving declaration bind concrete values at every call. Visit settings in source order. Replace a spread in place with its recursively expanded body in order, preserving each origin. A nested call's arguments are bound before its body. Reject duplicate keys, including flags and lists, across the complete receiving list. Perform this check on symbolic definitions too. No field overrides another. A parameterized default is an ordinary supplied field if its formal contributes a setting.
4. **Validate the receiving declaration.** Apply its exact field domains, required companions, local opt-ins, argument and body signatures. Include contextual types and projections. A set has no independent target. Destination-specific checks apply at every use. Do not evaluate unused definitions as if every combination of parameter values had been supplied. Select generator shape from the effective settings, using its declared omission defaults for missing inputs. Check the resulting member identities together across files for agreement with every early lookup, including those in unused sets. For example, defer external-resource matching if a decorator supplies `external`. A provisional child cannot survive removal from the final signature.
5. **Lower standard hooks.** Use the checked inputs once. Each generator produces its own children with [hygienic references](#distinct-owners-with-the-same-displayed-path). Decorators contribute fields to their receiving port in written order. Machine and property patterns consume their defined operands. Check each resulting target, including collisions, repeated lock effects, direct consent against final effect identities, outcome consistency, visibility and ownership of the affected declaration. Retain the origin of any generated contribution. Do not run spread lookup on generated data.
6. **Complete the model.** Apply implicit destination defaults only to still-absent fields. Retain the distinction between absent, explicitly supplied and generated values even when equal. Resolve [inheritance and exclusions](#contributions-and-activation) after all port contributions are known. For speculative comparisons apply [activation overrides](#lifting-an-assumption) to the validated model. Check eligibility for each optimistic behavior in its execution context before static requirements or exploration rely on it. Run the independent graph and remaining semantic checks. Unsupported verification of a valid result stays `UNKNOWN(reason)`.

These dependencies apply even to forward references. For example, on B's message add `attrs ends(final_stop: Bool = false) = [terminal: final_stop]` as a separate declaration and spread `...ends()` beside `...events()`. This explicitly selects the same nonterminal shape as omission. Change it to `...ends(final_stop: true)`. Preserve `OrderCreated::Payload` and reject references to the now absent `OrderCreated::Pending`, `OrderCreated::NoSilentDrop`, `nack` and `dead_letter`. A retained `dlq` or `dead_letter_failure` conflicts with terminal mode. Neither variant supplies consent, and dropping the pending check cannot establish delivery.

### Collisions and ordered values

A duplicate is a second producer of a field **on the same receiving target**. Compare by field identity, regardless of spelling of the spread, its path through helpers, source of the value or equality of the results. Keep the two origin chains. A declaration's bracket, a flow's concurrency block and each retry clause are distinct targets.

```faro
attrs base = [max_attempts: 3]
attrs left = [...base]
attrs right = [...base]
attrs diamond = [...left, ...right]
```

`diamond` is acyclic. Its two paths `diamond → left → base` and `diamond → right → base` each contribute `max_attempts: 3`. Reject the second occurrence even if `diamond` is never used. Similarly `[...left, max_attempts: 3]` and `[...left, ...left]` fail. A cache hit for `base` cannot remove one occurrence.

- `@tx_rw(db.t, lock: gate)` contributes `reads: [db.t]`, `writes: [db.t]`, `acquires: [gate]`, `releases: [gate]` and `atomic: db_txn(db)`. A prefix `[reads: [db.u]]`, a spread supplying the same atomic setting or another `@tx_ro(db.t)` conflicts. Reject a redundant `compensation` beside `@reconcile_outbox`. The [v0.2 append, replace and flag helpers](../../crates/faro_engine/src/expand/patterns.rs#L312) cannot define collision behavior here.
- A library consuming a field it was given makes no second copy on the same target. In [the lease pattern](#machine-patterns-and-properties), `absent` also produces [an initial state](../../crates/faro_engine/src/expand/port_attrs.rs#L130). Reject a separately supplied `initial` even when identical. The port decorator's [reference to an existing environment outcome](#port-decorators) preserves that outcome and its modifiers. It cannot authorize duplicate channel declarations or contradict an explicitly empty channel.
- Preserve order and multiplicity **inside** one list, subject to that field's own validation. `attrs pair = [acquires: [first, second]]` on a port adds the same ordered pair as the inline list. Reversing it changes [lock-order analysis](../../crates/faro_engine/src/check/e1_graph.rs#L369). Reject a repeated lock within either effect list or overlap with the implicit atomic pair. A second `acquires` list conflicts even if disjoint. Reversing `idempotent_by: [order_id, request_id]` without changing the directly pinned `keys` tuple invalidates suppression consent. For premise lists retain occurrences and provenance even when activation uses set membership.

### Cycles and expansion limits

These are inclusive language limits for named-set expansion. They bound the amount of substitution before library lowering. They are separate from parser input size, downstream proof budgets and performance measurements.

**Graph and cycle witnesses.** A vertex is a set declaration identified by its fully qualified name. Each spread in its body contributes one directed edge, including repeated calls via aliases. Record the spread's ordinal in the body and its source site. Parameter values do not create or remove edges. Include unused definitions. In each strongly connected component with multiple vertices or a self-edge, start at the lexicographically smallest fully qualified name by UTF-8 bytes. Report a shortest nonempty cycle **through that member**. Break equal-length ties by the lexicographic sequence of (resolved destination name, body ordinal) pairs. Retain all edge locations and the repeated starting declaration, subject to [viewer restrictions](#routes-to-one-declaration). Report one witness per cyclic component, sorted by starting name. Detect cycles without enumerating all paths or relying on the call stack.

- `attrs looped = [...looped]` gives `looped → looped`.
- In one namespace let `attrs a = [...c, ...b]`, `attrs b = [...a]` and `attrs c = [...a]`. Both cycles through `a` have length two. Select `a → b → a` by destination, even though `...c` comes first. A self-edge on `c` would not change the required start. The same rule applies across files joined by `use`. A namespace import cycle remains an independent [E1 error](#collecting-names).

**Roots and costs.** Check every set definition once as a symbolic root, even if never spread. Also check each authored declaration bracket, concurrency block and individual retry clause as a concrete root. Count a set's right-hand side only as its definition root. A concrete root counts the sum of its direct spreads, including each repeated occurrence. Its own inline items cost zero. A concrete list without spreads has zero depth and zero work. A leaf **definition** still incurs its own cost. Generated declarations, default model settings and ordinary library arguments are outside this expansion budget. Count logical occurrences regardless of caching.

| Quantity | Inclusive limit | Definition |
|---|---|---|
| Depth | 32 | Count simultaneous set instances. A leaf has depth 1. Add 1 to the maximum child depth at a parent. A concrete root takes the maximum of its spread depths without adding 1. |
| Work per root | 4,096 | A set instance costs 1 for entry, 1 per formal in declaration order, then the sum of its body items in order. A spread costs its callee's entire work. |
| Catalog work | 1,000,000 | Sum all symbolic and concrete root costs across the catalog, including separate sites using the same set or the same bindings. |

Charge a non-spread item for its key or flag, then for its value if present. Walk values in written order, containers before contents.

- Each Boolean, signed 128-bit integer or formal occurrence costs 1, independent of digit separators, sign or omitted versus explicit actual. Scalar actuals, forwarding and defaults are covered by the callee's formal charges. A use of the bound value in the output is a separate occurrence. Apply the same signed width to fixed integer settings in sets.
- Each other atom costs at least 1, plus 1 per additional started block of 64 UTF-8 bytes. Count a key, flag, named argument label, keyword value, tag contents without quotes, or a complete path as one such atom apiece. For an ordinary reference count the UTF-8 bytes of its resolved absolute spelling, including `::` and `.` separators, independent of alias spelling. Charge a generated member only after its membership check, using its absolute owner and member suffix. Equal charges do not merge identities. Count contextual paths and external labels as written without trivia. A 65-byte input name costs 2. A long name or tag in a repeated body pays its cost every time.
- Each list and each call costs 1 for the container, plus its contents. A call also pays for its callee atom. Thus `atomic: lock(gate)` costs 4 if all atoms fit one block. `idempotent_by: [a, b]` also costs 4. No other value structures are legal in shareable v0.3 settings. Charge no extra units for commas, grouping punctuation, comments, qualification of the spread itself or origin pointers. Retain source text at its origin, including long literals and aliases. Do not copy raw tokens into every expansion.

**Preflight and failure.** Source-graph errors in step 1 precede set cycles. Next settle conditional routes, including required early selector checks and shape dependency cycles. Then check depth, per-root work, catalog work and finally ordinary expansion-dependent errors, in that order. For example, an unknown formal name on a recursive call fails binding first. A well-formed recursive call is a cycle even if its value changes. An acyclic diamond exceeding a limit fails that limit before its ordinary expanded duplicate. The only early expanded-duplicate check is for a selector whose unique value is needed to bind a conditional route. Never rely on an early duplicate to bound expansion.

Use child-before-parent summaries on the acyclic graph. Compute with checked arithmetic, saturating depth at 33, root work at 4,097 and the catalog sum at 1,000,001. No wraparound, recursive descent through an unchecked chain or materialization before these checks is permitted. Sort roots by namespace then owning top-level declaration name in UTF-8 byte order, then by settings-site ordinal within that declaration in source order. The definition root occupies its set's only site. This order ignores comments, file traversal, alias spelling and cache state.

For the first failing limit, select the first offending root in that order. For depth, identify the first depth-first, left-to-right entry at level 33. For work, use the order above to locate unit 4,097 in that root or unit 1,000,001 in the concatenated catalog. Subtract preceding summary sizes to find the crossing without expanding skipped subtrees. Report the exceeded limit, root and chain to the offending entry, formal or item, retaining the specific occurrence for repeated siblings. Filter restricted origins. Any failure invalidates the catalog for verification. Keep diagnostics and recovery information, never a partial expansion, a truncated success, a fallback value or a proof based on the prefix.

**Hand checks.** Each case is independent.

| Case | Expected accounting |
|---|---|
| Original two files | `standard_database` and `ordered_events` each cost 5. `reliable_events` costs `1 + 1 + 5 + 2 + 2 = 11`. Definitions cost 21 and uses 16, totaling 37. The alias, direct consent and default versus explicit argument do not change those counts. |
| Forwarding variant | `retry_budget` costs 4. `reliable_events` costs `1 + 1 + 5 + 2 + 4 = 13`. Before adding any retry site, definitions cost 27 and uses 18, totaling 45. |
| Depth boundary | Start with `attrs p1 = [pure]`. Each successive set spreads its immediate predecessor once. `p32` has depth 32 and work 33. `p33` fails at the entry to `p1` on that chain, even if unused. |
| Repeated acyclic work | Start with `attrs w0 = [pure]`. Each next definition spreads its predecessor twice. Work is `2` then `1 + 2 × previous`. `w10` costs 3,071, `w11` costs 6,143 at depth 12. With both present, the root limit fails in `w11`'s second branch. Stopping at `w10` instead exposes the duplicate `pure`. |
| Work boundary | One set with `idempotent_by: [a1, …, a4093]` using 4,093 distinct short input names costs `1 + 1 + 1 + 4093 = 4096`. Appending `a4094` fails on that final atom. A concrete use also needs matching inputs. |
| Catalog boundary | Define that 4,096-unit set and spread it once on each of 243 distinct ports with matching inputs. Add an unused set with 573 such names costing 576 units. This gives `244 × 4096 + 576 = 1,000,000`. Make the unused definition sort last and add one name to it. Its last atom is the first excess catalog unit. |

## Field audit

### How to read and test a row

Include the [three new direct fields](#consent-for-a-specific-effect) in this audit. The target owns the field. Its **v0.3** column gives the role, allowed shape, omitted default and a concrete inline case. Its **v0.2** column names the validation and consumption path within the linked evidence for that table. The final column is the **required v0.3 observation**. Where no change is indicated retain the stated model effect. These requirements bind the proposed language, including differences from observed behavior.

- **C** configures the model or a static constraint. **A** records consent, a condition on an assumption or an exclusion. **R** requests a checked property. **M** is metadata. **I** supplies an invocation operand. **B** supplies structure. A conditional configuration such as isolation has a C choice of behavior and a separate A gate on the optimistic branch. Only the declaration containing that setting may supply the gate.
- **Required** means no default. An optional operand or list marked **absent** adds nothing. Flags default to absent and take no value. Integer bounds are inclusive. For every integer setting, direct, fixed in a set or supplied by a parameter, apply the [signed 128-bit domain](#scalar-parameters) first and then any narrower field constraint. **Positive** means at least 1, **natural** at least 0. A proof cap is distinct from a language range. Valid requests beyond a supported proof cap yield `UNKNOWN(reason)` for the affected claims. Reject invalid values, unknown keys, wrong targets, malformed lists, inaccessible or wrong-kind references and unsupported spellings as input errors before proof. A type-correct integer may still violate a destination constraint.
- **Paired cases for every shareable row.** Take the inline item in that row as `K`. Run it at its target, then declare `attrs probe = [K]` in the same file and replace exactly that item with `...probe`. Keep required companions, other fields and declaration bodies fixed. Apply the last column to **both** variants. For instance `[rank: 2] lock gate` and `attrs probe = [rank: 2]` with `[...probe] lock gate` must give the same order diagnostic when nested under rank 3. For `retry` and `concurrency` substitute in their own delimiters. A moved operand tests its new bracket position. Repeat invalid value cases through the same substitution. A second copy of the key through a spread fails even for identical values.
- **Direct** marks non-shareable fields. All A entries, including nested gates, are direct. For a gated row pair the pessimistic bare value and its spread, then test the optimistic form locally and reject it through `probe`. Ordinary I, B and documentation entries cannot be supplied by a set. A property call can test the same inline versus shared `check` setting without spreading into the call. For a retired entry the v0.2 example itself is the rejection case.
- Each case is an independent substitution. Use visible fixtures of the stated kinds, for example `db.t` with `id: Uuid` and `status: Enum['Open', 'Done']`, ports on component `c`, `gate` a lock, `O` and `P` obligations, `safe` an invariant, `peer` a flow, `r` and `s` declared relaxations. Each use of `r` represents the specific premise being tested. Assume the corresponding explicit `use` for short standard hooks in all isolated fragments. Do not equate unrelated premises by spelling. The generator cases extend the two-file example, with explicit consent retained and a matching payload.

**Integer boundary control.** Use `instances` on a machine and `max_actors` in concurrency. For each, compare the same literal inline, fixed in a set and supplied as `n: Int`. Both 3 and `170141183460469231731687303715884105727` (the maximum) are valid positive integers. Both exceed the current proof cap of 2. Report `UNKNOWN(reason)` for dependent claims and keep the requested number visible. `170141183460469231731687303715884105728` is the first positive overflow. Reject it in all three forms before proof. Zero fits the representation but violates both field domains. Never clamp or narrow before validation.

**Common v0.2 parsing and validation.** [Attribute parsing](../../crates/faro_syntax/src/syntax/expr.rs#L311) accepts positional values, simple and projected keys, lists, records, ranges, wildcards, calls and `...FieldPath` through a shared representation. [Prefix parsing](../../crates/faro_syntax/src/syntax/parser/mod.rs#L274) even accepts `[]`. [Expansion](../../crates/faro_engine/src/expand/file.rs#L99) walks selected constructs and passes ordinary attributes onward. There is no uniform target schema. [Lookup](../../crates/faro_engine/src/expand/patterns.rs#L167) commonly takes the first matching simple key, accepts a scalar path or filters a list to paths. [Extraction](../../crates/faro_engine/src/check/e3/model/helpers.rs#L339) often falls back to the omitted value for the wrong shape. Do not infer validation from formatting, a ledger entry, a changed digest or the absence of a witness.

**Common v0.3 validation.** Syntax recognizes forms generically. The engine validates complete effective fields at the receiving declaration, resolves each reference in its proper scope, validates invocation signatures and checks the resulting generated targets. No silent defaults for explicit errors. Preserve ordered operands, target and origin through output. Report actual assumptions and bounds. Unsupported proof semantics must never turn a valid requirement into a filter on reachable behavior. Preserve independent `VIOLATED` witnesses and scoped results alongside unknown claims.

### Generators

In v0.2 [message and webhook signatures](../../crates/faro_engine/src/expand/mod.rs#L108) and [validation](../../crates/faro_engine/src/expand/macro_validate.rs#L20) operate on `mac.args`, rejecting positional, duplicate, unknown and malformed entries. `FieldRef` checks shape and recursively checks inline records only while the current type is a record. `SymbolRef` alone checks a path shape. [Generation](../../crates/faro_engine/src/expand/file.rs#L417) rebuilds the component with empty brackets. A prefix parsed today does not configure these generators. In v0.3 every header field below lives in the prefix and only `payload` lives in the body. Preserve declaration visibility on generated interfaces and require every supplied payload projection to resolve fully, including through aliases.

[Bus extraction and lifecycle](../../crates/faro_engine/src/expand/macros_bus.rs#L31), [bus ports](../../crates/faro_engine/src/expand/macros_bus.rs#L267), [webhook extraction and lifecycle](../../crates/faro_engine/src/expand/macros.rs#L108), [webhook ports](../../crates/faro_engine/src/expand/macros.rs#L249), [assumption validation](../../crates/faro_engine/src/check/e0_resolve/relaxations.rs#L313) and [macro tests](../../crates/faro_engine/tests/v02_expand_e0_e1.rs#L526) support these rows. For both generators `per` accepts `global` or a payload field path. The default is `global`. A shared key specifies grouping, without asserting that independently declared resources coincide.

| Target and field | v0.3 role, inline case and domain | v0.2 validation → effect | v0.3 observation or contrast |
|---|---|---|---|
| `@message.delivery` | R `delivery: at_least_once` or `at_most_once`, absent means no delivery claim | Keyword validated, absent from bus config and E3 | Count dispatches as below. Loss and duplicate cases distinguish the two. Unsupported in v0.3. |
| `@message.ordering` | R `ordering: partition_fifo` or `unordered` (default, no order claim) | Keyword validated then discarded | Reversed first dispatch within one partition violates FIFO if modeled. Generic FIFO claim unknown. Reject `per_key_fifo`. |
| `@message.max_attempts` | C `max_attempts: 3`, Int 1–16, default 1 | Range checked, counter `0..N`, consume guard and increment, nack threshold | At attempt 2 nack requeues for 3, at 3 it yields `'MaxRetriesExhausted'`. Test source redelivery separately below. |
| `@message.dlq` | C `dlq: DeadLetters`, visible destination message, absent | Path shape only. Nonterminal `dead_letter` uses fixed `message_dlq` regardless of target | Resolve destination and show route. Unknown destination is invalid. Routing or durable handoff claims remain unknown without modeled transfer. |
| `@message.per` | C `per: payload.order_id` | Rewritten to `Name::Payload.order_id` on Lifecycle, then E0 path check | Show grouping key. Missing field fails. It supplies neither a broker partition nor a key-aware scheduler. |
| `@message.terminal` | C `terminal: true`, Bool default false | True omits `Pending`, `NoSilentDrop`, `nack` and `dead_letter`, retains publish, consume and ack | Compare member sets. Reject a DLQ on a terminal declaration. No pending check implies no delivery result. |
| `@message.relaxed_by` | A direct `relaxed_by: [broker_durable]`, required nonempty list of named relaxations | Validator accepts a single path too. Copied to generated ports, subset checked, E0 validates resolved kind and visibility | Missing, empty, scalar, hidden or unknown reference fails. Changing the list changes declared dependencies, never proves persistence. |
| `@message.payload` | B `payload: OrderCreatedEvent`, TypeExpr, default `void` | Optional typed member becomes `Name::Payload` used by publish and consume | Check the generated signatures. Omission with a payload projection fails. Reject assignment form. |
| `@webhook.signature` | C `signature: hmac_sha256`, `ed25519` or `none`, required | Non-`none` adds `'InvalidSignature'` to `verify_signature`. Both algorithms map to one boolean | Distinguish algorithm in effective settings, preserve rejection branch. No cryptographic proof. With `none` and no window, no verifier port. |
| `@webhook.replay_window_ms` | C `replay_window_ms: 300_000`, Int 1–86,400,000, absent | Only presence adds verifier and `'ReplayWindowExpired'` | 1 and 300,000 have distinct settings but the same abstract error. Timed claims unknown. Reject 0 or 86,400,001. |
| `@webhook.dedup_key` | C `dedup_key: payload.delivery_id`, payload field path, absent | Inline shape check, no key in config, no generated dedup or later named-field check via this key | Resolve the named payload too. Reject missing field. Expose configured identity, allow duplicate schedules, no automatic deduplication proof. |
| `@webhook.per` | C `per: payload.order_id` | Same rewrite and E0 check as bus. Lifecycle has two instances and receive attempt bound 2 | Change to `global` and inspect effective grouping. A key-dependent claim needs actual key support. |
| `@webhook.relaxed_by` | A direct `relaxed_by: [clock_ok]`, required nonempty list of named relaxations | Same single-path loophole, generated-port propagation and checks as bus | Missing, empty, scalar, hidden or unresolved consent fails. No assumption establishes the signature check. |
| `@webhook.payload` | B `payload: Settlement`, TypeExpr required | Type field validated and aliased into receive and verifier signatures | Reject missing, repeated or assigned payload. Change its field type and inspect both signatures when verification is enabled. |

**Nonterminal lowering.** Both forms of `OrderCreated` in B are valid without a named DLQ. Generate `OrderCreated::Payload`, async `OrderCreated::Pending`, `OrderCreated::NoSilentDrop` and the component with two `Lifecycle` instances initially `Idle`, attempt counter `0..5` and ports `publish`, `consume`, `ack`, `nack` and `dead_letter`. Preserve the successful compensation path that discharges `Pending` if active. The [v0.2 generated port](../../crates/faro_engine/src/expand/macros_bus.rs#L354) has no parameters, targets `message_dlq` and has an empty environment error list. In v0.3 that generated omission represents missing failure behavior. It makes no infallibility claim on the author's behalf. `broker_durable` covers acknowledged publishes only. A proof that depends on successful dead-lettering or discharge on this path must return `UNKNOWN(reason)` while failure is unmodeled. Preserve independent violations.

Add `dlq: DeadLetters` with a visible destination. This identifies the requested route. Without explicit, active consumer consent applicable to this operation and failure, retain failure possibilities and the same unknown result where unsupported. With such consent, disclose the premise and exclude only the covered failure. The route and durable handoff still require separate evidence. A copied list, a destination's own opt-in or prose cannot establish applicability. Apply the [effect-specific gate](#consent-for-a-specific-effect) only to the named operation. Do not invent an error tag. During migration review [ACME's worker](../../examples/acme-platform/.faro/app/pipeline/workers.faro#L233), which passes `msg` and `reason` to this zero-parameter interface and proceeds to `'FrameDeadLettered'` without a catch. Flag the call mismatch and the missing failure behavior. Do not silently drop arguments or infer successful transfer.

For a webhook control, replace B's message use, relaxation, record and generator with the following entries, retaining its namespace and datastore. The record permits both independent projection tests.

```faro
use std::http::webhook

relaxations {
  clock_ok: "The receiver clock stays within the modeled skew."
}

struct Settlement {
  order_id: Uuid
  delivery_id: Uuid
}

attrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]

[
  ...signed,
  dedup_key: payload.delivery_id,
  per: payload.order_id,
  relaxed_by: [clock_ok],
]
@webhook Paid {
  payload: Settlement
}
```

Inline `signature: hmac_sha256, replay_window_ms: 300_000` in place of `...signed`. Both expose the two rejection tags. In either generator, `relaxed_by: [...local]`, a grant nested in a policy, a grant hidden in a default, `relaxed_by: [missing]` or a private cross-file relaxation fails. A visible, explicitly named public relaxation may cross namespaces. A flow's inherited assumptions cannot fill the list.

#### Which message events count

For one accepted publication (a record accepted by the transport, including an applied publish with lost response), count deliveries at dispatch to the modeled consumer, including retries, duplicate dispatches and redeliveries of that record. Do not count a failed pre-acceptance publish, acknowledgement, processing completion, or transfer to a different dead-letter destination as a dispatch. Distinct accepted publications with equal payloads remain distinct records. `at_most_once` allows zero and rejects a second dispatch. `at_least_once` requires a dispatch on every complete relevant execution. A bounded prefix with pending work cannot establish loss or eventual delivery.

For `partition_fifo` compare the first dispatches of records in the same partition against their append order. If A precedes B and both dispatch, B then A fails. A then B then redelivery of A satisfies this order but may fail `at_most_once`. A never dispatched is a separate delivery question. There is no cross-partition order. Two distinct keys may share a partition. Future `per_key_fifo` would need an application-key observation and evidence about mapping stability. Substitution by spelling is unsound.

Keep publish failure (applied or not), failover loss after acceptance, duplicate dispatch, crash after dispatch before ack, lost ack, retry exhaustion, reordering and starvation available unless excluded by separately justified model facts. Report exclusions. The generic model lacks a complete accepted-record identity, partition log, dispatch history and progress argument. Both delivery modes and positive FIFO guarantees require `UNKNOWN(reason)` for those claims in v0.3. Retain independently checked bounded counter, transition and obligation results. [`NoSilentDrop`](../../crates/faro_engine/src/expand/macros.rs#L52) checks an obligation created at consume or receive at quiescence when enforced. A publication lost before consume need never create that obligation.

### Stores, schema and static ownership

Evidence comes from [E0 transaction checks](../../crates/faro_engine/src/check/e0_resolve/flows.rs#L431), [E3 settings](../../crates/faro_engine/src/check/e3/model/contracts.rs#L442), [commit branches](../../crates/faro_engine/src/check/e3/explore/actor_tx.rs#L446), [conflict detection](../../crates/faro_engine/src/check/e3/explore/actor_tx_iso.rs#L258), [sensitivity](../../crates/faro_engine/src/query/sensitivity/sites.rs#L159) and [SQL tests](../../crates/faro_engine/tests/m3_sql_e3.rs#L842). In each conditional setting `relaxed_by: r` is a local call argument referencing a visible relaxation. For a nonempty explicit list of such references require all active. Bare optimistic values, empty gates and unknown or invisible references are invalid. An inactive resolved gate selects and reports the pessimistic alternative.

| Target and field | v0.3 role, inline case and domain | v0.2 validation → effect | v0.3 observation or contrast |
|---|---|---|---|
| Relational `isolation` | C `isolation: read_committed` default. A direct `snapshot(relaxed_by: r)`, `repeatable_read` or `serializable` with same gate | E0 detects strong words and calls. E3 accepts only recognized calls with all premises active | Use the comparison below. No unreported weakening. |
| Relational `commit_outcome` | C `commit_outcome: unknown_on_err` default. A direct `known_rollback(relaxed_by: r)` | E3 checks active gate, else pessimistic. E0 checks references | Induce commit failure. Keep applied and rolled-back outcomes unless gate active, then only rollback. Reject bare `known_rollback`. |
| KV `commit_outcome` | C `commit_outcome: unknown_on_err` default. Same A gate as relational | Same extraction feeds port outcomes. Non-relational transaction blocks are [unsupported](../../crates/faro_engine/src/check/e3/model/flows.rs#L315) | Contrast a single write under both gates. Do not infer multi-step KV transactions. |
| KV `consistency` | C `consistency: eventual` default. A direct `strong(relaxed_by: r)` | E0 checks relaxation paths, sensitivity records a non-runtime site. No E3 stale-read policy selected | Show effective choice. Strong inactive falls back to eventual. Distinguishing stale and latest reads requires `UNKNOWN(reason)` until modeled. Reject isolation on KV. |

**Isolation control.** For a relational `transaction(db)` let A read, B change the committed machine, then A write. With omission or explicit `read_committed` (also via a set), successive reads can see new committed values. No additional serialization-conflict handler is required. Bare `isolation: serializable` or a misspelling is an input error, including via a set. With direct `serializable(relaxed_by: r)` and active `r`, use a transaction-start snapshot. Divergence on a written machine, or on a read machine when A writes, can produce `'SerializationConflict'`. The generic snapshot and repeatable-read modes test write divergence only. These are bounded model definitions.

Require a transaction or enclosing catch for this conflict under effective strong isolation. Retry alone cannot handle exhaustion. A rethrow requires the entry port's environment tag. Exclude `r` in the flow and report the requested level, resolved inactive condition and effective `read_committed`. Neither E0 nor E3 may then require or synthesize the extra conflict solely from that level. All views must use the same effective setting. A changed value then restored can escape a value-divergence test. [Implicit locks](../../crates/faro_engine/src/check/e3/explore/actor_tx_iso.rs#L41) track one owner per schema, even for different keys. Neither abstraction establishes engine-specific SQL equivalence.

Schema evidence spans [collection](../../crates/faro_engine/src/check/e0_resolve/collect.rs#L186), [reference checks](../../crates/faro_engine/src/check/e0_resolve/visibility.rs#L148), [writer authorization](../../crates/faro_engine/src/check/e0_resolve/ports.rs#L220), [FK cycles](../../crates/faro_engine/src/check/e1_graph.rs#L244), [DDL](../../crates/faro_engine/src/query/packet/ddl.rs#L379) and [integer emission](../../crates/faro_engine/src/query/packet/ddl_types.rs#L383). Flags are positional. DDL effects do not simulate database enforcement.

| Target and field | v0.3 role, inline case and domain | v0.2 validation → effect | v0.3 observation or contrast |
|---|---|---|---|
| Schema `writable_by_components` | C `writable_by_components: [c]`, component list, default all components in defining file | Paths checked for kind and visibility, E0 checks writers | Another component writing `db.t` fails. An empty list authorizes nobody. |
| Column `pk` | C `pk` on a non-null key column | Collected with table `pk(…)` for key identity, column resolution and DDL | Compare `PRIMARY KEY` and nominal `Id` type. Reject an unknown column or conflicting key definitions. |
| Column `unique` | C `unique` | Enters unique sets and DDL | Inspect single-column uniqueness versus omitted flag. Reject named `unique: true`. |
| Column `auto_increment` | C `auto_increment` on an integer identity column | DDL type lowering selects identity for integer, no general E0 flag/type check | `Int(1..)` emits identity, `Uuid` fails validation. |
| FK column `deferrable` | C `deferrable` on `Fk<db.t(id)>` | E1 excludes deferred or optional edges from immediate required cycles. DDL emits deferral | Compare a required two-table cycle with and without one deferred edge. Reject on a non-FK column. |
| Table FK `deferrable` | C `deferrable` on `fk(a,b) -> db.u(a,b)` | Table FK arity and columns checked. Collected as nonoptional even if local columns are nullable. Same E1 and DDL consumers | A deferred edge leaves the immediate cycle graph. Reject mismatched arity or use on `unique(a,b)`. |
| Column `uk` | Retired `uk` | [Checkout](../../examples/acme-platform/.faro/app/commerce/checkout.faro#L41) uses it. Neither E0 nor DDL tests that flag | Reject. Review intent before replacing with `unique` because the emitted schema changes. |

### Components, locks, machines, obligations and invariants

[Visibility and machine checks](../../crates/faro_engine/src/check/e0_resolve/visibility_comp.rs#L30), [key paths](../../crates/faro_engine/src/check/e0_resolve/visibility_helpers.rs#L212), [E1 dependencies](../../crates/faro_engine/src/check/e1_graph.rs#L118) and [rank checks](../../crates/faro_engine/src/check/e1_graph.rs#L348) precede [primitive compilation](../../crates/faro_engine/src/check/e3/model/primitives.rs#L180). See also [scoped locks](../../crates/faro_engine/src/check/e3/explore/actor_locks.rs#L20), [machine backing](../../crates/faro_engine/src/check/e3/model/contracts.rs#L557), [timer inhibition](../../crates/faro_engine/src/check/e3/explore/sources.rs#L539), [invariant triggers](../../crates/faro_engine/src/check/e3/model/sources.rs#L21), [crash exit](../../crates/faro_engine/src/check/e3/explore/actor.rs#L201) and [exit and quiescence checks](../../crates/faro_engine/src/check/e3/explore/invariants.rs#L179).

**Key** below means `global` (default), a visible column or a typed record path. Only flow concurrency additionally admits `input` projections. Apply the [contextual root rule](#declaration-caller-and-target) to every `per`, including the requirement to qualify ordinary resources named `input` or `payload`. E0 validates a path, with depth limits on named traversal. No general key-equality relation follows in E3. Show the selected key, and return unknown on claims requiring unsupported key distinctions. Machine rows apply equally inside components and at top level.

| Target and field | v0.3 role, inline case and domain | v0.2 validation → effect | v0.3 observation or contrast |
|---|---|---|---|
| Component `deps` | C `deps: [c]`, component list, absent | E0 checks component paths. E1 combines declared and inferred sync edges with source exceptions | Introduce a reverse sync edge to close a cycle. Unknown target fails. |
| Component `async_deps` | C `async_deps: [topic]`, component list, absent | E0 same. E1 exempts a matching consumed topic → worker edge | Compare the cycle with and without that edge. An unrelated sync call still counts. |
| Lock `per` | C `per: db.t.id`, Key | E0 checks key. E3 ownership indexes the lock declaration | Reject `db.t.missing`. Same lock identity alone cannot establish disjoint keys. |
| Lock `rank` | C `rank: 2`, natural fitting i64, default 1 | Unreadable rank defaults to 1. E1 reports `E_LOCK_ORDER_CYCLE` for non-increasing distinct held → acquired rank too | Nest under rank 3 versus 1. Expose inversion separately from an actual graph cycle or runtime deadlock. |
| Lock `reentrant` | C `reentrant: true`, Bool default false | E3 checks owner and depth | Reacquire as same actor. False can self-deadlock, true permits nesting. Different owner still waits. |
| Machine `per` | C `per: db.t.id`, Key | E0 validates. Absent `stored_in`, E3 can infer schema backing from `per`, with a different uncertainty path | Compare schema identity to `global`. Report inferred backing and its actual commit behavior. No implicit rollback guarantee. |
| Machine `stored_in` | C `stored_in: db.t.status`, visible column, absent | E0 checks column path. E3 uses backing store and schema for transactional state | Roll back a staged update and inspect restored state. Missing column fails. |
| Machine `states` | C `states: ['Open', 'Done']`, nonempty ordered tag list, default infer | E3 inserts absent and initial first, then listed states or transition tags. At 32 or more states `state_limit` | Reverse order to change implicit initial state. Reject unknown transition tags against explicit domain, expose proof cap. |
| Machine `absent` | C `absent: 'Unseen'`, tag, absent | E3 adds a distinguished state ahead of others | Without explicit initial, observe `'Unseen'` rather than first listed tag. Reject non-tag. |
| Machine `initial` | C `initial: 'Done'`, tag, else absent state then first state | E3 adds even an unlisted initial, defaults index 0 | Start at Done. Reject explicit initial outside an explicit domain including its absent state. Report any additional exploration seeds. |
| Machine `instances` | C `instances: 2`, positive Int default 1 | E3 clamps to 1–2 and records `instance_cap` outside that range | Inspect number of slots. Zero invalid, 3 requires unknown under current cap. |
| Timer transition `unless_relaxed_by` | A direct `unless_relaxed_by: [r, s]`, relaxation list, absent | E0 walks transitions. E3 timer suppressed by **any** active listed premise, other triggers do not consume it | With only `s` active for every participant, no expiry. See [joint events](#peer-and-joint-events). Remove both and observe expiry again. Reject on a port trigger or via set. |
| Obligation `scope` | C `scope: async` or default `flow` | E3 recognizes only `async` specially. Others become actor-local | Leave open at actor exit. Flow scope leaks there, async is shared and checked at quiescence. Reject `partition`. |
| Obligation `allow_open_on_err` | C `allow_open_on_err: true`, Bool default false on flow obligations | E3 exempts all non-ok exits, including crashes, from automatic flow leak check | Only explicit logic and environment error exits are exempt. A crash or ok exit with an open flow obligation must still leak. Reject on async obligations. |
| Obligation `cleanup_via` | Retired `cleanup_via: c.undo` | [Self-model](../../examples/faro-self/.faro/faro/engine.faro#L28) uses it. No such input in E3 obligation construction | Reject. Inspect actual discharge effects before deleting it. |
| Invariant `check` | C `check: on_quiescence`, `on_flow_exit` or default `always` | E3 lowers these two special words, falls back to always. Only selected invariants checked | Make predicate briefly false then restore before exit. Always fails, final checks may hold. Leave async work after one actor exits to separate the two final triggers. Reject typo. |

### Ports

See [E0 summaries](../../crates/faro_engine/src/check/e0_resolve/collect.rs#L360), [atomic extraction](../../crates/faro_engine/src/check/e0_resolve/collect.rs#L655), [hygiene](../../crates/faro_engine/src/check/e0_resolve/ports.rs#L130), [E1](../../crates/faro_engine/src/check/e1_graph.rs), [E3 lowering](../../crates/faro_engine/src/check/e3/model/primitives_ports.rs#L57), [escalation](../../crates/faro_engine/src/check/e3/explore/invariants.rs#L485), [retry suppression](../../crates/faro_engine/src/check/e3/explore/eval_pred.rs#L77), [prior application](../../crates/faro_engine/src/check/e3/explore/actor_outcomes_env.rs#L323) and [later success](../../crates/faro_engine/src/check/e3/explore/actor_outcomes.rs#L374). For projections compare [contract rendering](../../crates/faro_engine/src/query/render/extract_contracts.rs#L275), [checklist](../../crates/faro_engine/src/query/packet/checklist.rs#L96), [slice](../../crates/faro_engine/src/query/slice/render.rs#L81), [patch](../../crates/faro_engine/src/query/patch/set_port.rs#L41) and [conformance](../../crates/faro_engine/src/conformance/eval.rs#L737).

| Target and field | v0.3 role, inline case and domain | v0.2 validation → effect | v0.3 observation or contrast |
|---|---|---|---|
| Port `pure` | C `pure` | E0 rejects conflicting resources, locks and non-none atomicity | Add `writes: [db.t]` and expect an effect conflict. This check alone does not establish implementation purity. |
| Port `nondet` | M `nondet` | Collected as a summary flag without a separate E3 choice rule | Show flag versus omission. It cannot create extra outcomes. |
| Port `reads` | C `reads: [db.t]`, schema list, absent | Summary → visible schema IDs, bare paths skipped by E3 (including generated receive markers) | Inspect transaction read set versus omission. Reject unknown user schema. Preserve internal receive semantics separately. |
| Port `writes` | C `writes: [db.t]`, schema list, absent | E0 writer check → schema locks, commit outcome, totality checks | An unauthorized writer fails. Two writers can block on the same schema. Remove the guard to probe `E_PORT_NON_TOTAL`. |
| Port `external` | C `external: [smtp]`, external resource labels, absent | E0 requires environment outcomes with a raw-attribute loophole below. E1 flags I/O in a transaction. E3 marks external | Compare transaction warning and forbidden I/O under a lock. Labels need no component declaration. |
| Port `acquires` | C `acquires: [gate]`, ordered distinct lock references, absent | E1 adds order edges, E3 resolves and deduplicates lock IDs | Hold another lock then acquire `gate`. Verify rank and blocking. Reject nonlock reference. |
| Port `releases` | C `releases: [gate]`, ordered distinct lock references, absent | Summary → E3 release list | Compare a waiting peer after release to continued ownership. Reject missing lock. |
| Port `atomic` | C `atomic: db_txn(db)`, `lock(gate)`, `single_writer(db.t)` or default `none` | Malformed calls can collapse to none. E3 derives commit behavior, paired lock operations or schema write effects respectively. E0 checks single owner | Check datastore on error, held lock or unique writer restriction. Reject missing or extra operands and lock overlap. Single writer requires exactly this component, even for read-only use. |
| Port `idempotent_by` | R `idempotent_by: [id]`, nonempty ordered input names, absent | E0 extracts words. E3 uses nonemptiness and all listed relaxations, vacuously true for none. Prior applied timeouts tracked by actor and port, without concrete key tuple | Reject unknown input. After ambiguous application compare retry with same and different key. No suppression from a shared key list alone. See below. |
| Port `env_from` | M `env_from: ['Open']`, nonempty state tag list for the external decorator, absent | Decorator copies to brackets. No E3 outcome filter reads this key | Report declared state annotations. Keep possible failures outside list. If intended to constrain environment errors, require a modeled rule or report unknown. |
| Port `relaxed_by` | A direct `relaxed_by: [r]`, relaxation list, absent | E0 validates references. E3 uses raw list for idempotence and entry inheritance | Compare active and excluded `r`. Omission does not authorize an infallible external or idempotent retry. |
| Port `without_relaxations` | A direct `without_relaxations: [r]`, relaxation list, absent | E0 effective helper subtracts, E3 entry inheritance and idempotence read raw positive list | Exclude `r` from port contributions before inheritance or gate testing. A removed condition cannot itself grant consent. |
| Port `compensation` | C `compensation` | E3 checks deterministic escalation to a marked port with ok transforms | Direct logic error to such a step triggers `E_DETERMINISTIC_ESCALATION`. Compare ordinary cleanup without transforms. |
| Port `enforces` | Retire port placement `enforces: [safe]` | v0.2 text and patch accept, E3 selects from flow only | Diagnose misplaced field. Review affected flows before assigning it there. |
| Port `effects` | Retire `effects: [pure]` and `effects: [external(smtp)]` | Rendered, conformance recognizes external, E0 port summary does not derive these effects | Review and use `pure` or `external: [smtp]`. New static conflicts or I/O diagnostics are possible. |
| Port `idempotent` | Retire `idempotent: [id]` | Render and checklist can show it, E3 only takes `idempotent_by` | Review intended retry contract, key and local consent. An output label cannot justify suppression. |

**One port and one lock.** On each final port count acquisitions and releases separately by resolved lock identity. `atomic: lock(gate)` supplies one of each. Allow at most one of each per lock, including for reentrant locks. Check before [E3 list deduplication](../../crates/faro_engine/src/check/e3/model/primitives_ports.rs#L70) or [implicit pairing](../../crates/faro_engine/src/check/e3/model/primitives_ports.rs#L125).

- Reject `[acquires: [gate, gate]]` and `[acquires: [gate], atomic: lock(gate)]`. Repeat with `releases` and with fields reversed. Use `E_ATTR_CONFLICT` at the later operand in expansion order or its applying spread, with both operands, origin chains and lock declaration related. Drop the repeated effect or use a distinct lock where intended. Two producers of the same field still fail earlier with `E_DUPLICATE_ATTR`.
- Repeat through shared fields, including `attrs take = [acquires: [gate]]` with `[...take, atomic: lock(gate)]`. For a public lock imported via two namespace aliases, `[releases: [A::gate, B::gate]]` fails when both name the same lock. Distinct identities can occur together. Preserve list order.
- Allow `[acquires: [gate], releases: [gate]]` and the pair from `@tx_rw(db.t, lock: gate)`. A separate nested call by a holder can reacquire a reentrant lock. Check the increased depth, continued peer blocking after the inner release and availability after the outer release. With reentrancy off test self-wait instead.

**Two assumption hazards.** For `idempotent_by`, require direct consumer consent, active premises and established identity of the complete key for any assumed retry suppression. Preserve repeat effects for different keys and without active consent. When key matching or the requested guarantee cannot be checked, expose the gap as unknown. Report any assumed suppression separately from evidence for the requirement. A shared key list must never activate an otherwise unrelated assumption. `relaxed_by: [...local]` may contribute to inheritance but does not individually name a premise for either of these two exceptions.

**Unrelated consent control.** Start with `[relaxed_by: [clock_ok]]` on an external port taking `id`, with a possible applied timeout. Add `attrs keyed = [idempotent_by: [id]]` and use `[...keyed, relaxed_by: [clock_ok]]`. Compare the inline `[idempotent_by: [id], relaxed_by: [clock_ok]]`. Even with `clock_ok` active and an identical key, both must retain the second write. Neither prose nor membership in a generic list binds consent to retry suppression. Only explicit, active consent bound to that operation's suppression rule **and** a proven equal key allow the assumed suppression. Use the [explicit retry gate](#consent-for-a-specific-effect). While either fact is unresolved, preserve repeats, report `UNKNOWN(reason)` for dependent unsupported claims and retain any independent witness.

For external I/O, v0.2 tests explicit `env_err: []` and nonempty **raw attributes**, which can include `relaxed_by: []` or only `without_relaxations`. For an authored external port without environment errors require explicit `env_err: []` and the direct [external failure gate](#consent-for-a-specific-effect) with its named premises. If it is valid but inactive, no infallibility may be assumed. Preserve failure paths or report unknown where no such behavior is modeled. The same proof restriction applies to generated `dead_letter`. See [nonterminal lowering](#generators) for the distinction between an authored assertion and an incomplete generated model.

### Sources, flow selection and retry

See [source references](../../crates/faro_engine/src/check/e0_resolve/visibility.rs#L286), [source validation](../../crates/faro_engine/src/check/e3/model/sources.rs#L45), [source bounds](../../crates/faro_engine/src/check/e3/model/helpers.rs#L417), [dispatch](../../crates/faro_engine/src/check/e3/explore/sources.rs#L37), [redelivery](../../crates/faro_engine/src/check/e3/explore/sources_redeliver.rs#L86), [sensitivity](../../crates/faro_engine/src/query/sensitivity/sites.rs#L226), [flow selection](../../crates/faro_engine/src/check/e3/model/mod.rs#L686), [actors](../../crates/faro_engine/src/check/e3/explore/mod.rs#L746) and [concurrency extraction](../../crates/faro_engine/src/check/e3/model/contracts.rs#L300). For the source rows use the consumer, slots and dispatch port in [settlement](../../examples/webhook-showcase/.faro/app/payments/settlement.faro#L121). No source is created merely by generating the interface.

| Target and field | v0.3 role, inline case and domain | v0.2 validation → effect | v0.3 observation or contrast |
|---|---|---|---|
| Source `invokes` | C `invokes: settlement_worker.handle_webhook`, port or flow required | E0 visibility, E1 worker edge, E3 matches flow or entry port | Compare `handle_settlement` directly. Wrong kind invalid. Multiple matching sources exceed single-source coverage. |
| Source `slots` | C `slots: Webhooks::PspSettlementWebhook.Lifecycle`, machine required | E0 visibility, E3 identifies ready and active states | Wrong machine fails binding to dispatch. State whether dispatch actually covered every slot, since the current path uses index 0. |
| Source `dispatch` | C `dispatch: Webhooks::PspSettlementWebhook.receive`, port required | E3 checks transition, guard, effects and pending obligation shape | Spawn a handler and inspect receive increment. An inaccessible port fails. Unsupported effects leave dispatch claims unknown. |
| Source `per` | C `per: Webhooks::PspSettlementWebhook::Payload.order_id`, Key | E0 path check, no key field in E3 source | Reject nonexistent projection. Grouping by order cannot alone prove ordering. |
| Source `ordering` | C `ordering: unordered` default. A direct `partition_fifo(relaxed_by: r)` | [Learn](../../learn/src/content/docs/language/assumptions-and-libraries.md#L43) and sensitivity expose a hook. E3 does not constrain dispatch | Inactive gate leaves unordered. An active assumption is reported separately, model-dependent claims unknown. Never discharge message FIFO with the assumption. |
| Source `recurring` | C `recurring: true`, Bool default false | E3 validates and changes ready budget and pending redelivery | Compare handler exit with active pending slot. A recurring source can redeliver under its guard. Reject a word in place of Bool. |
| Source `max_events` | C `max_events: 1`, positive Int default 2 | E3 supports 1–2, larger values hit `source_bound_cap`. Recurring budget also uses attempt count | Compare ready dispatch budget for 1 and 2, separately from redelivery. Zero invalid. |
| Source `max_duplicates` | C `max_duplicates: 1`, natural Int default 0 | E3 supports 0–1, larger hit source cap | With actor capacity and an active slot allow a duplicate for 1, forbid for 0. Distinguish duplicate from recurring replay. |
| Source `relaxed_by` | A direct `relaxed_by: [r]`, relaxation list, absent | E0 and sensitivity record references, no runtime source opt-out | Show premise with origin. It cannot suppress duplicates or satisfy a generator's list. |
| Source `on_error` | Reject `on_error: drop` | Suggested by [completion](../../crates/faro_engine/src/ide/completion/scan.rs#L56), no corresponding source behavior | Diagnose unknown key. Do not silently drop events. |
| Flow `enforces` | R `enforces: [safe]`, invariant list, absent | E0 checks paths. E3 compiles entry flow's listed invariants, not every peer's | Force `safe` false at its trigger, then omit it. Show the change in coverage. Automatic leak checks remain independent. |
| Flow `normative` | M `normative` | Documented optional flag, E3 selection does not read it | Preserve and expose the label. Removing it cannot disable proof or change checks. |
| Concurrency `per` | C `per: input.id`, Key or typed entry input | E0 checks full input path. E3 peer selection does not bind actors by it | Reject missing parameter. Show effective grouping and limits of key coverage. |
| Concurrency `conflicts` | C `conflicts: [peer]`, flow list, default self only | Visible references add peers, self retained | Reverse acquisition order in peer. Compare self-only and mixed coverage. No inference from mere catalog membership. |
| Concurrency `max_actors` | C `max_actors: 1`, positive Int default 2 | E3 clamps to 1–2 with `actor_cap` outside, malformed values can default | One actor cannot exercise a pair. Three valid but unsupported, zero invalid. |
| Concurrency `crash_model` | C `crash_model: crash_between_steps` default. A direct `none(relaxed_by: r)` | E3 disables crash only with active premises | Probe a post-commit crash with an open obligation. Inactive keeps crash edge. Bare `none` fails. |
| Concurrency `liveness` | C `liveness: unfair` default. A direct `fair(relaxed_by: r)` | E0 checks premise, sensitivity records, scheduler does not use this flag | Inactive remains unfair. Active fairness must be disclosed. A progress claim requiring it remains unknown. |
| Concurrency `relaxed_by` | A direct `relaxed_by: [...local, Other::s]`, relaxation list, default inheritance | E3 explicit list replaces local and target-port union | Compare omission to `[]`, which contributes nothing. Reject `...Other::all`. |
| Concurrency `without_relaxations` | A direct `without_relaxations: [r]`, relaxation list, absent | E3 subtracts from inherited or explicit set. Unresolved exclusions can clear active set | Show `r` excluded, keep other premises. Unknown reference is invalid. |

**Assumption scope.** In port, source and concurrency relaxation lists and timer inhibition lists, `...local` refers to the declaration's namespace, including the lease timer's owning machine. A file with only `r` importing a public `Other::s` gets `r` from `...local`, never `s` unless supplied separately. A target port's local contribution uses its own namespace. Flow omission inherits local declarations plus effective target-port contributions, then applies flow exclusions. A local declaration also contributed independently by the flow remains unless excluded there. Preserve the difference between contribution and activation at a particular hook. See [E0 wiring](../../crates/faro_engine/src/check/e0_resolve/relaxations.rs#L25) and [E3 expansion](../../crates/faro_engine/src/check/e3/model/contracts.rs#L266).

**Mixed-flow control.** Put flows A and B in the same namespace as `r`. Each runs a transaction on the same relational store with direct `isolation: serializable(relaxed_by: r)`. A specifies `concurrency { conflicts: [B], max_actors: 2, relaxed_by: [r] }`. B specifies `concurrency { conflicts: [A], max_actors: 2, without_relaxations: [r] }`. Run both entry selections. In v0.2 [E3 resolves the entry's active set before collecting primitives and compiling peers](../../crates/faro_engine/src/check/e3/model/mod.rs#L659), then [selects crash behavior from the entry](../../crates/faro_engine/src/check/e3/model/mod.rs#L731). Entering A can grant both transactions strong isolation. Entering B can weaken both. E0 sees the strong spelling in either case.

In v0.3, for both A with peer B and B with peer A, show each flow's active and excluded premises. A alone gets strong isolation and requires conflict handling. B retains `read_committed` and needs no handler solely from this setting. Never borrow an entry's consent to suppress a peer's outcomes, including crashes. If the combination cannot be modeled, retain pessimistic possibilities and A's possible conflict, report `UNKNOWN(reason)` for affected claims and preserve independent violations.

**Ready budget control.** For the generated webhook counter (initial 0, upper bound 2), the [ready dispatch test](../../crates/faro_engine/src/check/e3/explore/sources.rs#L53) requires `events_spawned` below `max_events × 2 + 1` when recurring. For `max_events` 1 and 2, the exclusive thresholds are 3 and 5 respectively, versus 1 and 2 without recurrence. These thresholds describe one guard. Actual reachable counts also depend on slot state, guards, actor capacity and earlier outcomes. Account for duplicates and redelivery separately.

**Retry** uses [one extractor](../../crates/faro_engine/src/check/e3/model/pred.rs#L698), [block and step lowering](../../crates/faro_engine/src/check/e3/model/flows.rs#L421), [environment edges](../../crates/faro_engine/src/check/e3/explore/actor_outcomes_env.rs#L162) and [transaction retry](../../crates/faro_engine/src/check/e3/explore/actor_tx.rs#L538). These are configuration items of the immediately preceding retry action. `on` is a required nonempty list of applicable environment tags. Each `max_attempts` is an Int 1–255, default 2 with retry and 1 without a retry policy. Attempts include the initial execution. Current extraction takes literal tags and ignores other elements. [Catch validation](../../crates/faro_engine/src/check/e0_resolve/flows.rs#L355) does not by itself validate retry.

| Target and field | v0.3 inline case | v0.2 effect | v0.3 observation or contrast |
|---|---|---|---|
| Step retry `on` | C `on: ['Busy']` | Matching environment outcome retries the step | `'Busy'` retries, unrelated errors take their handlers. Reject logic-only tags. |
| Step retry `max_attempts` | C `max_attempts: 3` | Per-step counter | Third failure exhausts. Inner DB step retry in a transaction remains [unsupported](../../crates/faro_engine/tests/m3_sql_e3.rs#L529). |
| Transaction retry `on` | C `on: ['SerializationConflict']` | Separate transaction retry set | Under effective strong isolation retry conflict after rollback. Missing catch still fails. |
| Transaction retry `max_attempts` | C `max_attempts: 2` | Separate transaction counter | Second failure leaves the block through error routing, without a third traversal. |
| Lock block retry `on` | C `on: ['Busy']` | Outside transactions nearest block supplies defaults to steps lacking own policy | A matching inner step retries. An explicit step policy takes precedence. Do not replay earlier lock-block steps. |
| Lock block retry `max_attempts` | C `max_attempts: 3` | Bound inherited per applicable step, not a block counter | Compare two consecutive steps, each with its own attempt budget. Expose unsupported lock/transaction nesting where inheritance would be lost. |

For every N below compare inline `max_attempts: N` with `...budget(n: N)` from `attrs budget(n: Int = 3) = [max_attempts: n]`. Use the same message consent or `on: ['Busy']` and a matching error handler for step, lock and transaction. A defaulted call `...budget()` contributes **3** to both destinations. Omitting the field instead selects the destination default.

| N | v0.2 message | v0.2 retry | Required v0.3 message, direct and composed | Required v0.3 retry, direct and composed |
|---|---|---|---|---|
| omitted | 1 | 2 with retry | 1 | 2 with retry |
| 0 | invalid | clamped to 1 | invalid | invalid |
| 1 | 1 | 1 | 1 | 1 |
| 16 | 16 | 16 | 16 | 16 |
| 17 | invalid | 17 | invalid | 17 |
| 255 | invalid | 255 | invalid | 255 |
| 256 | invalid | falls back to 2 | invalid | invalid |

For a nonterminal message, compare ordinary consume and nack at the bound. For transient failure when the ordinary guard fails, the [redelivery check](../../crates/faro_engine/src/check/e3/explore/sources.rs#L100) can decrement the counter by one, floored at its initial value, in a cloned ready state for guard and precondition evaluation. The [successor](../../crates/faro_engine/src/check/e3/explore/sources_redeliver.rs#L143) starts from the original state. Ordinary budgeted redelivery increments the attempt counter. A replay allowed only by the transient path leaves it unchanged. A lifecycle counter bound alone cannot certify a bound on total physical dispatches. Distinguish counted attempts and extra dispatches in evidence.

### Port decorators

The [decorator dispatcher](../../crates/faro_engine/src/expand/port_attrs.rs#L140) reads v0.2 call arguments, using [mutation helpers](../../crates/faro_engine/src/expand/patterns.rs#L251) to add absent environment tags, append list members, set flags or overwrite named attributes. Unreadable optional operands can disappear. In v0.3 use exact signatures. Keep resource and outcome operands needed to build the declaration in calls. Put configuration and claims on the port. Validate the generated effects against the [port rules](#ports), including collisions with fields already supplied directly or by a set. No blanket merge or last-write-wins. A decorator's `env_err` names a channel tag. If the body already defines that same environment tag, bind to that outcome and preserve its modifiers. Do not generate a second outcome. A logic tag cannot substitute.

| Target and v0.2 field | v0.3 role, location and inline case | v0.2 validation → effect | v0.3 observation or contrast |
|---|---|---|---|
| `@tx_ro` first positional | I `db.t`, required schema | Requires path, adds reads, derives `db_txn` if schema lookup succeeds | Inspect read and transaction target, no writes. Reject unknown schema. |
| `@tx_ro.env_err` | I `env_err: 'Down'`, optional tag | Adds environment outcome when recognizable | Omit for no added error. Unhandled new tag fails. Reject `lock` on read-only decorator. |
| `@tx_rw` first positional | I `db.t`, required schema | As read-only plus writes | Compare unauthorized writer and implicit lock with `@tx_ro`. |
| `@tx_rw.lock` | I `lock: gate`, optional lock | Appends acquires and releases | Compare inferred pair with no explicit lock. Reject wrong kind. |
| `@tx_rw.env_err` | I `env_err: 'Down'`, optional tag | Adds environment outcome | Probe ambiguous write failure versus no added failure. Reject non-tag. |
| `@idempotent_external.psp` | I `psp: payment_psp`, required external label | Path adds external effect. No required check at extraction | Check external resource and generated `atomic: none`. Missing label fails. |
| `@idempotent_external.writes` | I `writes: db.t`, required schema | Path appended to writes when present | Check writer authorization. A non-schema fails. |
| `@idempotent_external.env_err` | I `env_err: 'Timeout'`, required tag | Adds tag if readable, can reuse body declaration | Compare retry and missing handler. Reject logic-channel collision. |
| `@idempotent_external.env_from` | M port `env_from: ['Open']`, optional state list | Copied without validation, no E3 guard | Compare effective annotation with omission. Reject old argument placement. |
| `@idempotent_external.idem_key` | R port `idempotent_by: [id]`, required nonempty input list | Replaces key list used by E3 | Apply same-key and different-key timeout case. Reject missing key, old placement or nonexistent parameter. |
| `@idempotent_external.relaxed_by` | A direct port `relaxed_by: [r]`, nonempty named list for assumed suppression | Appended to existing list, no independent required check | Compare active and inactive with a matching direct `retry_effect`. A list alone permits no suppression. Reject grant in call or set. |
| `@reconcile_outbox.table` | I `table: db.t`, required schema | Requires path, adds writes and inferred transaction, marks compensation | Expect compensation and store writes. Reject missing table. |
| `@reconcile_outbox.lock` | I `lock: gate`, optional lock | Appends paired lock effects | Compare lock contention with omission. Unknown lock fails. |
| `@reconcile_outbox.transforms` | I `transforms: [O] => P`, nonempty source obligations and one destination, optional | Only arrow list consumed, filters bad paths, adds ok transform | Check handoff to P on success. No arrow or unknown obligation fails. |
| `@reconcile_outbox.relaxed_by` | A direct port `relaxed_by: [r]`, optional relaxation list | Appends to port ledger | Compare recorded contribution with omission. No automatic durability. Reject old placement. |

### Machine patterns and properties

[Pattern dispatch](../../crates/faro_engine/src/expand/file.rs#L173) can match by final segment, including in [requires and machines](../../crates/faro_engine/src/expand/file.rs#L283). Validate the whole resolved library identity in v0.3. `Bogus::bounded_counter` cannot borrow a standard implementation. [Lease construction](../../crates/faro_engine/src/expand/port_attrs.rs#L21) reads named arguments and appends generated machine settings. [Operation extraction](../../crates/faro_engine/src/expand/patterns.rs#L236) conflates two tag names. [Transition checking](../../crates/faro_engine/src/check/e0_resolve/visibility_comp.rs#L165) resolves sibling or qualified ports. [Lease regression](../../crates/faro_engine/tests/m2d_review_regressions.rs#L200) contrasts inhibited and lifted expiry.

| Target and v0.2 field | v0.3 role, location and inline case | v0.2 validation → effect | v0.3 observation or contrast |
|---|---|---|---|
| `two_phase_lease.per` | C machine `per: db.t.id`, Key required | Required, copied | Resolve key versus missing column. |
| `two_phase_lease.stored_in` | C machine `stored_in: db.t.status`, column required | Required, copied | Use a lease-compatible status column. Check transaction backing versus missing column. |
| `two_phase_lease.absent` | C machine `absent: 'Unseen'`, required tag distinct from all four generated live states | Copied into absent and initial, invalid tag can produce `'None'` in reserve transition | Initial state and reserve origin agree. Reject a non-tag or any separate `initial`, even when equal. |
| `two_phase_lease.reserve` | I `reserve: hold` or operation call, port required | Port reference generates absent → Held | Successful reserve creates Held. Unknown sibling fails. |
| `reserve.empty_err` | I `empty_err: 'Empty'`, optional logic tag | Reads this or `expired_err`, adds absent self-loop | Empty stays absent. Reject `expired_err` here. |
| `reserve.dup_err` | I `dup_err: 'Dup'`, optional logic tag | Adds self-loop in Held, Committed, Released and Expired | Duplicate in Held preserves Held. Reject undeclared tag. |
| `two_phase_lease.commit` | I `commit: finish` or operation call, port required | Held → Committed | Missing operand fails, successful commit leaves Held. |
| `commit.expired_err` | I `expired_err: 'Expired'`, optional logic tag | Reuses first error slot, also accepts `empty_err` there | Expiration changes Held → Expired. Reject `empty_err` and `dup_err` here. |
| `two_phase_lease.release` | I `release: undo`, port required | Changes each of the four non-absent states to Released | Release from Committed reaches Released. Reject a call in place of path. |
| `two_phase_lease.ttl_event` | I `ttl_event: expires`, identifier required | Names timer from Held to Expired | Observe event name and reachable expiry, no wall-clock bound. Reject tag literal. |
| `two_phase_lease.unless_relaxed_by` | A direct machine `unless_relaxed_by: [r]`, optional relaxation list only on lease pattern | Propagates to generated timer, drops empty list | Inhibit expiry for active `r`. Reject shared inhibition and placement on an unrelated machine. |

For `two_phase_lease` reject `absent: 'Held'`, `'Committed'`, `'Released'` or `'Expired'`. Each would alias a [generated live state](../../crates/faro_engine/src/expand/port_attrs.rs#L45). Report `E_ATTR_CONFLICT` at the inline tag or the applying spread, with the definition, offending tag and pattern invocation related as applicable. Choose a distinct initial absence marker such as `'Unseen'`. The restriction applies at the lease destination, including when a shared set is valid on another machine.

[Property expansion](../../crates/faro_engine/src/expand/patterns.rs#L11) builds ordinary predicates. [E3 predicate compilation](../../crates/faro_engine/src/check/e3/model/pred.rs#L188) and [invariant selection](../../crates/faro_engine/src/check/e3/model/mod.rs#L704) determine what is actually checked. Retain all following operands in the call. Require exact arity, shape and types. Use an enforced invariant with `check: always` and its composed equivalent for the controls. `require_states` also works as a port precondition.

| Target and field | v0.3 role and case | v0.2 validation → effect | v0.3 observation or contrast |
|---|---|---|---|
| `bounded_counter` first | I `c.M.n`, counter required | Takes first positional expression | Resolve actual counter. State tag in its place fails. |
| `bounded_counter` second | I `0..1`, inclusive integer range with at least one endpoint, required | Conjoins supplied comparisons, extra operands ignored | Reach 2 for an upper-bound failure. Reject inverted bounds or third operand. |
| `no_active_obligations` first | I `[O, P]`, required nonempty obligation list | Extracts paths, filters bad entries, conjoins negated active tests | Leave P open to fail. Reject non-path element instead of dropping it. |
| `require_states` repeated pair | I `c.M: 'Open'`, one or more distinct machine/tag pairs | Appends `.state` and conjoins equalities. In requires, traverses selected expression forms | Invoke from Done to violate precondition, compare assertion at invariant trigger. Reject unknown state. |
| `conservation_table.cols` | I `cols: [c.M.state, c.M.n]`, nonempty ordered state/counter list required | Filters to expressions | Reversing columns changes cell interpretation. Reject invalid column. |
| `conservation_table.rows` | I `rows: [['Open', 0], ['Done', *]]`, nonempty rectangular list required | Zips without arity check, filters bad literals and nonrows, skips wildcard and other unhandled cells. All-wildcard row can disappear | Open with 1 fails, Done with 1 holds. Each cell is a matching literal, nonempty literal list or wildcard. Reject short, long or malformed rows. An all-wildcard row matches all values and warrants vacuity attention. |
| `conservation_table.or_escalated` | I `or_escalated: O`, optional obligation | Adds `obligation.any_active(O)` disjunct if path-shaped | Mismatching row holds while O active on any actor. Reject unresolved O. |

### Other syntax and metadata

The following distinctions keep the audit bounded to attributes, invocation slots and their observable consequences. Unchanged ordinary expressions, field declarations, outcome bodies and control flow retain [v0.2 rules](03-faro-v0.2-syntax-spec.md). A structural slot is never an implicit attribute list.

| Site | Baseline evidence and disposition |
|---|---|
| Namespace, visibility, documentation, relaxation text | [Top-level parser](../../crates/faro_syntax/src/syntax/parser/decls.rs#L14) and [formatter](../../crates/faro_syntax/src/fmt/mod.rs#L147). Namespace path required, visibility defaults internal. Optional `///` text and required `name: "premise"` strings are M, exposed as descriptions and premise text. No executable predicate arises from prose. Omit docs versus orphan them. Only the latter fails. |
| Struct, type and table members | Keep scalar, generic, record, nullable and `Pick` [type arguments](../../crates/faro_syntax/src/syntax/expr.rs#L19), column defaults and table `pk(…)`, `unique(…)`, `fk(…) -> …` operands. Column lists stay ordered and nonempty. Unknown member or unequal FK arity fails. Keep `Option<T>` → `T?` formatting. |
| `extern fn`, ports, step calls | Keep ordinary parameters, `input`, `result`, positional and named expression arguments, step `let` and discard `_`. [E2](../../crates/faro_engine/src/check/e2_interval/flows.rs) checks data calls. [E3](../../crates/faro_engine/src/check/e3/model/primitives_ports.rs#L191) uses preconditions, outcome obligations, selected Boolean and counter postconditions. A step argument cannot import settings. |
| Outcome channels | Keep `ok`, `logic_err`, `env_err`, `creates`, `discharges`, `discharges_if_active` and `transforms`. [Parsing](../../crates/faro_syntax/src/syntax/parser/ports_machines.rs#L244) permits guards on either error channel. [E3](../../crates/faro_engine/src/check/e3/model/primitives_ports.rs#L307) skips environment guards and marks error transforms unsupported. Preserve the v0.2 prose restriction against environment guards, diagnose them. Surface valid unsupported transformations as unknown. |
| Machine and flow bodies | Keep bounded counters, transition tags, `uncertain[…]`, `timer(name)`, `steps`, `compensate {…}`, `transaction(db)`, `lock(gate)`, `catch` and transfers. [Timer compilation](../../crates/faro_engine/src/check/e3/model/primitives.rs#L434) ignores guards and updates. Ordinary env-error transitions collapse to applied-branch markers. Do not claim unsupported behavior is checked. [Compensation pattern syntax](../../crates/faro_syntax/src/syntax/parser/flows.rs#L123) has no standard [expander](../../crates/faro_engine/src/expand/file.rs#L99). Reject unbound patterns, never treat them as executed compensation. |

## Diagnostics and observable behavior

This section specifies v0.3 results for the [grammar](#grammar-delta), [expansion](#order-of-validation-and-expansion) and [field audit](#field-audit), including every inline and composed substitution. It does not describe the current output format. Codes, categories, reasons, location roles and consequences are stable across tools. Wording may vary. A machine consumer must be able to distinguish them without parsing prose.

### Location and ordering rules

1. Keep the document revision, catalog-relative path and [half-open UTF-8 byte range](../../crates/faro_syntax/src/diag.rs#L5) of each written site. Convert against that same text for display or LSP UTF-16 ranges. Preserve the operation index and range within an op-line for a proposed change, along with affected catalog sites. A missing token uses the insertion point. A missing field uses the receiving declaration name or clause keyword. A generated node has no invented editable span.
2. Locate a bad definition at its offending token even if unused. Locate a bad supplied value at the actual, a bad default at its literal and a bad reference at the written path. If failure depends on **where** a valid set is applied, use the outer spread at that target as primary. Include the target name, defining key and value, nested spreads, forwarding sites, selected actual or default, and relevant type, resource or declaration as related evidence. For an inline failure use the offending token directly. For a generated contribution use the responsible operand or invocation and identify the generated member and library rule.
3. Follow the [validation order](#order-of-validation-and-expansion), including the early selector exception and [limit precedence](#cycles-and-expansion-limits). Report independent errors in the failing stage. Suppress consequences of an unbound name, invalid group, failed expansion or unselected shape. Preserve identifiable attempts to hide consent even in a malformed default or actual. A recovered grant earns the ownership diagnostic even if its enclosing value also fails grammar. Recovery grants no binding.
4. For a binding conflict use the first site in [collection order](#collecting-names) and relate all competitors. For duplicate producers use the later contribution in expansion order and relate the first. Locate repeated spreads at the first differing edge from their common owner. Keep both paths even if their leaf token is identical. A decorator's generated field follows the receiving list, regardless of textual prefix order.
5. Apply the specific witness and root ordering for cycles and limits. Otherwise sort within stage by namespace, relative path, start, end, code and ordered related sites, comparing text as UTF-8 bytes and offsets numerically. Distinguish occurrences by the ordered spread and invocation path. Report a definition error once with affected uses, and application errors per failing target. Apply [viewer restrictions](#scoped-provenance) before exposing any order or grouping.

### Invalid input matrix

Every row rejects the catalog for verification. Keep the source and diagnostics for repair. Do not select a fallback, publish a partially expanded catalog, reuse a prior success or issue a model verdict for this input. The table gives the primary location first. Related sites supplement the common origin rules. Retain the inherited diagnostic for unrelated unchanged v0.2 cases.

| Category and code | Trigger and locations | Explain and remedy |
|---|---|---|
| Syntax · `E_PARSE` | Unexpected token or gap, enclosing declaration or clause | Show the expected production. Restore the nonempty list, legal prefix order, typed formal, named actual or allowed spread position. |
| Syntax · `E_LEX_INVALID_TAG`, `E_UNATTACHED_DOC_COMMENT` | Bad tag or orphan `///`, enclosing item if any | Use a legal tag or an allowed string. Attach documentation above the entire prefix or use a regular comment. |
| Structure · `E_DUPLICATE_SECTION`, `E_EMPTY_FLOW` | Second singleton section and first, or flow name and its sections | Combine sections and include a normal step outside compensation. |
| Binding · `E_DUPLICATE_NAME` | Colliding declarations, imports, formals, reserved hook bindings or shadowed file names, all competing sites | Show conflicting kinds and spellings. Remove the duplicate or rename and update uses, even for equal targets. |
| Binding · `E_BARE_ITEM_IMPORT` | Non-exporting selective `import A::{gate}`, at `import` and the selected member | Use a namespace import and qualify `A::gate`. A facade requires an authorized re-export. |
| Binding · `E_UNRESOLVED_SYMBOL` | Missing name, group member or absent generated child, plus owner and selector if applicable | Identify the unresolved segment. Correct the path, supply the missing declaration or use a member of the actual shape. |
| Binding · `E_AMBIGUOUS_ROUTE` | Reference and every complete route accessible at the binding site | Show competing absolute, alias, facade, library or generated routes. Rename or choose a unique route. Expected kind cannot break the tie. |
| Binding · `E_WRONG_KIND` | Reference and resolved declaration, including `use A::gate` when `gate` is a visible lock | State expected and found kind. Use a set for a spread, a relaxation for consent or the required resource for a setting. |
| Visibility · `E_VISIBILITY_VIOLATION` | Inaccessible reference, failed forwarding hop and limiting declaration | Identify the access restriction. Use an accessible export. Qualification cannot grant access. |
| Visibility · `E_PRIVATE_IN_PUBLIC_SIGNATURE` | Exposing declaration or re-export and narrower dependency | Narrow the audience or expose a suitable dependency. Check nested settings even with no caller. A private helper alone is allowed. |
| Binding · `E_INVALID_PER_PATH`, `E_INVALID_PROJECTION` | Failing `per` or other contextual projection respectively, plus path and receiving type | Show the missing or incompatible segment. Correct the projection or supply a compatible payload or input. Do not try another namespace. |
| Library · `E_UNKNOWN_MACRO`, `E_UNKNOWN_PATTERN` | Unbound decorator or generator, or unbound property, machine or compensation pattern, plus import if any | Supply an explicit binding to a registered hook of the right family or use its exact full path. A suffix match is insufficient. |
| Parameter · `E_POLICY_TYPE`, `E_POLICY_DEFAULT` | Disallowed type or malformed bounds, or nonliteral default, plus formal | Use `Bool`, `Int` or a closed ordered range and a literal default. |
| Parameter · `E_POLICY_CALL` | Spread or declaration and signature | Supply parentheses exactly for parameterized sets. Use named literal arguments or immediately enclosing formals. |
| Parameter · `E_ARGUMENT_MISSING`, `E_ARGUMENT_UNKNOWN`, `E_ARGUMENT_DUPLICATE` | Call missing a required argument, unknown label or repeated label, plus signature and first occurrence as applicable | Identify the formal or permitted labels. Supply each required argument once. |
| Parameter · `E_ARGUMENT_TYPE`, `E_ARGUMENT_RANGE` | Actual, default or forwarded binding and receiving formal | Show expected scalar kind or inclusive bounds and offending value. Correct it at the supplying site. Check narrowing at each call. |
| Numeric · `E_INTEGER_OVERFLOW` | Out-of-domain signed literal and containing setting, bound or formal | Report the signed 128-bit limits. Use an in-domain integer before checking any narrower constraint. |
| Signature · `E_UNKNOWN_ATTR`, `E_ATTR_TARGET` | Unknown key or flag, or known setting on an ineligible target, plus receiver | Correct the spelling or move the setting to a permitted target. A future `profile` or source `on_error` is unknown. KV isolation is misplaced. |
| Signature · `E_RETIRED_FIELD` | Retired spelling or placement and declaration or call | Name the retired form and direct the author to its audit row. Review intent before changing `uk`, `effects`, `idempotent`, `cleanup_via`, port `enforces` or relocated generator and decorator fields. |
| Signature · `E_ATTR_TYPE`, `E_ATTR_RANGE` | Wrong shape, type, keyword or flag form, or out-of-domain value, plus field and destination | Show required form or exact bounds. Reject typos and illegal explicit values even when the formal accepts them. |
| Signature · `E_ATTR_REQUIRED`, `E_ATTR_CONFLICT` | Receiver missing required setting or conflicting field, plus companions | Restore required fields or remove the incompatible combination, e.g. a DLQ in terminal mode or repeated port lock effect. |
| Signature · `E_LIBRARY_SIGNATURE` | Offending invocation operand or body member and hook | Show required arity, shape, types and allowed operands. Restore typed payload, rectangular property rows, correct outcome channel or required pattern inputs. |
| Composition · `E_DUPLICATE_ATTR` | Later producer and first producer, including both chains | Show the receiving field and both owners. Remove a producer or expose a parameter. Never combine lists, replace fields or absorb repeated flags. |
| Ownership · `E_HIDDEN_CONSENT` | Grant, condition, exclusion or inhibitor inside a set, default or forwarded value, plus enclosing definition and uses | Write the whole choice directly at an eligible owner. Existing visibility or consent elsewhere cannot authorize transport. |
| Ownership · `E_LIB_HIDDEN_ASSUMPTION` | Missing or malformed direct generator list, plus generator and contributing spreads | Require a nonempty explicit list of named premises on each generator. Neither a scalar nor `...local` suffices. Resolve each named path under the binding rules. |
| Ownership · `E_GATE_REQUIRED`, `E_GATE_INVALID` | Bare optimistic choice or malformed condition, plus setting and declaration | Use a direct nonempty gate with the required paths or select the pessimistic behavior. Never infer consent from spelling. |
| Ownership · `E_CONSENT_MISMATCH` | Effect-specific gate and missing association or mismatched operands, plus positive list and final operation | Explicitly name the premises on that owner and match the ordered keys, complete resource set or named destination. Review any changed effect first. |
| Ownership · `E_EXTERNAL_WITHOUT_ENV` | Authored external port and missing channel or unlicensed empty channel, plus external effect | Declare possible environment errors or explicitly justify `env_err: []` with the required direct gate. A negative list grants nothing. |
| Graph · `E_NAMESPACE_IMPORT_CYCLE`, `E_FACADE_CYCLE` | Import cycle or nonterminating forwarding route, closing hop and participating headers | Break the dependency and terminate forwarding at an actual item. A failed forwarding route blocks later graph checks. |
| Expansion · `E_POLICY_CYCLE`, `E_SHAPE_CYCLE` | Closing spread or shape-dependent lookup in each canonical cycle, all edges, selectors and declarations | Show the [canonical witness](#cycles-and-expansion-limits). Break the spread cycle or bind through an independent namespace route. |
| Expansion · `E_POLICY_DEPTH`, `E_POLICY_ROOT_WORK`, `E_POLICY_CATALOG_WORK` | First forbidden entry or atom and ordered root chain | Report level 33, root unit 4,097 or catalog unit 1,000,001 and the applicable limit. Flatten, split or reduce repeated work. Increasing the proof budget cannot help. |
| Static · `E_EFFECT_CONFLICT`, `E_SCHEMA_WRITE_DENIED` | Conflicting port effect or unauthorized write, related effects or schema ownership | Reconcile purity and effects or correct writer ownership, including generated effects. |
| Static · `E_TYPE_MISMATCH` | Statically incompatible argument or result, related declared types and key owners | Use a value of the required type. A different nominal table key fails even when both representations are `Uuid`. |
| Static · `E_ENV_GUARD` | `when` on an environment outcome, related tag, `env_err` channel and port | Remove the guard. Use a guarded logic outcome only for a genuine application decision. Even `env_err: ['Timeout' when true]` is invalid. |
| Static · `E_DUPLICATE_OUTCOME_TAG`, `E_UNKNOWN_OUTCOME_TAG`, `E_UNHANDLED_PORT_OUTCOME` | Duplicate tag, inapplicable handler or retry tag, or unhandled operation or rethrow, plus channel, entry and relevant gate | Keep channels disjoint. Retry only applicable environment tags and handle exhaustion. A rethrow needs a matching entry outcome. |
| Static · `E_LOCK_HELD_ACROSS_EXTERNAL_IO`, `E_LOCK_RANK_INVERSION` | External call under lock or non-increasing distinct acquisition, plus lock sites and ranks | Move I/O outside the lock or correct acquisition order. A rank error alone gives no runtime deadlock witness. |
| Graph · `E_COMPONENT_CYCLE`, `E_SCHEMA_FK_CYCLE`, `E_LOCK_ORDER_CYCLE` | Closing edge and cycle members in the corresponding graph | Break the synchronous dependency, required immediate FK cycle or lock-order cycle. Explain inferred edges independently of rank errors. |

Use the narrowest applicable row. Recognized retired spellings take precedence over unknown keys. A malformed policy actual or default recognizable as such uses the parameter row before generic parse recovery. A scalar of the wrong kind differs from a nonliteral default. A required generator list or gate gets its specific error before generic shape or missing-field checks. A well-formed path inside it still uses the binding rows. In a set, a hidden grant takes precedence over a missing local gate at that definition. A resolved set applied to an ineligible destination fails target validation. Duplicate producers remain subject to the [early selection and budget order](#order-of-validation-and-expansion).

Use the parameter rows for set formals and actuals, and `E_LIBRARY_SIGNATURE` for invalid hook operands and bodies after checking retired placements. For gates, use `E_GATE_INVALID` for malformed calls, `E_CONSENT_MISMATCH` for well-formed calls lacking the exact association, and `E_EXTERNAL_WITHOUT_ENV` for an absent authored environment channel or an empty one with no gate. A well-formed but inactive gate remains valid. An environment guard always gets `E_ENV_GUARD`, independently of its expression.

**Derive the locations.** In [B](#two-file-example), `...events(attempts: 17)` passes the original formal and fails with `E_ATTR_RANGE` on that spread. Relate `17`, A's formal, `max_attempts: attempts` and B's generator. The same value via [narrowed forwarding](#nested-forwarding) gives `E_ARGUMENT_RANGE` at the inner binding with the outer supply and both signatures. Removing `order_id` instead gives `E_INVALID_PER_PATH` at B's spread with A's nested `...ordered_events`, its `per` and B's payload type. In the [diamond](#collisions-and-ordered-values), `E_DUPLICATE_ATTR` points to `...right`, relates `...left` and keeps both paths to `base`. For `w11` the root work error comes first.

### Verification and coverage

Keep three outcomes separate. An invalid specification is `INVALID`, with no model verdict. A malformed request, rejected edit, missing permission or failed comparison is an operation error, with no verdict for the attempted change. A successful validation or impact-only check reports its actual depth and `not checked` for outstanding proof work. None counts as a successful proof.

For valid proof inputs, identify every requested claim, owner, trigger and scope before running the check. A whole-catalog request includes declared guarantees even without an executing flow, selected invariant checks for each entry, automatic safety checks and the contract checks it requests. Show unenforced invariants separately. A focused request can omit unrelated claims if it names its scope and exclusions. Selecting a viewer never narrows the proof. A binding report, conformance check, mutation or speculative override is separate evidence. Never count a mutant's failure as a catalog violation.

For each claim retain the requested and effective configuration, resolved assumptions, exclusions, relevant faults and initial states, available, selected, explored and omitted flow pairs **by entry direction**, bounds, stops, unsupported semantics and available trigger and vacuity evidence. Distinguish an intentional finite model bound from a cap that prevented checking that model. Identify whether the trigger was reached, unreachable within bounds or undetermined. Report a vacuous pass explicitly. A skipped check is never a vacuous pass.

| Category and code | Primary and related evidence | Result and action |
|---|---|---|
| Configuration · `W_INACTIVE_GATE` | Owner's condition, resolved premises, flow, exclusions and affected operation | Valid. Identify the unmet condition and actual fallback. Verify that behavior. Review the exclusion or the requested choice. Never add consent automatically. |
| Advisory · `W_EXTERNAL_IO_IN_TXN`, `W_VACUOUS_INVARIANT` | Call and transaction, or invariant and available trigger or mutation evidence | Keep the result and warning. Review the I/O boundary or test whether the property can fail. A warning cannot resolve a coverage gap. |
| Coverage · `W_UNKNOWN_VERDICT` | Claim site, relevant unsupported setting, operation or missing model input and affected scope | `UNKNOWN(unsupported_semantics)` or `UNKNOWN(missing_evidence)`. Identify the specific missing behavior or evidence. Supply it or ask a narrower question. |
| Budget · `W_UNKNOWN_VERDICT` | Claim site, requested or reached bound and relevant setting or run option | `UNKNOWN(proof_budget)`. Record the limiting dimension, limit and requested or consumed amount if known. Increase a configurable budget or state a narrower bound. |
| Witness · `E_INVARIANT_VIOLATED`, `E_REQUIRES_VIOLATED`, `E_CONTRACT_MISMATCH` | Property or contract, failing trigger, operation and counterexample | `VIOLATED` on an established witness. Inspect the offending values, operation and contract together. |
| Witness · `E_OBLIGATION_LEAK`, `E_PORT_NON_TOTAL`, `E_SELF_DEADLOCK`, `E_DEADLOCK` | Open obligation at exit or quiescence, uncovered call, self-wait or cyclic wait, plus obligation, guard or held locks and trace | `VIOLATED`. Restore discharge, total outcomes or progress. A runtime wait cycle is distinct from a static order cycle. |
| Witness · `E_COUNTER_OVERFLOW` | Reached update, counter declaration, attempted value and trace | `VIOLATED`. Correct the update or review the modeled domain. A verifier representation limit alone is a coverage gap. |
| Structural witness · `E_DETERMINISTIC_ESCALATION` | Logic-error transfer directly to a compensation step with an `ok` transform, related source tag, destination, compensation marker and transform | `VIOLATED` for the [structural rule](../../crates/faro_engine/src/check/e3/explore/invariants.rs#L485). Route the deterministic error to ordinary handling. The resolved edge suffices without claiming runtime reachability. |

**Contract controls.** The shipping [call checks](../../crates/faro_engine/src/check/e2_interval/flows.rs#L448) and [realizability checks](../../crates/faro_engine/src/check/e2_interval/ports.rs#L448) both use `E_CONTRACT_MISMATCH`. In v0.3 classify by evidence.

- Passing `Id<db.orders>` to a parameter requiring `Id<db.users>` gives `E_TYPE_MISMATCH` and `INVALID`. Preserve the specific static codes for missing fields (`E_UNMAPPED_INPUT`) and invalid nullability (`E_NULLABILITY_LEAK`).
- For a well-typed runtime expression, an inferred interval 0–10 against a required 1–10 does not by itself establish that 0 is feasible. If the checker cannot settle that question, return `W_UNKNOWN_VERDICT` with `UNKNOWN(missing_evidence)` at the argument, related to the constraint and relevant guards. Check feasibility or refine the model. A feasible call violating a precondition gives `E_REQUIRES_VIOLATED`. This reasoning never excuses an invalid compile-time setting.
- A port with no preconditions or errors, an unconditional `ok: Int(0..1)` and `ensures: result == 2` has no legal output for the empty input. Report `E_CONTRACT_MISMATCH` at the postcondition, relate the return type and show the contradiction. Reserve that code for established contract failures. A failed search for a satisfying result without evidence of impossibility leaves the claim unknown.

A failing explicit invariant uses `E_INVARIANT_VIOLATED` at any trigger. Check automatic obligation leaks separately. Both can arise from one execution.

For a requested proof, report a claim as `PROVED` only if completed under its stated assumptions and bounds. A concrete witness valid independently of omitted behavior establishes `VIOLATED` even if other paths remain unresolved. A trace depending on an unsupported approximation is a possible scenario only. For example, a failure requiring a duplicate effect despite proven active suppression is inadmissible. Preserve every unresolved reason, including a missing solver for a required query. Keep evidence of checks deliberately outside the request separate.

Aggregate over the entire requested scope before filtering or clipping. Any established violation gives `VIOLATED`, otherwise any unresolved claim gives `UNKNOWN`, otherwise a nonempty set of completed proofs gives `PROVED`. A proof request with no claims gives `UNKNOWN(no_claims)` with `W_UNKNOWN_VERDICT` on the requested target or request itself. Name what to select or enforce. Never convert an empty visible subset into an empty proof request. Sort reasons by stable reason, claim identity and triggering site. Preserve independent violations, unresolved claims and completed narrower results together. A summary with both violations and unknowns must disclose both even if all details are withheld.

### Effective configuration controls

Report each setting's authored form or omission, bound value, final destination, default or generated origin, applicable premises and effective behavior **for each affected execution context**. Distinguish what the author requested, what the model assumed and what was checked. A valid inactive choice and an unsupported effect can coexist. For example, inactive strong KV consistency selects eventual consistency. A claim requiring stale-read behavior remains unknown.

The following complete catalog isolates the [mixed-flow control](#sources-flow-selection-and-retry). The two flows call the same ports. Their entry ports differ so reversing entry does not change the owner of the strong choice.

```faro
namespace App::Ledger

relaxations {
  r: "The ledger supplies serializable transactions for the opted-in client."
}

[isolation: serializable(relaxed_by: r)]
datastore db: relational {
  [writable_by_components: [store]]
  schema rows {
    [pk] id: Uuid
    status: Enum['Open', 'Done']
  }
}

component store {
  [stored_in: db.rows.status, states: ['Open', 'Done']]
  machine Status {
    inspect_status: ['Open', 'Done'] -> self on read_row
    finish_status: ['Open', 'Done'] -> 'Done' on finish
  }

  [reads: [db.rows]]
  port read_row()

  [writes: [db.rows]]
  port finish()
}

[deps: [store]]
component service {
  port strict() {
    returns {
      ok: void
      env_err: ['SerializationConflict']
    }
  }
  port ordinary()
}

flow strict_flow for service.strict {
  concurrency {
    conflicts: [ordinary_flow],
    relaxed_by: [r],
  }
  steps {
    change: transaction(db) {
      read: store.read_row()
      write: store.finish()
    }
      catch { 'SerializationConflict' => rethrow }
      return ok()
  }
}

flow ordinary_flow for service.ordinary {
  concurrency {
    conflicts: [strict_flow],
    without_relaxations: [r],
  }
  steps {
    change: transaction(db) {
      read: store.read_row()
      write: store.finish()
    }
      return ok()
  }
}
```

In either entry direction the default actor limit is 2. `strict_flow` activates `r` and uses a transaction-start snapshot. `ordinary_flow` inherits the local premise then excludes it. Report `W_INACTIVE_GATE` at the store condition, relate the exclusion and transaction, and use `read_committed` for that actor. Start in Open, the first declared state. With no crash, let the strict transaction read Open, let the ordinary transaction read, finish and commit Done, then let the strict transaction attempt its write. The written machine diverged from its starting value. On the conflict branch only the ordinary transaction commits. The strict transaction rolls back with `'SerializationConflict'`. Its catch propagates the declared tag. The other transaction requires no such catch. If the checker cannot represent both settings simultaneously, retain the possible conflict and ordinary behavior and report `UNKNOWN(unsupported_semantics)` for the mixed claim. No claim about a particular database follows.

| Independent variation | Required observation |
|---|---|
| Delete the strict catch, or replace it with retry alone | `E_UNHANDLED_PORT_OUTCOME` at the strict transaction, related to the strong setting. Keep a catch for exhaustion. Removing the entry tag alone fails at the rethrow. |
| Replace the field with `isolation: serializable` | `E_GATE_REQUIRED` at `serializable`, including in an unused set. Neither strong behavior nor a fallback is valid. A misspelling gives `E_ATTR_TYPE`, an unresolved premise gives `E_UNRESOLVED_SYMBOL`. |
| Remove the store prefix and strict catch, or use `read_committed` inline or through a set with that catch removed | Both use the omitted or explicit level. No gated conflict or inactive warning. Preserve the difference in source and ownership. |
| Raise one actor limit to 3 | Valid. Under the two-actor cap that requested check gets `UNKNOWN(proof_budget)`. Show 3 requested and 2 supported. It cannot inherit a two-actor pass. |

Apply the same distinction to the remaining [audit](#field-audit) and [ownership controls](#assumption-ownership).

| Control | Diagnostic and proof consequence |
|---|---|
| [Gateway and Billing](#two-namespaces-and-an-exclusion) | Default active set is Billing clock, Gateway link and restricted audit. The called port contributes nothing to inheritance. An explicit Gateway clock in the flow cannot override the target port's local veto on its own hooks. Report the inactive hook if present. Directly naming the private audit fails visibility. |
| [Peer and joint events](#peer-and-joint-events) | Show actor-specific crash and commit alternatives. Distinct inhibitors on two flows keep shared expiry. A common inhibitor removes expiry under that premise. Unresolved participation cannot justify suppression and leaves dependent claims unknown. An open flow obligation on a post-commit crash still witnesses `E_OBLIGATION_LEAK` even with `allow_open_on_err`. |
| [Messages](#which-message-events-count) | B requests delivery and FIFO. Without a source both claims and the aggregate are `UNKNOWN`. See the separate [dispatched variation](#a-dispatched-message). `unordered` adds no ordering claim. An active source FIFO assumption cannot prove message FIFO. |
| [Attempts](#sources-flow-selection-and-retry) | Report the ordinary attempt bound separately from extra transient dispatches and step or block retries. Zero and 256 fail `E_ATTR_RANGE` at both destinations. 17 is valid for retry only. A valid unsupported inner transaction step retry yields `UNKNOWN(unsupported_semantics)` for dependent checks. |
| [Debit and notify](#consent-for-a-specific-effect) | An unrelated positive list never suppresses a retry. A mismatched pinned key or resource gives `E_CONSENT_MISMATCH`. Inactive permission leaves repeats or failures possible. Unknown applied status or key equality cannot exclude a repeat. Missing failure semantics or inability to separate the debit from other effects leaves dependent claims unknown. Report any assumed suppression separately from the idempotence claim. |
| [Assumption lifting](#lifting-an-assumption) | Verify unchanged requirements, controls and triggers under each override. Compare first attempt, retry and exclusions across inline and composed settings. No speculative promotion. |
| [Dead-letter and webhook](#generators) | No active route-specific gate means no assumed successful discharge. Report unsupported failure handling where needed. A valid active gate still leaves durable transfer unproved. A configured replay duration produces an expiry branch, while a timed claim stays unknown. Recheck all references when `terminal`, signature or window presence changes generated membership. |

A setting lacking a model effect must say so even when no requested claim depends on it. Do not turn metadata into an executable rule. Keep ignored environment annotations, unsupported timer effects, key distinctions, source coverage, progress and transaction limits visible wherever they affect a result. The [risk register](../roadmap/known-issues-later.md) tracks shipping gaps separately.

### A dispatched message

Add the following declarations to B in the [two-file example](#two-file-example). Leave the nonterminal generator, direct consent and five-attempt setting intact.

```faro
component worker {
  port handle(msg: OrderCreated::Payload)
  port observe()
}

[
  invokes: worker.handle,
  slots: OrderCreated.Lifecycle,
  dispatch: OrderCreated.consume,
  max_events: 1,
  max_duplicates: 0,
  recurring: false,
]
source inbox

[enforces: [OrderCreated::NoSilentDrop]]
flow process_order for worker.handle {
  concurrency {
    max_actors: 1,
  }
  steps {
    inspect: worker.observe()
      return ok()
  }
}
```

Take the [ready source seed](../../crates/faro_engine/src/check/e3/explore/mod.rs#L724), with slot zero Queued and attempts zero. This seed is additional to the generator's ordinary Idle initialization. Dispatch `consume` once. The guard `0 < 5` holds. The slot becomes Delivering, attempts becomes 1 and the [dispatch](../../crates/faro_engine/src/check/e3/explore/sources.rs#L462) creates async `OrderCreated::Pending`. Take a successful observation and return without a crash, acknowledgement or discharge. The only actor has finished. The event budget is spent, duplicates are disabled and no recurring redelivery is possible. At [quiescence](../../crates/faro_engine/src/check/e3/explore/invariants.rs#L328), `Pending` is active. The enforced `NoSilentDrop` fails and the automatic async check also finds a leak. Report `VIOLATED` with the witness. Keep both delivery and FIFO unknown. This execution needs no inference about the transport before the ready seed.

## Scoped provenance

Keep an internal record per authored occurrence, even when several occurrences share a definition or proof. For a failed application preserve the path to the failure and the available related sites. Do not construct a partial expansion to supply evidence beyond a limit.

- Record authored text and [locations](#location-and-ordering-rules), containing declaration and setting site, spelling and resolved identities, import or facade hops, every nested spread, definitions and application sites. For each binding distinguish an explicit actual, selected formal default, forwarded value and unused default. Separate these from a destination's implicit default.
- Connect the final field, operation or claim to its producers, including the resolved versioned library rule, authored invocation, responsible operands and generated member identity. Trace each activation, exclusion and fallback to its owner and execution context. For a joint event retain the participating flows and the reason a fault remains or is excluded.
- Provide the same scoped account in short and detailed views. A compact result may refer to a visible owner once and provide visible steps on demand. A reference grants no further access. Recheck the viewer and revision on every traversal.

### Projection before disclosure

Compute the model and the complete result internally. Intersect the actual viewer's access with the selection, [route and container restrictions](#routes-to-one-declaration) and any boundary along the path. `Namespace@boundary` is a query selector for the public interface. It does not change file syntax. An import, alias, facade, default namespace, producer link, proposal ID or second selection cannot restore a permission removed on the restricted path. Public interface access alone does not grant file access. If the scope cannot be established, withhold the evidence. Never retry unrestricted.

Construct output from permitted facts **before** rendering, ranking suggestions, numbering, counting or spending an output budget. Preserve the verdict, whether unresolved work also remains, the safe reason category and authorized effective values. Replace withheld origins or trace segments with a single `restricted` indication without their number, length or identities. Show a visible application or interface as context for a hidden primary, marked as such. Otherwise use a scope-level summary without a fabricated location. Never imply that the visible owner wrote the hidden field.

**Binding site and viewer.** Resolve existing source once in its author's scope. A narrower viewer can neither remove a competitor to repair an ambiguity nor rebind a successful reference. For user-supplied lookup, navigation, edit, overlay and what-if probes, check authority for the requested binding scope **before** consulting candidates. Never let a viewer probe under a more privileged namespace. Where the requested lookup would require wider naming rights, deny the probe uniformly for that scope with the scoped lookup response below, including for absent spellings. Do not reveal a hypothetical validation status, impact or proof. A caller authorized to bind in B can still apply A's public wrapper without access to A's private helpers.

**Failed lookups are an exception to origin marking.** In a scoped request, normalize any probe of an inaccessible name or an absent one to `E_UNRESOLVED_SYMBOL` with “No accessible binding. Check the spelling or use a visible export.” Use only the caller's own reference as location when authorized. Never mark either failure as a restricted origin or attach related candidates, navigation, suggestions or a second diagnostic. This takes precedence over more specific lookup, kind, edit, ownership and permission errors. For existing invalid source, withhold an author-visible ambiguity that would identify a viewer-hidden candidate in the same way while preserving the invalid status. Keep precise errors internally.

Compare `G::audit_ok` with `G::audit_typo` in the same explicit Billing list. Both catalogs are invalid. Apart from differences in caller-supplied text and its own ranges, the scoped responses must be indistinguishable. This includes status, markers, related sites, counts, order, budget use, truncation, identifiers, edit failures and artifacts. Repeat with the same spelling and a hidden declaration present versus absent. Normalize before ordering, clipping or producing dependent errors. A failed edit or navigation request likewise reveals no distinction. The restricted marker on a **successfully inherited** contribution reports a real effect, independently of any guessed spelling.

In the [namespace alias control](#library-names-and-negative-controls), B's successful public route needs no restricted marker for a private competitor. An authorized change to a public competitor produces a real ambiguity. A viewer who cannot bind in B may inspect the existing projected result but cannot try guessed replacements as B, including through a scratch copy or proposal.

For independent hidden validation or proof failures, summarize `INVALID`, `VIOLATED` or `UNKNOWN` as applicable with restricted evidence. Omit identifying codes or reason parameters when necessary. Do not offer a private correction or confirm a guessed private name.

| Surface | Required behavior for a restricted request |
|---|---|
| Diagnostics, navigation, LSP and Studio | Use safe descriptions built from visible facts. Filter related locations, paths, URIs, snippets, documentation, premise text, links, symbols, completion, hover, references and quick fixes. Do not return an entire mixed-visibility line or file. Navigate only to independently authorized sites. |
| Trace, scenarios, slice and packet | Retain visible steps and their order, mark gaps and avoid inferring adjacency or replayability. Filter actor and step labels, values, counters, mutants, anchors, DDL, dependency edges and artifact contents. Apply the same rules to a proposal-backed packet. |
| Diff, what-if, proposal and review | Check both revisions and current authority. Show only facts authorized across the comparison. Mark incomplete impact. Suppress private hunks, operations, repairs, cores, historical findings and text, even in stale or error paths. A public-to-private change cannot expose the new private declaration. |
| CLI, MCP, editor and host transport | Apply the same projection to all formats, return values, errors, suggestions, filenames, cached responses and exported artifacts. Withhold raw digests and identifiers derived from private data, hidden counts and offsets. Never send an unrestricted payload for a client to hide. If a surface cannot maintain the scope, reject the request without producing the artifact. |

Mark output clipping separately as `truncated`. Both markers can occur. Preserve the request scope, validation or operation status, aggregate verdict when available, presence of violations and unknowns, and both completeness indicators before optional detail. If even that summary cannot fit, return `E_BUDGET` for the request without a misleading result. An output cap changes neither the proof nor the permission to edit. The engine owns projection and safe structured access. CLI and Studio present the resulting evidence under the [repository boundaries](../../AGENTS.md). Studio additionally enforces host authorization.

### One public policy, two views

Use [A's serialized policy and B's ledger](#declaration-caller-and-target). For a view anchored at `App::Platform::Policies@boundary`, B's private port is outside the selection too. A viewer authorized to see B locally may combine its own application with A's public interface.

| Evidence | Unrestricted | B locally with A at its boundary |
|---|---|---|
| Application | `ledger.write → ...protected_write → App::Platform::Policies::serialized → ...guarded → atomic: lock(gate)` | `ledger.write → ...protected_write → App::Platform::Policies::serialized → restricted origin` |
| Effective behavior | Acquires A's public `gate`, with the private helper's key and lock reference spans | Same public lock identity and atomic behavior. No helper identity, source span, private edge or edit. |
| Add `atomic: none` after B's spread | `E_DUPLICATE_ATTR` at B's new key, related to both chains | Same code and primary, related to B's spread and the public wrapper. Mark the other producer restricted. Suggest removing B's duplicate. |
| Request A's interface alone | Full internal provenance remains available to the engine | Show `serialized`, the public lock and the restricted origin. Omit B's port, local alias and location. |

As a second control, the [Billing viewer](#two-namespaces-and-an-exclusion) sees its own clock, the public link and a restricted active contribution. It can replace inheritance with an explicit list. It cannot navigate to, copy or individually exclude the private premise by guessing its name.

## Edit ownership and impact

A change targets authored syntax under the current viewer's authority. Preserve the [generated-node guard](../../crates/faro_engine/src/query/patch/mod.rs#L318), including members synthesized by earlier operations in the same batch. Replacing, editing or deleting a permitted authored generator or pattern invocation remains distinct from patching its products. Never redirect a request to an enclosing owner, definition or application just because it would produce the requested effective value.

### Policy op-lines

Extend the [v0.2 op-lines](03-faro-v0.2-syntax-spec.md#L392) with the following single-line forms. Recognize each contextual selector only when followed by a separate owner path. Thus `set argument.description = ...` keeps the original field syntax. Use the [new grammar](#grammar-delta) for declarations, settings and values.

```ebnf
PolicyEdit ::= "add" Vis? "attrs" IDENT Formals? "=" BracketAttrs
             | "del" "attrs" Path
             | "set" "argument" Site "[" Path "]" "." IDENT "=" PolicyLiteral
             | "set" "default" Path "." IDENT "=" PolicyLiteral
             | "set" "definition" Path "=" BracketAttrs
Site       ::= FieldPath | "concurrency" Path | "retry" FieldPath
```

- A bare owner needs an explicit or uniquely determined namespace. Qualified owners identify the actual declaration by absolute path. Count all accessible absolute routes including [generated children](#distinct-owners-with-the-same-displayed-path) before checking kind, fields, ownership or write permission. Require one structural target. A narrower viewer cannot resolve a tie by filtering the result. Use declaration identity for a shared edit, never a consumer's alias for its owner. `add` declares a set in the selected namespace. `del attrs` deletes the named set only. The batch must leave all references valid.
- A plain site denotes a declaration's bracket or a named set's body. Use the existing containment path for members. `concurrency` selects that flow's block. `retry` selects a retry clause by flow and flat step or block label. An unaddressable or ambiguous site, including an unlabeled retry block, has no guessed ordinal. Edit its authorized source explicitly.
- The bracketed path after the site matches exactly one **direct** spread by its written path in that list. Check its resolved identity, route and named formal too. Do not search nested definitions or the expanded list. Replace that actual or, if omitted and defaulted, append an explicit argument at that call. Preserve other arguments, comments and qualification. If the site itself is a set, this is a shared edit. Forwarding through another set creates no editable local argument unless that outer call itself exposes the parameter.
- `set default` changes the named formal's default or supplies one on a required formal. `set definition` replaces only the named set's written body, retaining its signature. An edit to a fixed policy field requires an explicit definition change. Validate every new value, including unused defaults and contextual uses. No implicit declaration creation, override, `+=` or `-=` is available through these selectors.

| Op-line in the [two-file example](#two-file-example) with B selected | Result |
|---|---|
| `set argument OrderCreated[events].attempts = 6` | Change B's explicit 5 to 6. Starting instead from `...events()`, insert `attempts: 6`. No shared default changes. Delivery and FIFO remain unknown. |
| `set OrderCreated.max_attempts = 6` | `E_INHERITED_FIELD`. The expanded key belongs to a definition. Suggest the visible local argument above where applicable. |
| `set OrderCreated.ordering = unordered` | `E_INHERITED_FIELD` even though the fixed value is visible. No parameter exposes it. Offer an authorized definition preview separately. |
| `del OrderCreated.consume` | `E_PATTERN_OWNED`. Reject the generated child operation. Show the authorized generator site, without deleting it. |
| `set argument OrderCreated[ordered_events].attempts = 6` | `E_EDIT_TARGET`. No such direct spread. For a nested call in the [forwarding variant](#nested-forwarding), `set argument App::Platform::Policies::reliable_events[retry_budget].attempts = 6` explicitly replaces the forwarding value for all consumers. |
| `set default App::Platform::Policies::reliable_events.attempts = 4` | Shared edit. Check the declaration's default, preview every affected consumer and distinguish the unchanged explicit 5. |
| `set definition App::Platform::Policies::ordered_events = [ordering: unordered, per: payload.order_id]` | Shared edit. Preview the removal of the FIFO requirement at every use. A disappearing claim is a coverage change, never proof that FIFO now holds. |

For a retry example, give [the ledger's](#effective-configuration-controls) strict transaction a retry before its catch, declare `attrs budget(n: Int = 2) = [max_attempts: n]` locally and write `retry(on: ['SerializationConflict'], ...budget())`. Then `set argument retry strict_flow.change[budget].n = 3` inserts the local value. The catch still handles exhaustion. An existing whole-clause `set strict_flow.change.retry = (...)` replaces the authored clause explicitly and must preview any lost spread. It cannot select a field inside the shared definition.

For all op-lines report edit errors at the operation and relate the visible offending selector, owner and application. Use `E_OP_PARSE` for malformed operations, `E_EDIT_TARGET` for an absent, ambiguous or mismatched selector, `E_INHERITED_FIELD` for an indirect field, `E_PATTERN_OWNED` for synthesized products and `E_EDIT_DENIED` for insufficient authority. Use the [scoped lookup rule](#projection-before-disclosure) when the distinction would leak information. For invalid replacements report the underlying validation diagnostics. Keep the original unchanged and return no successful patch or proof of the rejected variant.

### Editing an explicit list

An empty written list and an omitted field are different edits. Apply this rule to list settings available through `set`, including flow `relaxed_by` and schema `writable_by_components`. The [v0.2 list helper](../../crates/faro_engine/src/query/patch/set_top.rs#L472) can erase an empty result. The [schema path](../../crates/faro_engine/src/query/patch/set_top.rs#L322) can treat a delta as assignment.

- `=` writes the entire requested list, including `[]`, replacing a direct list or inserting the field when omitted. Preserve other written items and spreads. If a set already supplies the field, reject the indirect edit with `E_INHERITED_FIELD`. Where the destination requires a nonempty list, diagnose the invalid empty value.
- `+=` and `-=` require a directly authored list. Append explicitly named entries in order or remove only uniquely identified explicit entries. Preserve all other items, order and comments. Never materialize inherited values, edit an implicit contribution, select or expand `...local` by delta, or silently deduplicate. Reject a missing list, ambiguous or absent removal target, or attempt to change a contribution through inheritance or enumeration with `E_EDIT_TARGET`. Retain the indirect and generated owner protections. Removing the last entry leaves `[]` under the same validation as assignment.
- To restore omission, explicitly remove the whole authored setting in an authorized source edit. Remove an otherwise empty bracket prefix. Preview the resulting inheritance, exclusions, effective permissions, affected claims and any gained assumptions before accepting the change. Never infer omission from a list edit.

For [Billing](#two-namespaces-and-an-exclusion), `set submit_bill.relaxed_by = []` inserts an explicit empty list in `concurrency` beside `...local`, the actor-budget spread. No premise remains active. Starting instead with `relaxed_by: [G::link_ok]`, `set submit_bill.relaxed_by -= G::link_ok` produces the same result. The delta on the original omitted field fails. With `relaxed_by: [...local]`, subtracting Billing's `clock_ok` likewise fails. Removing the whole empty setting by explicit source edit restores the three original contributions, with the private one still restricted. Compare `set db.rows.writable_by_components = []` with removing the sole explicit `store` via `-= store` in the [ledger](#effective-configuration-controls). Both deny all writers. The existing write now gives `E_SCHEMA_WRITE_DENIED` and the patch cannot succeed. In a control without writers both edits persist `[]`. Omitting that field would restore all local writers.

### Complete impact preview

Resolve operations in order against the staged authored catalog, checking ownership and permissions at each step. Recompute affected bindings and live generated ownership before using them. If a target cannot be established in the current intermediate state, fail the batch. Validate the complete candidate. Compare the union of **before and after** dependencies, including unused definitions, nested spreads, default and forwarding sites, additions, removals, generated members and dependent proof claims. Attribute the effects to each edited owner and show the net batch result. Keep structural changes distinct from changes to the effective model.

For each changed shared declaration list all direct and transitive references and consumers once by resolved identity and receiving site, preserving distinct paths. Mark whether a default was selected, whether effective inputs or membership changed and whether verification must be revisited. Show indirect dependents, including callers, peers and claims, separately. A broken or missing target is an impact, never an unchanged value. Mark uncomputable comparisons unresolved. Show removals, weaker assumptions or lost guarantees even if a verdict improves.

In B, keep `OrderCreated` at explicit 5 and add a second consumer.

```faro
[...events(), relaxed_by: [broker_durable]]
@message OrderUpdated {
  payload: OrderCreatedEvent
}
```

Changing A's default from 3 to 4 reaches both messages through the import. Only `OrderUpdated` selects the changed default. Its ordinary attempt bound, counter and nack threshold change. `OrderCreated` stays at 5. Both retain their unresolved claims. Changing only the fixed ordering to `unordered` instead reaches both through `ordered_events` and removes both FIFO claims. In the forwarding variant, changing only the skipped inner default changes neither message. A preview containing only references, only verdict differences or only the effective changes loses one of these distinctions.

Allow a restricted or clipped preview with its limitations disclosed. Shared approval requires an authorized reviewer to receive a complete current impact preview, including unchanged references. An incomplete preview yields `E_IMPACT_INCOMPLETE` on approval, related to the shared edit. Obtain the full authorized preview and review it first. No fragment, empty filtered list or proof digest substitutes for this review. Record that the authorized reviewer received the complete preview for the exact proposal revision, source, impact and review scope. Verify this evidence and the reviewer's continuing authority at approval. A different reviewer or scope requires its own complete review. A receipt for an earlier revision or a merely generated preview is insufficient.

## Identity and reuse

[ADR 009](../architecture/decisions/009-semantic-identity-and-edit-ownership.md) requires three comparisons. Store the source snapshot identity and the operation's structural record separately from proof evidence. Keep versioned, deterministic input records with the evidence they justify. A digest may index a record. Equality requires the complete corresponding identity, never an abbreviated digest, timestamp, verdict string or matching expanded field alone.

| Record | What is compared | On change |
|---|---|---|
| Source | Catalog identity, exact manifest bytes and the complete ordered inventory of catalog-relative source paths and original bytes, including missing final newline, comments, diagnostic-only files and additions or removals. Distinguish disk, overlay and scratch revisions. | Rebuild current document maps, diagnostics, navigation, origins, proposals' stale status and displayed evidence. An overlay cannot authorize a disk write. |
| Structure and edit ownership | Resolved declaration identity and kind, containment, selected authored site and occurrence, binding route, formal or field, explicit versus defaulted or forwarded, existing value or insertion, generated status and owner, visibility and authorized scope. Include impacted consumers, their origins and before/after ownership. | Resolve again and refresh impact. Never infer continuity from a shared spelling, offset or value. |
| Verification | For each claim, its identity, trigger, requested scope, effective operations, requirements, available and selected actors, initial states, faults, resource identities, generated membership, assumption identities, effect bindings, activation and exclusions, and all semantic dependencies. Include versions, options, capabilities and bounds. | Recompute affected evidence unless equality of all inputs is established. Recheck current coverage and aggregate from current claims. |

For a source fingerprint use a full digest over unambiguously framed data, with a record version, distinct entry kinds, byte lengths and paths in UTF-8 byte order. Include the catalog root in the comparison context. Do not mix in outputs, proposals or unrelated binding sidecars. Keep binding and conformance evidence under their own input checks, including changed sidecars and facts. Their independent failure or success cannot certify the model.

For verification, canonicalize [structural identities](#distinct-owners-with-the-same-displayed-path), scalar values, unobservable formatting and unordered collections by their specified semantics. Preserve every significant order, duplicate, identity, default effect and scheduling choice. Equal configuration on two resources does not equate them. Include language, library, kernel and solver identity and availability, proof options and requested evidence such as vacuity, relevant overrides and model limits. For future profiles include product and version, **profile implementation and semantics version**, supported capabilities, configuration, selected resource and lowering dependencies. Include extracted facts only if an explicit model mapping uses them. No profile is enabled here.

Always validate the current catalog and establish the dependency set afresh before reusing a result. Cover transitive and implicit dependencies such as new peers, changed membership, newly visible candidates, local relaxation enumeration and inferred graph edges. Compare the complete before and after sets. When claim-local dependencies are uncertain, compare the whole verified model including options or recompute. If any relevant equality remains uncertain, recompute. This is input equivalence, with no attempt to infer general logical equivalence.

Keep reusable evidence independent of old source positions. For a cached witness, check that each operation and state still maps uniquely to the current model, then attach **current** visible origins. Recompute if this cannot be established. Regenerate assumption text, diagnostics and scoped output even when reusing the underlying proof. A failed or interrupted run cannot stand in for a completed proof. Never use a cached unknown to claim success or to avoid a requested retry with more resources.

### Comparison cases

Assume a valid result on both sides unless indicated. “Reusable” permits reuse subject to the full input test. Every source change refreshes mappings and makes an existing proposal stale, including the first row.

| Change | Structure and impact | Verification |
|---|---|---|
| Reformat, move a file retaining its namespace or change only documentation | Rebind locations. A changed premise description needs human review even though prose is non-executable. | Reusable with unchanged model. Display current text. |
| Rename B's `events` to `emit_events` and update its spread | Route spelling and operation selector change. Recheck collisions and visibility. | Reusable if the bound target and model agree. An unresolved old use is invalid. |
| Switch from `Owner::Topic::Pending` to `Nested::Pending` | Different namespace boundary, containment and ownership. Invalidate selectors and review. | Recompute dependent claims even if both print the same name and kind. |
| Replace B's inline five-attempt message with the [spread equivalent](#two-file-example) | Direct field ownership disappears. Update navigation and references. | Reusable for equal checked inputs, including unresolved guarantees. |
| Change a shared default from 3 to 4 | Revisit [both consumers](#complete-impact-preview). Refresh origins even for explicit 5. | Recompute claims depending on the new bound. Explicit 5 may retain its own evidence if independent of the changed consumer. |
| Write an explicit 3 over inherited 3, then change it to 6 | Insertion becomes an editable argument. The new owner no longer tracks the default. | First reuse is possible. Then recompute dependent counter, retry and other affected checks. |
| Change a fixed setting, gate, active premise, exclusion or ordered lock list | Preview the changed applications and authorization. A mismatched pinned resource invalidates the candidate. | Recompute dependent claims even if an old trace never exercised the change. |
| Switch a message to terminal, or remove a webhook's last verifier-producing input | Recheck membership, bindings and callers. Dangling references invalidate the catalog. | Remove obsolete claims from the current set, disclose lost coverage and recompute affected checks. Never reuse a disappeared child's result. |
| Keep the text, change solver, profile semantics or state budget | Source and owner may agree. Recheck verification and review context separately. | Recompute affected checks. An old capped run does not answer a larger request. |

## Pending proposals and replay

The [v0.2 catalog](../../crates/faro_engine/src/catalog/mod.rs#L293) formats a stripped AST for semantic identity and pads missing final newlines in its source digest. [Session refresh](../../crates/faro_engine/src/query/session.rs#L90) can retain full reports when that semantic digest and load diagnostics agree. [Approval](../../crates/faro_engine/src/query/propose/decide.rs#L107) always checks the semantic base, but only requires source-base equality for a non-normative edit. For a normative edit it can skip the after-source check on changed source. The [live diff](../../crates/faro_engine/src/query/propose/workflow.rs#L145) has a corresponding conditional check. The following v0.3 rules replace those comparisons for governed edits.

**Required proof scope.** Governed proposal creation, promotion from what-if and approval each require the [whole-catalog assessment](#verification-and-coverage) of the exact candidate, including all declared guarantees, contract checks, entry checks and automatic safety rules. Focused results and lists of newly introduced errors are supplementary only. Use [conservative claim reuse](#identity-and-reuse) where justified. Recheck the full claim inventory and aggregate, including pre-existing violations still present, irrespective of visibility. Preserve an independently established applicable witness even if a later search stops early. A missing assessment cannot be accepted as an unknown.

For example, an unrelated default edit cannot clear the [dispatched message violation](#a-dispatched-message). It still blocks approval, even with `allow_unknown`, and prevents promotion from what-if. A repaired violation established to be absent in the candidate no longer blocks it. Disclose the repair or any removed coverage. Apply the remaining candidate results independently, including unresolved delivery and ordering.

1. **Capture.** Bind the review to the exact disk source snapshot, operation sequence and namespace, resolved before and after ownership and scope, complete impact, expected after-source identity and write set, verification inputs, results and evidence. Compare all of these using the [identity rules](#identity-and-reuse). Show the actual formatted output for changed files, preserving untouched bytes elsewhere. Bind the approval to the reviewed record itself. Changing pending operations or evidence under the same ID cannot inherit approval.
2. **Propose.** Require the complete source base for persistence. Recheck it under the proposal lock before creating the pending record. Run the operations, validation, impact preview and verification on that base. A reviewable unknown or violation remains labeled as such. Reject an invalid candidate. Retain the stricter [save-from-what-if rules](../../crates/faro_engine/src/query/propose/save_what_if.rs#L65). Require a completed, clean, proved variant with matching evidence and effective operations, no speculative premise overrides and no stale or failed run. Never promote an impact-only result, capped proof or unverified repair as proved.
3. **Inspect.** Use the same base, authority and replay tests in list, show, live diff, packet, render and approval views. Mark stale or unverifiable records. Historical evidence must be explicitly identified and projected under current authority. Never present a mismatched reconstruction as the reviewed diff or apply an old change to a newly discovered owner. A stale record can still be rejected without a source write.
4. **Approve.** Under exclusive serialization, reload the pending record and the complete disk inventory. Require the exact reviewed record, current authorization and matching source. Reparse and replay the recorded operations in order. Resolve every target, visibility chain and generated-node protection again. Compare all owners and affected scopes, before and after, including unchanged consumers. Require the authorized complete preview for shared changes. Compare the exact proposed output **even for normative edits**. Reparse and validate what would be written. Verify under the reviewed options and versions, applying only the permitted proof reuse. Require a fresh review for changed evidence, including newly discovered limitations. Never lower a budget or switch settings silently during approval.
5. **Publish.** Recheck the record, authority, manifest, file set and bytes immediately before publication. Preserve exclusive decision, path containment, atomic replacement of individual files and [rollback on write failure](../../crates/faro_engine/src/query/propose/decide.rs#L325). A proposal lock serializes cooperating decisions. It cannot alone exclude unrelated writers or guarantee an atomic multi-file change. Require a publication mode that protects the expected revision at each replacement, including rollback. Fail closed if that protection is unavailable. Check the complete expected result before recording approval.

**Race control.** If a new source appears before publication, report `E_STALE_BASE` without writing. If file A has been replaced and an external edit changes file B before its replacement, stop without overwriting B. Restore A only while it still matches this attempt's published revision. Preserve a newer external edit to A as well. If the complete result cannot be established and safe restoration is incomplete or uncertain, report `E_RECOVERY_REQUIRED` with the authorized affected sites, withhold approval and require reconciliation before retrying. Never describe a partial write as successful or a failed restoration as a clean rollback.

| Operation error | Primary and related evidence | Outcome and remedy |
|---|---|---|
| `E_RECOVERY_REQUIRED` | Failed publication and uncertain or unrestored sites | Preserve external edits and resolve partial state before a fresh review. |
| `E_STALE_BASE` | Proposal base and changed authorized source sites | Any path, manifest or byte change requires a fresh proposal. This includes formatting, an unrelated comment, alias rename, edited default, removed or renamed target, inline-to-spread rewrite and changed visibility. No automatic rebase, even for an explicit 5 unaffected by a new default. |
| `E_EDIT_DENIED`, `E_IMPACT_INCOMPLETE` | Requested operation and visible authority or incomplete review scope | Block unauthorized edits or incomplete shared review even with unchanged files. Obtain authorized review. Never expose private evidence to explain denial. |
| `E_REPLAY_MISMATCH`, `E_DIGEST_MISMATCH` | First mismatching operation, owner, scope or write set, or mismatching expected output respectively | Refuse ambiguous, missing or redirected targets and changed before/after results even if proofs agree. Investigate and propose afresh. |
| `E_EVIDENCE_MISMATCH` | Proposal or variant and changed proof or review inputs | Regenerate evidence and review. A short what-if token is a display reference only. |
| `E_PROPOSAL_NOT_PENDING`, `E_PROPOSAL_INVALID` | Decision record or invalid candidate and its diagnostic sites | Refuse repeated decisions or invalid input. Repair and resubmit. |
| `E_PROPOSAL_VIOLATED`, `E_PROPOSAL_UNKNOWN` | Review result and visible witnesses or remaining gaps | Block any witnessed violation, including in combination with unknowns. Block unknown alone unless an authorized reviewer explicitly accepts it with `allow_unknown`. Preserve the decision and unresolved reasons. |

Pre-publication failures make no changes. On a publication failure report the conflict or I/O error and the actual recovery status. Check permission before revealing any comparison details. Changed source takes precedence over explaining which old selector would now fail. For example, alias renaming invalidates the proposal at the source check. Reissuing the old selector against the new base independently fails `E_EDIT_TARGET`. Reissuing a formerly inline `set` after composition fails `E_INHERITED_FIELD`. A changed permission alone can block approval without changing source. A record with the right source and wrong replay output fails the after comparison.

Neither an explicit unknown acceptance nor the [v0.2 CLI force option](../../crates/faro_cli/src/cmd_proposal.rs#L333) may bypass any other check or accept a witnessed violation. Approval of a valid unknown records risk acceptance and never upgrades the proof. CLI, MCP, IDE and Studio use engine decisions wherever they offer these operations. No new approval authority follows from access to a proposal or a proof.

## Version acceptance

A v0.3 catalog selects **one language and one bundled standard library**. Both identifiers are exactly `0.3`. A compiler package such as `0.3.1` can implement that pair. Its patch number is never a language or library selector. Keep the actual implementation versions in evidence. There is no patch range, network lookup, automatic upgrade or per-file language selection.

Use this `faro.toml` with the [two files](#two-file-example) under `.faro/`. Both omit the optional header. Adding `faro 0.3` before the namespace documentation of either file leaves the model unchanged. Formatting preserves header presence and places a blank line after the header.

```toml
[catalog]
name = "orders"
faro = "0.3"
root = ".faro"

[libs]
std = "0.3"
```

The [v0.2 manifest reader](../../crates/faro_engine/src/catalog/manifest.rs#L22) defaults an omitted language, overwrites repeated keys and stores library strings. [Disk](../../crates/faro_engine/src/catalog/mod.rs#L70) and [overlay](../../crates/faro_engine/src/catalog/overlay.rs#L237) checks accept any all-digit language patch and do not enforce the pair. [Discovery](../../crates/faro_engine/src/catalog/discover_core.rs#L189) checks the manifest and root without validating every file. The following rules supersede those behaviors together.

### Acceptance matrix

Keep the simple section and assignment format. Require the exact case-sensitive bare keys in their respective sections, each once, with a double-quoted literal value. Allow usual surrounding whitespace and trailing comments. No numeric coercion, escapes, dotted-key alternatives or trimming inside the value. Preserve unrelated metadata such as `[layout]`. No other library is selectable in v0.3. Require both keys even for a catalog with no hooks.

| `[catalog].faro` | `[libs].std` | File headers | v0.3 result |
|---|---|---|---|
| `"0.3"` | `"0.3"` | All omitted, all `faro 0.3` or any mixture of those two | Accept the version tuple. Validate the entire input under v0.3. |
| Either or both assignments absent, including an absent section | As applicable | Any, even all explicit | `E_VERSION_REQUIRED` for each missing selector. Headers cannot supply a manifest value. |
| `"0.2"`, `"0.1"` or `"0.4"` | Same version or `"0.3"` | Any | `E_UNSUPPORTED_FARO_VERSION`. Also diagnose an unsupported library independently. Use the matching toolchain or migrate the whole catalog. |
| `"0.3"` | `"0.2"` or `"0.4"` | Any | `E_UNSUPPORTED_STD_VERSION`. Migrate the library calls and select the bundled library. |
| `"0.3.0"`, `"0.3.1"`, `"0.3.01"` or another nonmatching string in either slot | As applicable | Any | The corresponding unsupported version error for each offending value, even if both match each other. This includes `"0.30"`, `"v0.3"` and ranges. |
| Duplicate, malformed or unquoted assignment in either slot | As applicable | Any | `E_VERSION_INVALID`. Repair the assignment. A repeated key fails even with equal values. An additional library key gives `E_UNSUPPORTED_LIBRARY`. |
| `"0.3"` | `"0.3"` | Any `faro 0.2`, `faro 0.4`, `faro 0.3.0` or other nonmatching numeric version | `E_UNSUPPORTED_FARO_VERSION` at each incompatible header, including in an unused or otherwise broken file. Reject the entire catalog. |
| `"0.3"` | `"0.3"` | Missing number after `faro`, quoted number, malformed or repeated leading header | `E_VERSION_INVALID`. Correct or omit the single header. A misplaced declaration after the namespace follows ordinary syntax diagnostics. |

Check authority and root containment before exposing any locations. Missing catalog discovery on an explicit disk load is `E_NO_CATALOG`. An unreadable manifest or inaccessible inventory is a load failure. Never treat either as an empty catalog. For a readable manifest, report version errors before file checks. For each selector check duplication and form before comparing values. Use the later key with the first related, the offending value, or the end of the relevant section (end of manifest for a missing section). For a bad header use the offending token or insertion point and relate the manifest selector if present. Apply [location and disclosure rules](#location-and-ordering-rules) with catalog-relative path first where there is no namespace. Check the header independently of successful body parsing. Preserve precise lexical or syntax errors during recovery.

An incompatible input is `INVALID` with **no** verification, expansion, proposal replay or catalog write. Name expected and observed versions where authorized. Keep repair diagnostics available. Never repair by changing only the version strings on a legacy catalog without completing the [migration checks](#coordinated-cutover).

### One decision for each snapshot

- Validate the exact [source inventory](#identity-and-reuse) for disk, discovery, cached disk entries, overlays and in-memory catalogs. Every discovery surface must mark an incompatible candidate unusable, including for a bad header. A manifest-only inspection can report the manifest result and **unchecked files**. It cannot certify compatibility. Check each catalog independently in a workspace. Reject a live diff, including via MCP or Studio, if either side is incompatible. Compare pre- and post-migration evidence offline.
- Merge unsaved additions, replacements, deletions and any manifest overlay before checking that revision. Recompute membership when the root changes. A corrected overlay can restore analysis of that revision alone. Closing it restores disk diagnostics. A failed refresh must withdraw previous successes. [Standalone files](../../crates/faro_engine/src/catalog/overlay.rs#L359) outside a catalog and genuinely synthetic [scratch catalogs](../../crates/faro_engine/src/catalog/mod.rs#L210) receive a synthetic `0.3` pair, disclosed as such. Apply the same header rules to every source. A scratch copy of an existing catalog, including what-if, retains its actual manifest and errors. A bad or removed manifest cannot turn a managed workspace into scratch input.
- Include [parse and format commands](../../crates/faro_cli/src/cmd_core.rs#L523), IDE formatting and op-line consumers in the version check. Preflight affected catalog versions before writing any file. Standalone syntax checks of fragments establish only syntax under the stated version. They cannot authorize a catalog edit. Test the matrix cold and warm, reversing traversal order. Switch only `std`, add a legacy file to a valid catalog and repair it unsaved. Compare codes, affected paths and spans, status and absence of stale results across all equivalent revisions.

### Caches and saved work

Start v0.3 with **no v0.2 proof reuse**, including where every header is absent and effective values appear identical. Invalidate parsed files, expansions, dependency indexes, resident sessions, baseline and variant evidence, diagnostics and rendered artifacts from an earlier or unidentifiable version. Regenerate on the validated snapshot. Within v0.3 apply [identity and reuse](#identity-and-reuse), including the exact language, library and implementation identities. An implementation change can require recomputation with unchanged selectors. Adding a valid redundant header refreshes locations and stales pending edits even when evidence is reusable.

The [shipping proposal schema](../../crates/faro_engine/src/query/propose/mod.rs#L47) and [reader](../../crates/faro_engine/src/query/propose/store.rs#L551) cannot establish the new review contract. Use proposal schema **2** for new records, including the pair and [complete review inputs](#pending-proposals-and-replay). This change does not renumber binding files, extractor facts or independent packet schemas.

| Record | Inspection and action |
|---|---|
| v0.2 schema 1, any decision state | Retain unchanged as authorized, read-only history. Identify a formerly pending record as incompatible. Preserve its ID and original status. No live reconstruction, rejection, approval, conversion, reused receipt or automatic resubmission. |
| Missing, unknown or malformed schema, or schema 2 with missing or unsupported version information | Mark unusable. Never interpret old fields as new evidence. Reserve the ID even when only the filename can be trusted. |
| Supported schema 2 for the current pair | Apply all ordinary [replay checks](#pending-proposals-and-replay). Any source change gives `E_STALE_BASE` at comparison. Changed verification inputs alone give `E_EVIDENCE_MISMATCH`. |

For the first two rows return `E_PROPOSAL_INVALID` on attempted use, identifying the record and incompatible version or missing evidence where visible. Apply authorization first. Do not let one incompatible record hide valid entries in a mixed directory. Include historical IDs in [allocation](../../crates/faro_engine/src/query/propose/store.rs#L209). Verify unchanged record and source bytes on refusal across list, show, packet, render, diff and decisions. Re-author on migrated disk sources under a fresh ID, with current ownership, complete impact, proof and review. Prior what-if tokens and cached fixes cannot be promoted. This history exception to normal stale-record rejection applies only to incompatible records.

## Migration and tooling observations

The [v0.2 formatter](../../crates/faro_syntax/src/fmt/decls.rs#L466) emits generator parentheses unconditionally. The [parser](../../crates/faro_syntax/src/syntax/parser/decls.rs#L208) and [op-line parser](../../crates/faro_syntax/src/syntax/opline.rs#L197) require them. [Macro lookahead](../../crates/faro_syntax/src/syntax/parser/mod.rs#L274), [state-set lookahead](../../crates/faro_syntax/src/syntax/parser/ports_machines.rs#L356) and [invariant probing](../../crates/faro_syntax/src/syntax/parser/decls.rs#L151) already scan beyond a fixed token pair. Do not rely on a blanket LL(2) claim.

The four catalogs illustrate migrations. The following lines are focused excerpts, using their surrounding declarations. All unchanged families in the audit retain their placement. A syntax-only rewrite must still receive semantic review where the audit identifies new checks or previously ignored inputs.

| Catalog | Before | After or unchanged decision |
|---|---|---|
| [Acme events](../../examples/acme-platform/.faro/app/pipeline/events.faro#L28) | `pub @message TelemetryDlq(delivery: at_least_once, …)` | Put all settings and direct opt-in above `pub @message TelemetryDlq`. Keep typed body. Review newly visible delivery gap. |
| [Webhook](../../examples/webhook-showcase/.faro/app/payments/webhooks.faro#L14) | `pub @webhook PspSettlementWebhook(signature: hmac_sha256, …)` | Move settings to prefix on `pub @webhook PspSettlementWebhook`. See the [complete webhook control](#generators). Preserve signature and replay error branches. |
| [Settlement](../../examples/webhook-showcase/.faro/app/payments/settlement.faro#L68) | `@tx_rw(settlement_db.dedup_claims, lock: dedup_lock, env_err: 'DbUnavailable')` | Unchanged, likewise `@tx_ro`. Declaration effects remain bracketed. |
| [Checkout](../../examples/acme-platform/.faro/app/commerce/checkout.faro#L177) | `@idempotent_external(…, env_from: […], idem_key: […], relaxed_by: […])` | Keep `psp`, `writes`, `env_err`. Move `env_from`, renamed `idempotent_by` and direct `relaxed_by` to the port. Require separate author review before adding `retry_effect`. |
| [Outbox](../../examples/acme-platform/.faro/app/commerce/checkout.faro#L274) | `@reconcile_outbox(…, relaxed_by: [wal], transforms: […] => ReconciliationPending)` | Keep table, lock and mapping. Put `[relaxed_by: [wal]]` below the decorator and above the port. |
| [Lease](../../examples/acme-platform/.faro/app/commerce/checkout.faro#L126) | `machine HoldLifecycle = two_phase_lease(per: …, stored_in: …, absent: …, …, unless_relaxed_by: […])` | Move four machine settings to a prefix. Preserve the four operation and event operands as shown below. |
| [IAM](../../examples/iam-showcase/.faro/app/security/iam.faro#L183) | `[effects: [external(smtp_provider)], idempotent: [user_id]]` | After intent review use `[external: [smtp_provider], idempotent_by: [user_id]]`. Review consent separately. Retain property helper arguments and transaction retry. |
| [Self-model](../../examples/faro-self/.faro/faro/host.faro#L24) | `consistency: strong(relaxed_by: cache_local_memory)` | Keep direct gated spelling. Show absence of operational consistency coverage. Review `cleanup_via` and check actual discharge ports. |

Replace the lease declaration inside `component inventory` with this one.

```faro
[
  per: commerce_db.inventory_holds.order_id,
  stored_in: commerce_db.inventory_holds.status,
  absent: 'None',
  unless_relaxed_by: [hold_ttl_exceeds_checkout_sla],
]
machine HoldLifecycle = two_phase_lease(
  reserve: reserveStock(empty_err: 'OutOfStock', dup_err: 'DuplicateOrderHold'),
  commit: commitStock(expired_err: 'HoldExpired'),
  release: releaseStock,
  ttl_event: hold_ttl_expired,
)
```

### Mechanical edits and author review

Apply the following distinction to source, embedded fixtures, op-lines and tutorials. Keep an authorized copy of the exact old input, expanded declarations, diagnostics, claims, assumptions, bounds, vacuity results and generated SQL. Work on a separate candidate. Compare changes before introducing optional shared sets.

- **Mechanical candidates.** Stage the paired manifests and existing headers together. Move each already valid generator setting to a single prefix, preserving order, comments, payload and visibility. Normalize empty generator parentheses. Relocate the indicated decorator and lease fields to their actual owners. Retain the operands of transaction decorators and property calls. Add parentheses to a bare retry assignment. Compare the resolved hooks, generated members and effective operations before accepting even these moves. A version bump alone never establishes parity.
- **Stop for review.** Require evidence of the intended binding before adding a missing standard hook import, changing an alias or disambiguating an intrinsic. Compare structural owners of coincident generated and authored names. Recheck aliased lock references and explicit effects alongside implicit atomic pairs. Never silently collapse repeated acquisitions or releases. Recheck all destinations, including unused definitions, narrowed bounds, payload projections, exclusions, property row shapes, environment guards and formerly merged or ignored fields. Any duplicate, scalar opt-in, invalid limit or bare optimistic value needs correction at its owner. Reject moved fields left in old positions with `E_RETIRED_FIELD`. Reject an unparenthesized retry edit with `E_OP_PARSE`. Keep the specific [diagnostics](#invalid-input-matrix) for other failures.
- **Review effects and assumptions separately.** Never infer `retry_effect`, `external_failure` or `dead_letter_failure` from a name, old verdict or positive list. Compare applied and unapplied timeouts, different ordered keys, same-actor retries versus fresh calls and inactive gates. Repeat [sensitivity comparisons](#lifting-an-assumption) with the full claim inventory. Restore genuine error paths or obtain explicit, justified consent at the exact operation. Keep unsupported requirements attached to their owners. Neither a formatter nor a migration tool may silently add a premise, weaken a claim, move enforcement or change a schema constraint.

**ACME generated calls.** The [bus generator](../../crates/faro_engine/src/expand/macros_bus.rs#L344) gives `ack`, `nack` and `dead_letter` zero parameters. The [v0.2 step checker](../../crates/faro_engine/src/check/e2_interval/flows.rs#L133) can skip comparison for unmatched actuals. Preserve the generated signatures. Validate every step argument against its final port, including generated ports. Bind named arguments by exact parameter name and positional arguments to the next unbound parameter in declaration order. Reject each unknown name or excess positional argument with `E_ARGUMENT_UNKNOWN` at that label or argument. Reject a second binding with `E_ARGUMENT_DUPLICATE` at the second argument, related to the first. Relate the declared signature or generating invocation. Keep `E_UNMAPPED_INPUT` for absent required inputs.

In the [worker](../../examples/acme-platform/.faro/app/pipeline/workers.faro#L191), after the independent version and declaration repairs, retaining the old calls must give six `E_ARGUMENT_UNKNOWN` errors at five sites. Each of `s5_ack_bus`, `d1_ack_duplicate`, `c4_ack_after_write` and `c6_nack_bus` supplies `event_id`. `c5_send_dlq` supplies `msg` and `reason`. The resulting input is `INVALID`. In contrast `publish(msg: …)` has a real operand. Review the intended slot correlation and dead-letter data before changing any calls. A zero-argument call can express only the generated operation. Where the intended data transfer matters, model it explicitly or withhold the dependent claim. A successful discharge or `'FrameDeadLettered'` return cannot establish it.

**Other high-impact sites.** Compare duplicate-value inserts and DDL before deciding whether the two [checkout](../../examples/acme-platform/.faro/app/commerce/checkout.faro#L41) `order_id` flags and [token](../../examples/acme-platform/.faro/app/security/tokens.faro#L36) `family_ref` flag mean `unique`. Retain controls for both possible decisions. Trace all five ACME and two self-model `cleanup_via` annotations to actual discharges, transformations and leaks. Check [pager](../../examples/acme-platform/.faro/app/security/audit.faro#L54), [revocation](../../examples/acme-platform/.faro/app/security/tokens.faro#L186) and [solver recycling](../../examples/faro-self/.faro/faro/engine.faro#L106) operations with empty environment channels. Each fails `E_EXTERNAL_WITHOUT_ENV` until repaired. Relate the resulting error handling to `allow_open_on_err` and preserve post-commit crash checks. Review the [self-model approval flow](../../examples/faro-self/.faro/faro/host.faro#L733), including its `force` input, against the new rejection, evidence and publication rules.

### Editing and strict parsing

- Preserve single-line `add`, `set` and `del`, containment paths and flat step labels. Example in B, `add @message Another(relaxed_by: [broker_durable]) { payload: OrderCreatedEvent }` becomes `add [relaxed_by: [broker_durable]] @message Another { payload: OrderCreatedEvent }`. The prefix now supplies the effective generator settings. `set f.s.retry = (on: ['Busy'], max_attempts: 3)` keeps the required pair and can use `(on: ['Busy'], ...budget(n: 3))` where the budget set is visible. The [Rust parser](../../crates/faro_syntax/src/syntax/opline.rs#L509) and [strict parser](../../tools/faro_ref/faro_strict_parse.py#L1694) even accept bare `set f.s.retry = on: ['Busy']` today. Require parentheses in the v0.3 spelling. [Op-line cases](../../crates/faro_syntax/tests/v02_opline_and_fmt.rs#L11) distinguish parser acceptance from patch authorization.
- [Flow edits](../../crates/faro_engine/src/query/patch/set_top.rs#L372) route `enforces` to brackets and concurrency fields to the body. Pattern machine edits currently target arguments. Moving a field changes its owner. Apply the [policy op-lines](#policy-op-lines) and [approval checks](#pending-proposals-and-replay) to direct, shared and generated cases.
- The [strict oracle](../../tools/faro_ref/faro_strict_parse.py#L1810) reads the v0.2 document. Its [generator](../../tools/faro_ref/faro_strict_parse.py#L579) and [attribute](../../tools/faro_ref/faro_strict_parse.py#L1323) productions cannot recognize omitted generator parentheses or called spreads. Neither front end knows top-level `attrs`. A qualified bare spread can parse today as a field path without set semantics. [Simple and grouped aliases](../../crates/faro_syntax/src/syntax/parser/decls.rs#L51) already parse, including an empty group in Rust despite v0.2 EBNF. [Expansion](../../crates/faro_engine/src/expand/file.rs#L65) inserts use bindings into a map and [E0](../../crates/faro_engine/src/check/e0_resolve/collect.rs#L579) checks namespace existence, insufficient for set identity or collisions.
- The shared [TextMate grammar](../../editors/grammars/faro.tmLanguage.json#L58) recognizes generic qualified macros and identifier-like tags. It has no contextual set declaration, parameter or spread-call classification. [IDE suggestions](../../crates/faro_engine/src/ide/completion/scan.rs#L26) include legacy forms. Coloring cannot establish validity. Review strict inputs, op-lines, formatter, IDE and downstream examples together at the [coordinated cutover](../roadmap/roadmap.md#coordinated-v03-cutover). No permanent second grammar.

### Profile stress case

The [future profile sketch](../architecture/technology-profiles.md#configuration-and-requirements) uses `profile: kafka(version: '4.1', partitions: 3, replication_factor: 3)`. The [shipping tag lexer](../../crates/faro_syntax/src/syntax/lexer.rs#L261) rejects `'4.1'`. As a grammar control use `profile: kafka(version: "4.1", partitions: 3, replication_factor: 3)`. This is one setting with a nested call owning three arguments including both topology settings. It is an unknown message key in v0.3. Neither spelling selects a Kafka model. Keep the product identifier out of the keyword set and distinguish product version from model version.

[ADR 002](../architecture/decisions/002-arguments-and-attributes.md) governs placement. [ADRs 003–005](../architecture/decisions/README.md) keep registered profiles separate from requirements, physical identity and kernel-owned schedules. [ADR 006](../architecture/decisions/006-proof-coverage.md) and the [verification guide](../architecture/verification-philosophy.md) require scoped coverage and honest limits. [ADR 007](../architecture/decisions/007-extraction-and-semantics.md) separates future extracted facts from model verification. No syntax here introduces execution, a plugin interface or host-side verification.

## Coordinated cutover

Keep the shipping pair on `main` throughout staging. The [M7 record](../roadmap/progress.md#1-snapshot) is historical evidence. The source inventory here uses Faro `092f31d` and Studio `0e25b7c`. Re-establish and record a green v0.2 pair with exact revisions, tool versions, options, inputs and outputs before moving the release gates. Preserve that pair for recovery. Use the [integration branch](../roadmap/roadmap.md#coordinated-v03-cutover) and a matching Studio candidate. Each implementation slice must remain buildable and pass its applicable gates.

### Catalog outcomes

The [current gate](../../tools/ci/verify_gates.py#L44) expects success and zero warnings from every example. That would reject accurate disclosure of unsupported guarantees. The [current vacuity pass](../../crates/faro_engine/src/check/e3/vacuity.rs#L23) selects only proved flows. That could hide a dropped obligation when a whole result becomes unknown. Replace both shortcuts at the candidate switch.

Keep these **22 distinct invariant identities** across the 17 files, including both generated checks. Preserve each original enforcing entry, trigger and peer selection, even where an invariant is counted once across several entries. Names below are abbreviated only within their catalog. Each row describes the required positive controls and changes to check after reviewed migration.

| Catalog | Invariants to retain and exercise | Required contrasts |
|---|---|---|
| [ACME](../../examples/acme-platform/) · 9 files, 9 checks | `no_double_charge`, `no_double_refund`, `no_unhandled_actor_obligations`, `order_settlement_conservation`, `single_commit_per_epoch`, `compromised_family_revoked_on_replay`, `no_leaked_breach_obligations`, `at_most_one_warehouse_write`, `RawTelemetry::NoSilentDrop` | Preserve checkout and refund, refresh and worker paths. Vary payment retry keys, expiry, compensation and dispatch. All three [delivery requirements](../../examples/acme-platform/.faro/app/pipeline/events.faro#L28) remain `UNKNOWN(unsupported_semantics)`, two `at_least_once` and one `at_most_once` on `BackpressureSignal`. All three are unordered. Unsupported DLQ transfer or failure remains separate. |
| [Self-model](../../examples/faro-self/) · 5 files, 8 checks | `no_leaked_solver_frames`, `bounded_solver_depth`, `solver_stack_conservation`, `stateless_what_if_isolation`, `single_cache_commit_per_digest`, `cache_conservation`, `single_proposal_decision`, `proposal_decision_conservation` | Contrast solver cleanup, discarded scratch state, cache mutation and racing decisions. Show effective KV settings and unknown stale-read behavior where required. Keep [bindings](../../examples/faro-self/.faro/bindings/rust.yaml) current for all eight checks. |
| [IAM](../../examples/iam-showcase/) · 1 file, 3 checks | `rotation_atomically_revokes_and_queues`, `at_most_one_rotation_per_stamp`, `no_leaked_notification` | Retain rotation and drain interaction, default isolation, commit ambiguity and crashes. Drop the stamp guard or move enqueue beyond commit for failures. Contrast SMTP outside both scopes, inside a transaction (`W_EXTERNAL_IO_IN_TXN`) and under lock (`E_LOCK_HELD_ACROSS_EXTERNAL_IO`). |
| [Webhook](../../examples/webhook-showcase/) · 2 files, 2 checks | `at_most_one_settlement`, `PspSettlementWebhook::NoSilentDrop` | Keep duplicate delivery, claim failure, rejection, acknowledgement and release paths. Bypass the claim for a duplicate write. Compare verifier tags with and without a replay window. Do not infer timed expiry or automatic deduplication. |

**Whole-catalog controls.** Retain the requested keys for ACME's `charge`, `refundPayment`, `releaseStock`, `persistConfirmed`, `applyCooldown`, `releaseClaim`, `markPoisoned`, `recordReplayIncident` and `revokeCompromisedFamily`, the self-model's `storeCache`, IAM's `mark_sent` and `send_password_changed_email` and the webhook's `release_claim` in the migration comparisons. In the generic model without complete key and effect tracking, expect `W_UNKNOWN_VERDICT` and `UNKNOWN(unsupported_semantics)` for each such idempotence requirement. Neither assumed suppression nor an invariant about one bounded counter proves the general requirement. With those requirements and no independent violations the valid IAM, self-model and webhook controls each aggregate to `UNKNOWN`. Preserve every independent gap when a witness changes the aggregate to `VIOLATED`.

#### ACME checkout before and after repair

1. **Incomplete migration.** Retaining the [five incompatible worker calls](#mechanical-edits-and-author-review) or another invalid legacy form gives `INVALID`. Do not assign a model verdict to that catalog.
2. **Valid migration with the original handler.** Resolve unrelated input errors while retaining the [timeout modifier](../../examples/acme-platform/.faro/app/commerce/checkout.faro#L192), retry, decline handler, obligations and triggers. Require `VIOLATED` with the witness below. Preserve the independent delivery and idempotence unknowns.
3. **Reviewed repair.** Require evidence that the revised handler resolves or validly hands off the outstanding obligation on this path. Check both timeout alternatives, including a possible applied debit. Never discharge solely because a later attempt declined. Rerun the complete candidate. The aggregate remains `VIOLATED` if any established failure remains, otherwise `UNKNOWN` with the retained unresolved claims. Keep the failing variant as a regression. If the example retains that failure deliberately, provide a separately labeled positive control for the invariant and its mutation.

Use the [mixed-effect rules](#consent-for-a-specific-effect) with known local rollback active. Within the [two-actor bound](../../examples/acme-platform/.faro/app/commerce/checkout.faro#L339), run one checkout without interference, crash or expiry. Take successful authentication for a verified `'STANDARD'` actor, no perks discount, zero promotion and a [positive cart](../../examples/acme-platform/.faro/app/commerce/pricing.faro#L27) with subtotal and total both 100. Reserve successfully. The hold is Held and `StockObligation` is active.

- On the first charge, select `'GatewayTimeout'` with **no** remote debit and no local application. The authored error creates `ChargeObligation` before retry even on this branch. Payment remains Uncharged.
- Retry with the same inputs while Held. There is no applied debit to suppress. The [decline transition](../../examples/acme-platform/.faro/app/commerce/checkout.faro#L169) allows `'CardDeclined'`. The [handler](../../examples/acme-platform/.faro/app/commerce/checkout.faro#L391) jumps directly to `c1_release_stock`. [Successful release](../../examples/acme-platform/.faro/app/commerce/checkout.faro#L154) clears only `StockObligation`.
- No `c2_refund_payment` ran, so its outcome matches neither tag in the [condition](../../examples/acme-platform/.faro/app/commerce/checkout.faro#L434). Take the [else branch](../../crates/faro_engine/src/check/e3/explore/eval_pred.rs#L253) to `'CheckoutAborted'`. At exit the open [flow obligation](../../examples/acme-platform/.faro/app/commerce/checkout.faro#L80) violates `no_unhandled_actor_obligations` (`E_INVARIANT_VIOLATED`) and independently triggers `E_OBLIGATION_LEAK`. No error exemption applies to `ChargeObligation`.

This branch needs neither an inferred remote application nor a merged counter transition. As a contrast, declining on the first attempt with no preceding timeout creates no charge obligation. Releasing stock on that path leaves neither obligation open.

#### Release evidence

Before accepting a migrated fixture, independently review its exact expected claim inventory, outcomes and changes against this table and the [audit](#field-audit). Pin by catalog, revision, owner, claim, trigger, entry direction, effective assumptions, bounds and solver configuration. Require exact agreement on validation, command status, aggregate, individual verdicts, reasons, warning and error codes and locations, coverage, witnesses and mutation results. Keep full machine-readable output. A missing result, unexplained warning, changed reason, lost claim, unexpected success or newly exposed violation blocks the candidate until investigated and corrected or explicitly reviewed as a changed expectation. No blanket allowance for unknown, arbitrary nonzero exit or regenerated expectations from the same run.

Run separate **proved, nonvacuous controls** for all 22 identities. Where an independent invariant can be proved under the same model, check it separately from unresolved claims. Where its proof depends on missing behavior, keep the full result unresolved and supply a separately labeled, reviewed bounded control retaining the property and its trigger. Explain every scope or model difference. Require a reached trigger, a completed positive result and a named mutant with a valid witness breaking that invariant for each identity, 9 + 8 + 3 + 2. No skipped, capped, untriggered or surviving case counts. A control never upgrades its parent catalog. Keep clean whole-proof successes as well, including the first-spec tutorial, and a negative witness with independent unknowns such as the [dispatched variation](#a-dispatched-message).

Replay each proposed kill in the mutated model under the original options and assumptions except for the declared mutation. Validate each step, remaining preconditions, guards, state bounds, effects and trigger up to a witnessed failure of the named invariant. The [filtered search](../../crates/faro_engine/src/check/e3/explore/actor.rs#L272) can skip precondition checks. For example, skipping the hold step does not authorize charging with an unmet Held precondition. An invalid path, a separate precondition failure, another violated property or an inconclusive replay earns no kill. Require another admissible witness or fail that control.

### Ownership and evidence

These are release responsibilities. Bring each dependent surface forward to the switch where its old inputs would first fail.

| Owner | Required transition and checks |
|---|---|
| M9 · syntax and core | Stage the v0.3 parser, formatter, op-lines and version gate with the independent [strict parser](../../tools/faro_ref/faro_strict_parse.py#L1810). Keep the active v0.2 oracle on `03` until the matching compiler and fixtures switch. At the switch select **this document** (`04`) explicitly for v0.3. Replace the old §6 heading heuristic. Inventory every Faro fence by file, fragment or enclosing context and expected success or failure, including the machine member and acyclic duplicate diamond. Check cycles separately. Extract and exercise the op-line table and inline cases separately. Fail on missing, unclassified or empty suites. Port the inherited 46 document items and 18 op-lines to equivalent positive or retirement controls, preserving the original v0.2 document. |
| M9 · resolution and expansion | Run Rust and strict syntax acceptance and rejection pairs. Check parse → format → parse, idempotent bytes, comments and locations, ordered operands, aliases, defaults, duplicate and limit diagnostics. Compare inline and composed settings, generated identities, fault choices and claims, allowing only explained source and ownership differences. Exercise the version matrix through [disk](../../crates/faro_engine/tests/v02_expand_e0_e1.rs#L71), [IDE and overlay](../../crates/faro_engine/tests/v02_query_deep_coverage_j.rs#L924), scratch and discovery tests. |
| M10 · libraries and fixtures | Coordinate `std::patterns`, `std::props`, `std::bus`, `std::http`, engine checks, the four catalogs, [regressions](../../crates/faro_engine/tests/), syntax and CLI fixtures, benchmarks and embedded [guide](../../crates/faro_engine/src/query/guide/content.rs). Compare every audit pair including generated children and invalid values. Track all 193 historical example items through moves and replacements. Check the [live z3 probe](../../tools/ci/verify_gates.py#L83) with both selectors, migrated header and `[pure]`. Require its established parity contradiction (`E_CONTRACT_MISMATCH`), never a version or parsing failure. |
| M10 · offline evaluation | Migrate the three [Trial 1 specs](../../tools/v01_eval/authoring/specs/) and matching Studio copies together. Review legacy idempotence in reaper, outbox and payouts, and both payout external effects. Recheck strict syntax, format, live z3, sensitivity, vacuity, bug-specific evidence, blind recall and measured cost. Update [scoring](../../tools/v01_eval/score_authoring.py#L228) to distinguish invalid input from an actual witness with independent gaps. Preserve snapshots, blind transcripts and frozen Trial 2A–2D prompts, digests and runs. Verify all 96 trajectories and six oracles offline. Test newly generated prompts separately. Never overwrite historical evidence or human review. |
| M11 · CLI, MCP and IDE | Align exposed versions, guide, help, schema consumers and examples. Exercise valid and retired op-lines through parse, patch, what-if, promotion, proposals and review. Compare line and JSON, diff, sensitivity, render, slice and packet for binding versus viewer scope, alias changes, assumption overrides, restricted evidence, replay, cache refresh and mixed verdicts. Verify LSP diagnostics, completion, hover, navigation, semantic tokens and formatting during edits. Sync the shared [TextMate grammar](../../editors/grammars/) with Learn and Rider for contextual `attrs`, qualified hooks, called spreads, comments and retired forms. |
| M11 · Learn | Migrate all four [snippet catalogs](../../learn/snippets/), embeds, tutorials, reference pages and op-lines. Keep `first-spec` proved. In `payment-saga` review external effects including the escalation port's absent channel, retry consent and keys. Preserve both bounded invariant controls alongside any unresolved requirements. Both buggy examples must witness `E_INVARIANT_VIOLATED`. Check exact outcomes in the [snippet verifier](../../learn/scripts/verify_snippets.py) and both [verification](../../.github/workflows/verify-snippets.yml) and [publication](../../.github/workflows/docs.yml) workflows. |
| M11 · Studio | Test the same engine revisions through project creation, skeletons, discovery, manifest edits, multi-catalog sessions, projections, API and UI. Compare current locations, restricted origins, effective settings, verdicts, proposal history, ownership, approval failures and separate conformance status. Sync Trial 1 sources byte-for-byte, regenerate review views, and compare C#, Rust and TypeScript IAM fixtures, bindings and drift mutations. Verify bundled grammars, agent integrations and live IDE clients. Keep engine decisions in Faro and private artifacts in Studio. |

**Switch and recovery.** Keep an internally consistent active set at every green boundary. Switch compiler, library, CLI, oracle and spec input, manifests, headers, fixtures, gate expectations, snippets, grammars and dependent clients together. Remove temporary staging paths before release. Never ship a fallback v0.2 parser. Preserve [repository gates](../roadmap/roadmap.md#2-definition-of-done-every-milestone), including `make ci` per slice and `make verify-gates`, `make verify-eval`, `make docs`, `make jetbrains-plugin` and `make bench` on the candidate. Exercise solver-present and absent cases. Run `make verify-determinism` with the reviewed command outcomes in [manifest generation](../../tools/ci/verify_gates.py#L344). Preserve all 17 historical output checks and compare repeated native and Linux bytes, including new evidence. Keep private absolute paths out of portable results. Require positive bound ports and all eight self-model invariant bindings. Run Studio `ci-all`, `plugins-check`, `jetbrains-plugin` and `test-conformance-csharp` from the matching sibling.

Do not merge or publish until the complete pair passes. Example changes on `main` can deploy Learn. On failure retain the last green pair and its site, isolate candidate data and fix the failing surface before rerunning all affected and release checks. If publication has begun, restore the compatible binaries, documentation and clients together. Reopen legacy data only from the preserved snapshot under the matching tools. Preserve newer edits and histories separately for reconciliation. Never downgrade a live migrated workspace, replay old approvals or restore an unverified cache.

The [release priorities](../roadmap/known-issues-later.md#release-priorities) apply before this switch can ship. M12 extends reporting and coverage. It cannot postpone an unsound pass, invalid witness, hidden assumption or unsafe review path.

## Decisions and remaining risks

| Question | M8 choice and trade-off |
|---|---|
| Reserve `attrs` everywhere or recognize it contextually? | Top-level contextual recognition keeps existing identifiers. The cost is explicit lookahead at the declaration boundary. |
| Limit spreads to brackets or include policy-bearing bodies and retry? | Include `concurrency` and `retry` to support reusable budgets. Keep ordinary invocation arguments closed to splicing. |
| Keep all macro inputs together or separate construction from policy? | Preserve operands that identify generated operations, resources and outcomes. Move settings and claims to brackets, expose consent directly and omit empty generator parentheses canonically. |
| One attempt limit or destination-specific bounds? | Retain 1–16 and 1–255. A uniform ceiling would reject previously meaningful retries. Validate at both destinations. |
| Count acknowledgement, completion or dispatch? | Dispatch and partition-relative first dispatch isolate transport requirements. Later effects and redelivery order need separate claims. |
| Treat bare optimistic values as implicit opt-in or reject? | Reject. Retain a visible pessimistic fallback only for valid inactive premises. Require explicit active consent for retry suppression and infallibility, with matching keys for suppression. Keep crashes subject to leak checks. |
| Accept legacy aliases or close target vocabularies? | Diagnose ambiguous legacy spellings and review intent. A mechanical alias can introduce a new proof assumption, emitted constraint or I/O check. |
| One binding table or separate short names per kind? | Require explicit library bindings or full paths and reject local collisions and competing accessible routes. Some imports need aliases, but resolution is independent of traversal order. |
| What if two absolute names print alike? | Keep namespace boundaries and owner chains. Reject ambiguous references and edit selectors. |
| Check only the final target or every hop? | Check every hop. Private helpers remain composable with restricted origins. Exposed types and resources must be accessible across the exported audience. |
| Infer consent or name the exact effect? | Require a local effect and explicit matching operands. The repetition ensures a shared edit cannot silently authorize a different target. |
| Use one premise set per entry or per flow? | Use each flow's premises and respect local exclusions. Require common permission for joint events. Mixed checks may need an explicit unsupported result. |
| How does lifting change consent? | Deactivate selected identities in scratch. Preserve grants, requirements and triggers for comparison. |
| Can one port take the same lock twice? | Reject repeated effects and overlap with an implicit pair. Separate nested calls retain reentrancy semantics. |
| General expressions or scalar bindings? | Limit policy parameters to Boolean and signed 128-bit integer values, with optional closed integer bounds. Use literal defaults and named actuals. Explicit calls distinguish a defaulted invocation from a fixed set. |
| Merge repeated settings or reject collisions? | Reject duplicate effective keys, including generated fields. This can require rewriting a decorator composition. It prevents silent list and default changes. |
| Depth alone or total work too? | Bound both per-root and catalog work as well as depth. Count even unused definitions and repeated occurrences for reproducible limits independent of caching. |
| Replace whole calls or select a specific argument? | Select the written site, spread and formal explicitly. Extra grammar avoids rewriting unrelated settings. A shared change needs full authorized impact review. |
| Recompute every proof or compare inputs per claim? | Compare per claim to spare independent consumers. Establish the complete dependency set or conservatively compare the whole model or recompute. |
| Rebase source-only changes or require an exact snapshot? | Require a fresh proposal on any source change. More reviews preserve the binding between approval, ownership and the actual write. |
| Permit forced approval of a violation? | Block it, including on the CLI. Accepting a valid unknown requires explicit authorization and no violation. |
| Accept language or standard library patch spellings? | Require the exact `0.3` pair. Keep headers optional and distinguish implementation versions in evidence. Existing patch selectors require migration. |
| Upgrade saved reviews or retain history? | Keep older records read-only and require fresh proposals. Start cold at cutover. The extra review avoids guessing former ownership or verification inputs. |
| Require every example to report an unqualified success? | Pin exact claim outcomes and retain separate positive controls for all 22 invariant identities. The additional evidence keeps unresolved claims visible. |
| Wait for M12 to correct soundness defects? | Block unsafe conclusions in v0.3. Require scoped uncertainty for unsupported behavior. Expand reporting and fidelity separately. |
