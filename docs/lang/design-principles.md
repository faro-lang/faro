# Faro language design principles

A reader should be able to answer three questions from a declaration and its references. What does the application require? Which settings did the author choose? Where did the effective values come from?

These principles guide language changes across versions. The [v0.2 specification](03-faro-v0.2-syntax-spec.md) describes the current baseline. The sketches below illustrate [M8 design decisions](../roadmap/milestones/m8.md). They are not v0.2 input. The [locked v0.3 specification](04-faro-v0.3-syntax-spec.md) defines the grammar and diagnostics.

## Put information where the reader expects it

| Form | Meaning | Example |
|---|---|---|
| `()` | Inputs to the immediately preceding construct | `get_user(id: Uuid)`, `events(attempts: 5)` |
| `[]` on a declaration | Configuration, behavioral constraints and required guarantees | `[delivery: at_least_once]` |
| `{}` | Structure or behavior | A message payload or flow body |
| `@` | A library decorator or declaration | `@message OrderCreated` |
| `...` in an attribute list | Expand a named set of attributes at this site | `[...Policies::standard_database]` |

A generator without arguments may omit parentheses. Moving a declaration property into parentheses for convenience makes it harder to distinguish invocation inputs from policy. The convention also applies inside an attribute. In the future expression `profile: postgres(version: 18)`, the version belongs to the selected profile. See [ADR 002](../architecture/decisions/002-arguments-and-attributes.md).

## Make policy reuse explicit

```faro
namespace App::Platform::Policies

pub attrs reliable_events(attempts: Int = 3) = [
    delivery: at_least_once,
    max_attempts: attempts
]
```

```faro
namespace App::Orders

use App::Platform::Policies::reliable_events as events

relaxations {
    broker_durable: "Acknowledged publishes survive broker failover."
}

attrs order_events = [
    ...events(attempts: 5),
    per: payload.order_id
]

[
    ...order_events,
    relaxed_by: [broker_durable]
]
@message OrderCreated {
    payload: OrderCreatedEvent
}
```

The payload type is assumed to define `order_id`. The consumer opts into durability directly. Sharing `order_events` cannot supply that consent, even through a nested call or default. The delivery field expresses a requirement. A tool that cannot check it must expose that limitation. See [ADR 008](../architecture/decisions/008-explicit-assumption-ownership.md).

A reader can follow `order_events` to the local grouping rule and the shared delivery policy. The author of the shared set exposes one customization point. Adding another `delivery` beside the spread is an error, even if the two values agree. Expose a typed parameter or compose smaller sets when callers need a choice.

- Allow local, fully qualified, imported and aliased references. Fully qualified names work without an import and retain visibility checks. Allow bare imported attribute-set names specifically in spread position. This narrow exception to [v0.2 qualification](03-faro-v0.2-syntax-spec.md#L76) leaves ordinary item imports unchanged. Support grouped aliases and reject collisions. Preserve the author's spelling in formatting.
- Resolve ordinary names where the set is declared, supplied arguments where they are written and contextual paths against the target. For a payload without `order_id`, identify the affected message and the defining `per` clause.
- Expand at compile time. Reject cycles and bound expansion work. Never interpret a policy as executable code. [ADR 001](../architecture/decisions/001-named-attribute-sets.md) records the trade-offs.

## Make the expanded declaration inspectable

A human reviewing one file and an agent reading a small packet need the same account of effective behavior. Keep declared text, the expansion chain, explicit arguments, inherited defaults and source locations internally. Expose only origins visible in the selected scope. Indicate where the view is incomplete. Distinguish references affected by editing a shared default from those whose effective values change. In the example, changing the default from 3 to 4 leaves the explicit value 5 intact.

Formatting or choosing an alias should preserve meaning. A change to a policy that alters verification must be visible to dependency analysis, proof reuse and review tools. An inherited fixed field cannot be edited through a consumer. A proposal targeting a former inline value must fail if ownership changed, even when the proof remains reusable. [ADR 009](../architecture/decisions/009-semantic-identity-and-edit-ownership.md) defines the identity contracts. M8d specifies their comparisons.

## Keep the grammar small and the contract honest

Introduce a core construct when it solves a language-wide problem, as `attrs` does. Use ordinary identifiers and library expansion for technology names. A product version should not require a grammar revision.

For a proposed setting, ask whether the application can require the same observable property after replacing the technology. If so, define that property precisely in shared terms. Otherwise keep the mechanism in the [technology profile](../architecture/technology-profiles.md). A familiar name alone does not establish equivalent behavior across products.

A declared guarantee creates a verification obligation. Preserve assumptions, unsupported cases and bounds in the result. See [ADR 005](../architecture/decisions/005-configuration-and-guarantees.md) and [verification philosophy](../architecture/verification-philosophy.md).

## Review a language change

Show one complete use, its effective equivalent and a nearby invalid case. Explain how a reader finds the origin of each value, what happens to existing catalogs and which tools must change. Record architectural departures through the [decision process](../architecture/decisions/README.md). Keep version-specific grammar in the versioned specification.
