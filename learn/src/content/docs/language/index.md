---
title: Catalogs, Namespaces & Visibility
description: Organize multi-file .faro 0.2 catalogs with faro.toml, hierarchical namespaces, implicit internal visibility, Go-style qualification, @boundary views, and /// doc comments.
---

A Faro project is called a **catalog** — a directory containing a `faro.toml` manifest and one or more `.faro` source files under `.faro/`.

## Catalog Manifest (`faro.toml`)

Every catalog declares its name, language version (`"0.2"`), root folder, and standard library version:

[!code-toml[faro.toml](../../../../snippets/first-spec/faro.toml)]

## Hierarchical Namespaces & File Paths

Every `.faro` file starts with the version header (`faro 0.2`), optional `///` Markdown doc comments, and a `namespace` declaration:

```faro
faro 0.2

/// Checkout orchestrator verifying Auth tokens, reserving stock, charging PSP, and persisting orders.
namespace App::Commerce::Checkout
```

Under the default hierarchical layout, **namespace paths map 1:1 to lowercase file paths** inside `.faro/`:

| Namespace | File Path |
| :--- | :--- |
| `App::Coupons` | `.faro/app/coupons.faro` |
| `App::Security::Iam` | `.faro/app/security/iam.faro` |
| `App::Commerce::Checkout` | `.faro/app/commerce/checkout.faro` |
| `App::Security::Authentication::OAuth` | `.faro/app/security/authentication/oauth.faro` |
| `App::Security::Authentication` *(re-export hub)* | `.faro/app/security/authentication/mod.faro` |

If a file's `namespace` does not match its relative path, `E0` reports `E_NAMESPACE_PATH_MISMATCH`.

## Go-Style Imports & Standard Libraries

- **Cross-namespace imports** use Go-style qualification: every bare identifier belongs to the **current file**, and symbols from another file are always qualified via an `import` alias or full namespace path:
  ```faro
  import App::Payments::Webhooks as Webhooks
  import App::Security::Authentication as Auth
  ```
  Bare item imports (`import Ns::{item}`) are rejected with `E_BARE_ITEM_IMPORT`; `pub import Ns::{a, b}` is permitted strictly for public facade re-exports.
- **Standard library & macro imports** use `use`:
  ```faro
  use std::patterns::{tx_ro, tx_rw, two_phase_lease}
  use std::props::{bounded_counter, no_active_obligations}
  ```

## Encapsulation: Implicit `internal`, `pub` & `@boundary`

Omitting a visibility modifier defaults to **`internal`** (private to the declaring file/component; `faro fmt` strips redundant `internal` keywords):

- **`pub`**: Exported across all namespace boundaries.
- **`pub(parent)`** / **`pub(in App::Security)`**: Scoped visibility restricted to a parent or named namespace subtree.
- *(omitted)* (`internal`): Private to the declaring namespace. Cross-namespace references fail `E0` with `E_VISIBILITY_VIOLATION`.

### `@boundary` Redaction
When querying with `faro slice`, `faro packet`, or `faro render`, appending `@boundary` to any namespace target (e.g., `App::Commerce::Checkout@boundary`) projects **only the exported public contract surface** — stripping internal datastores, internal tables, private components, and internal flow bodies.

## `///` Markdown Documentation Comments

Exact three-slash `///` comments attach directly to the declaration below them (above any `[...]` / `@...` attributes and `pub` modifier), freeing `description` as a normal column or struct field name:

- Regular `//` comments, `////` section banners, and `/* ... */` block comments are non-semantic code trivia preserved losslessly by `faro fmt`.
- Orphaned `///` comments not followed by a declaration fail parsing with `E_UNATTACHED_DOC_COMMENT`.
- Semantic digests (`digest`) **ignore** doc comments and whitespace while CAS proposal checks still guard against concurrent text collisions.

## Next Steps

- Learn the neutral type system, `struct`, `Uuid`/`Fk<...>`, and nested relational schemas in [Types, Ranges & Schemas](/faro/language/types-and-schemas/).
