---
title: Catalogs, Namespaces & Visibility
description: Organize multi-file .faro catalogs with faro.toml, hierarchical namespaces, pub/internal encapsulation, @boundary views, and plain-language descriptions.
---

A Faro project is called a **catalog** — a directory containing a `faro.toml` manifest and one or more `.faro` source files under `.faro/`.

## Catalog Manifest (`faro.toml`)

Every catalog declares its name, language version, root folder, standard library version, and file layout style:

[!code-toml[faro.toml](../../../../snippets/first-spec/faro.toml)]

## Hierarchical Namespaces & File Paths

Every `.faro` file starts with a version header (`faro 0.1`), a `namespace` declaration, and an optional plain-language `description`:

```faro
faro 0.1
namespace App::Commerce::Checkout
description "Checkout orchestrator verifying Auth tokens, reserving stock, charging PSP, and persisting orders."
```

Under `style = "hierarchical"`, **namespace paths map 1:1 to lowercase file paths** inside `.faro/`:

| Namespace | File Path |
| :--- | :--- |
| `App::Coupons` | `.faro/app/coupons.faro` |
| `App::Commerce::Checkout` | `.faro/app/commerce/checkout.faro` |
| `App::Security::Authentication::OAuth` | `.faro/app/security/authentication/oauth.faro` |
| `App::Security::Authentication` *(re-export hub)* | `.faro/app/security/authentication/mod.faro` |

If a file's `namespace` does not match its relative path, `E0` reports `E_NAMESPACE_PATH_MISMATCH`.

## Imports & Standard Libraries

- **Cross-namespace imports** use `import <Namespace> as <Alias>` (or `import <Namespace>::{Sym1, Sym2}`):
  ```faro
  import App::Payments::Webhooks as Webhooks
  import App::Security::Authentication::OAuth as Auth
  ```
- **Standard library imports** use `use std::...`:
  ```faro
  use std::patterns::{stutter_on_err, tx_rw}
  use std::props::{bounded_counter, no_active_obligations}
  ```

## Encapsulation: `pub` vs. `internal` & `@boundary`

Every declaration — `type`, `datastore`, `schema`, `lock`, `obligation`, `invariant`, `component`, `port`, `machine`, `assumption` — has explicit visibility:

- **`pub`**: Exported across namespace boundaries. Other namespaces may import and depend on it.
- **`internal`**: Private to its declaring namespace. Cross-namespace references fail `E0` with `E_VISIBILITY_VIOLATION`.

### `@boundary` Redaction
When querying with `faro slice`, `faro packet`, or `faro render`, appending `@boundary` to any namespace target (e.g., `App::Commerce::Checkout@boundary`) projects **only the exported public contract surface** — stripping internal datastores, internal tables, private components, and internal flow bodies. This guarantees zero private-symbol leakage when teams or agents work across domain boundaries.

## Plain-Language `description` Metadata

`description "..."` blocks are first-class across namespaces, datastores, schemas, locks, components, ports, and flows:

- Humans see them in HTML/Mermaid renders and slice headers.
- Semantic digests (`digest`) **ignore** description and comment edits, while CAS proposal checks still guard against concurrent text collisions.

## Next Steps

- Learn the neutral type system and relational schemas in [Types, Ranges & Schemas](/faro/language/types-and-schemas/).
