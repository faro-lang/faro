//! JSON-RPC 2.0 <-> [`faro_engine::ide`] protocol translation for LSP 3.17.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use faro_engine::catalog::normalize_existing_ancestor;
use faro_engine::diag::{Utf16Position, Utf16Range};
use faro_engine::ide::{
    CompletionItem, DIAGNOSTIC_SOURCE, DocumentSymbol, HoverInfo, IdeDiagnostic, IdeLocation,
    SEMANTIC_TOKEN_MODIFIERS, SEMANTIC_TOKEN_TYPES, TextEdit,
};

use crate::json::JsonValue;
use crate::uri::{parse_file_uri, path_to_file_uri};

use super::{LspServer, jsonrpc_error, jsonrpc_notification, jsonrpc_ok};

pub(super) fn handle_initialize(
    server: &mut LspServer,
    id: Option<JsonValue>,
    params: Option<&JsonValue>,
) -> Vec<JsonValue> {
    let roots = extract_init_roots(params);
    if !roots.is_empty() {
        server.workspace.set_roots(roots);
    }

    let Some(req_id) = id else {
        return Vec::new();
    };
    vec![jsonrpc_ok(req_id, initialize_result())]
}

#[allow(clippy::too_many_lines)]
pub(super) fn dispatch_running(
    server: &mut LspServer,
    method: &str,
    id: Option<JsonValue>,
    params: Option<&JsonValue>,
) -> Vec<JsonValue> {
    match method {
        "initialized" | "$/cancelRequest" | "$/setTrace" => Vec::new(),
        "textDocument/didOpen" => handle_did_open(server, params),
        "textDocument/didChange" => handle_did_change(server, params),
        "textDocument/didSave" => handle_did_save(server, params),
        "textDocument/didClose" => handle_did_close(server, params),
        "workspace/didChangeWorkspaceFolders" => {
            handle_workspace_folders_change(server, params);
            Vec::new()
        }
        "workspace/didChangeWatchedFiles" => {
            let diags = server.workspace.reload_disk_catalogs();
            publish_diagnostics_messages(server, diags)
        }
        "textDocument/completion" => {
            let Some(req_id) = id else {
                return Vec::new();
            };
            let Some((uri, pos)) = parse_text_doc_position(params) else {
                return vec![jsonrpc_error(
                    req_id,
                    -32602,
                    "missing textDocument/position",
                )];
            };
            let Some(path) = parse_file_uri(uri) else {
                return vec![jsonrpc_ok(req_id, JsonValue::Array(Vec::new()))];
            };
            let items = server.workspace.completions(&path, pos);
            vec![jsonrpc_ok(
                req_id,
                JsonValue::Array(items.iter().map(encode_completion_item).collect()),
            )]
        }
        "textDocument/semanticTokens/full" => {
            let Some(req_id) = id else {
                return Vec::new();
            };
            let Some(uri) = parse_text_doc_uri(params) else {
                return vec![jsonrpc_error(req_id, -32602, "missing textDocument.uri")];
            };
            let data = parse_file_uri(uri).map_or_else(Vec::new, |path| {
                server
                    .workspace
                    .semantic_tokens(&path)
                    .into_iter()
                    .map(|n| JsonValue::Number(f64::from(n)))
                    .collect()
            });
            let mut obj = BTreeMap::new();
            obj.insert("data".to_owned(), JsonValue::Array(data));
            vec![jsonrpc_ok(req_id, JsonValue::Object(obj))]
        }
        "textDocument/hover" => {
            let Some(req_id) = id else {
                return Vec::new();
            };
            let Some((uri, pos)) = parse_text_doc_position(params) else {
                return vec![jsonrpc_error(
                    req_id,
                    -32602,
                    "missing textDocument/position",
                )];
            };
            let Some(path) = parse_file_uri(uri) else {
                return vec![jsonrpc_ok(req_id, JsonValue::Null)];
            };
            let val = server
                .workspace
                .hover(&path, pos)
                .map_or(JsonValue::Null, |h| encode_hover(&h));
            vec![jsonrpc_ok(req_id, val)]
        }
        "textDocument/definition" => {
            let Some(req_id) = id else {
                return Vec::new();
            };
            let Some((uri, pos)) = parse_text_doc_position(params) else {
                return vec![jsonrpc_error(
                    req_id,
                    -32602,
                    "missing textDocument/position",
                )];
            };
            let Some(path) = parse_file_uri(uri) else {
                return vec![jsonrpc_ok(req_id, JsonValue::Null)];
            };
            let val = server
                .workspace
                .definition(&path, pos)
                .map_or(JsonValue::Null, |loc| encode_location(server, &loc));
            vec![jsonrpc_ok(req_id, val)]
        }
        "textDocument/documentSymbol" => {
            let Some(req_id) = id else {
                return Vec::new();
            };
            let Some(uri) = parse_text_doc_uri(params) else {
                return vec![jsonrpc_error(req_id, -32602, "missing textDocument.uri")];
            };
            let Some(path) = parse_file_uri(uri) else {
                return vec![jsonrpc_ok(req_id, JsonValue::Array(Vec::new()))];
            };
            let syms = server.workspace.document_symbols(&path);
            vec![jsonrpc_ok(
                req_id,
                JsonValue::Array(syms.iter().map(encode_document_symbol).collect()),
            )]
        }
        "textDocument/formatting" => {
            let Some(req_id) = id else {
                return Vec::new();
            };
            let Some(uri) = parse_text_doc_uri(params) else {
                return vec![jsonrpc_error(req_id, -32602, "missing textDocument.uri")];
            };
            let Some(path) = parse_file_uri(uri) else {
                return vec![jsonrpc_ok(req_id, JsonValue::Array(Vec::new()))];
            };
            let edits = server.workspace.format_document(&path);
            vec![jsonrpc_ok(
                req_id,
                JsonValue::Array(edits.iter().map(encode_text_edit).collect()),
            )]
        }
        _ => id.map_or_else(Vec::new, |req_id| {
            vec![jsonrpc_error(
                req_id,
                -32601,
                &format!("method not found: `{method}`"),
            )]
        }),
    }
}

fn handle_did_open(server: &mut LspServer, params: Option<&JsonValue>) -> Vec<JsonValue> {
    let Some(td) = params.and_then(|p| p.get("textDocument")) else {
        return Vec::new();
    };
    let Some(uri) = td.get("uri").and_then(JsonValue::as_str) else {
        return Vec::new();
    };
    let Some(text) = td.get("text").and_then(JsonValue::as_str) else {
        return Vec::new();
    };
    let version = td.get("version").and_then(JsonValue::as_i64).unwrap_or(0);
    let Some(path) = parse_file_uri(uri) else {
        return Vec::new();
    };
    let norm = normalize_existing_ancestor(&path);
    server.client_uris.insert(norm, uri.to_owned());
    let diags = server
        .workspace
        .open_document(&path, version, text.to_owned());
    publish_diagnostics_messages(server, diags)
}

fn handle_did_change(server: &mut LspServer, params: Option<&JsonValue>) -> Vec<JsonValue> {
    let Some(p) = params else {
        return Vec::new();
    };
    let Some(td) = p.get("textDocument") else {
        return Vec::new();
    };
    let Some(uri) = td.get("uri").and_then(JsonValue::as_str) else {
        return Vec::new();
    };
    let version = td.get("version").and_then(JsonValue::as_i64).unwrap_or(0);
    let Some(text) = p
        .get("contentChanges")
        .and_then(JsonValue::as_array)
        .and_then(|arr| arr.last())
        .and_then(|c| c.get("text"))
        .and_then(JsonValue::as_str)
    else {
        return Vec::new();
    };
    let Some(path) = parse_file_uri(uri) else {
        return Vec::new();
    };
    let norm = normalize_existing_ancestor(&path);
    server.client_uris.insert(norm, uri.to_owned());
    let diags = server
        .workspace
        .update_document(&path, version, text.to_owned());
    publish_diagnostics_messages(server, diags)
}

fn handle_did_save(server: &mut LspServer, params: Option<&JsonValue>) -> Vec<JsonValue> {
    let mut combined = server.workspace.reload_disk_catalogs();
    if let Some(p) = params
        && let Some(uri) = p
            .get("textDocument")
            .and_then(|td| td.get("uri"))
            .and_then(JsonValue::as_str)
        && let Some(text) = p.get("text").and_then(JsonValue::as_str)
        && let Some(path) = parse_file_uri(uri)
    {
        combined.extend(server.workspace.update_document(&path, 0, text.to_owned()));
    }
    publish_diagnostics_messages(server, combined)
}

fn handle_did_close(server: &mut LspServer, params: Option<&JsonValue>) -> Vec<JsonValue> {
    let Some(uri) = parse_text_doc_uri(params) else {
        return Vec::new();
    };
    let Some(path) = parse_file_uri(uri) else {
        return Vec::new();
    };
    let norm = normalize_existing_ancestor(&path);
    let diags = server.workspace.close_document(&path);
    let msgs = publish_diagnostics_messages(server, diags);
    server.client_uris.remove(&norm);
    msgs
}

fn handle_workspace_folders_change(server: &mut LspServer, params: Option<&JsonValue>) {
    let Some(event) = params.and_then(|p| p.get("event")) else {
        return;
    };
    let mut current: Vec<PathBuf> = server.workspace.roots().to_vec();
    if let Some(removed) = event.get("removed").and_then(JsonValue::as_array) {
        let removed_norm: Vec<PathBuf> = removed
            .iter()
            .filter_map(|f| f.get("uri").and_then(JsonValue::as_str))
            .filter_map(parse_file_uri)
            .map(|p| normalize_existing_ancestor(&p))
            .collect();
        current.retain(|r| !removed_norm.contains(r));
    }
    if let Some(added) = event.get("added").and_then(JsonValue::as_array) {
        for p in added
            .iter()
            .filter_map(|f| f.get("uri").and_then(JsonValue::as_str))
            .filter_map(parse_file_uri)
            .map(|p| normalize_existing_ancestor(&p))
        {
            if !current.contains(&p) {
                current.push(p);
            }
        }
    }
    server.workspace.set_roots(current);
}

fn extract_init_roots(params: Option<&JsonValue>) -> Vec<PathBuf> {
    let Some(p) = params else {
        return Vec::new();
    };
    if let Some(folders) = p.get("workspaceFolders").and_then(JsonValue::as_array) {
        let roots: Vec<PathBuf> = folders
            .iter()
            .filter_map(|f| f.get("uri").and_then(JsonValue::as_str))
            .filter_map(parse_file_uri)
            .collect();
        if !roots.is_empty() {
            return roots;
        }
    }
    if let Some(root_uri) = p.get("rootUri").and_then(JsonValue::as_str)
        && let Some(path) = parse_file_uri(root_uri)
    {
        return vec![path];
    }
    if let Some(root_path) = p.get("rootPath").and_then(JsonValue::as_str)
        && !root_path.is_empty()
    {
        return vec![PathBuf::from(root_path)];
    }
    Vec::new()
}

fn initialize_result() -> JsonValue {
    let mut save = BTreeMap::new();
    save.insert("includeText".to_owned(), JsonValue::Bool(true));

    let mut sync = BTreeMap::new();
    sync.insert("openClose".to_owned(), JsonValue::Bool(true));
    sync.insert("change".to_owned(), JsonValue::Number(1.0));
    sync.insert("save".to_owned(), JsonValue::Object(save));

    let mut completion = BTreeMap::new();
    completion.insert(
        "triggerCharacters".to_owned(),
        JsonValue::Array(
            [":", ".", "@", "[", "'"]
                .iter()
                .map(|s| JsonValue::Str((*s).to_owned()))
                .collect(),
        ),
    );
    completion.insert("resolveProvider".to_owned(), JsonValue::Bool(false));

    let mut legend = BTreeMap::new();
    legend.insert(
        "tokenTypes".to_owned(),
        JsonValue::Array(
            SEMANTIC_TOKEN_TYPES
                .iter()
                .map(|s| JsonValue::Str((*s).to_owned()))
                .collect(),
        ),
    );
    legend.insert(
        "tokenModifiers".to_owned(),
        JsonValue::Array(
            SEMANTIC_TOKEN_MODIFIERS
                .iter()
                .map(|s| JsonValue::Str((*s).to_owned()))
                .collect(),
        ),
    );
    let mut sem = BTreeMap::new();
    sem.insert("legend".to_owned(), JsonValue::Object(legend));
    sem.insert("full".to_owned(), JsonValue::Bool(true));

    let mut wf = BTreeMap::new();
    wf.insert("supported".to_owned(), JsonValue::Bool(true));
    wf.insert("changeNotifications".to_owned(), JsonValue::Bool(true));
    let mut workspace = BTreeMap::new();
    workspace.insert("workspaceFolders".to_owned(), JsonValue::Object(wf));

    let mut caps = BTreeMap::new();
    caps.insert(
        "positionEncoding".to_owned(),
        JsonValue::Str("utf-16".to_owned()),
    );
    caps.insert("textDocumentSync".to_owned(), JsonValue::Object(sync));
    caps.insert(
        "completionProvider".to_owned(),
        JsonValue::Object(completion),
    );
    caps.insert("semanticTokensProvider".to_owned(), JsonValue::Object(sem));
    caps.insert("hoverProvider".to_owned(), JsonValue::Bool(true));
    caps.insert("definitionProvider".to_owned(), JsonValue::Bool(true));
    caps.insert("documentSymbolProvider".to_owned(), JsonValue::Bool(true));
    caps.insert(
        "documentFormattingProvider".to_owned(),
        JsonValue::Bool(true),
    );
    caps.insert("workspace".to_owned(), JsonValue::Object(workspace));

    let mut info = BTreeMap::new();
    info.insert("name".to_owned(), JsonValue::Str("faro-lsp".to_owned()));
    info.insert(
        "version".to_owned(),
        JsonValue::Str(env!("CARGO_PKG_VERSION").to_owned()),
    );

    let mut res = BTreeMap::new();
    res.insert("capabilities".to_owned(), JsonValue::Object(caps));
    res.insert("serverInfo".to_owned(), JsonValue::Object(info));
    JsonValue::Object(res)
}

fn publish_diagnostics_messages(
    server: &LspServer,
    grouped: BTreeMap<PathBuf, Vec<IdeDiagnostic>>,
) -> Vec<JsonValue> {
    grouped
        .into_iter()
        .map(|(path, diags)| {
            let uri = uri_for_path(server, &path);
            let mut params = BTreeMap::new();
            params.insert("uri".to_owned(), JsonValue::Str(uri));
            params.insert(
                "diagnostics".to_owned(),
                JsonValue::Array(diags.iter().map(encode_diagnostic).collect()),
            );
            jsonrpc_notification("textDocument/publishDiagnostics", JsonValue::Object(params))
        })
        .collect()
}

fn uri_for_path(server: &LspServer, norm_path: &Path) -> String {
    server
        .client_uris
        .get(norm_path)
        .cloned()
        .unwrap_or_else(|| path_to_file_uri(norm_path))
}

fn parse_text_doc_uri(params: Option<&JsonValue>) -> Option<&str> {
    params?.get("textDocument")?.get("uri")?.as_str()
}

fn parse_text_doc_position(params: Option<&JsonValue>) -> Option<(&str, Utf16Position)> {
    let p = params?;
    let uri = p.get("textDocument")?.get("uri")?.as_str()?;
    let pos = p.get("position")?;
    let line = pos.get("line")?.as_u32()?;
    let character = pos.get("character")?.as_u32()?;
    Some((uri, Utf16Position::new(line, character)))
}

fn encode_position(p: Utf16Position) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert("line".to_owned(), JsonValue::Number(f64::from(p.line)));
    obj.insert(
        "character".to_owned(),
        JsonValue::Number(f64::from(p.character)),
    );
    JsonValue::Object(obj)
}

fn encode_range(r: Utf16Range) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert("start".to_owned(), encode_position(r.start));
    obj.insert("end".to_owned(), encode_position(r.end));
    JsonValue::Object(obj)
}

fn encode_text_edit(edit: &TextEdit) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert("range".to_owned(), encode_range(edit.range));
    obj.insert("newText".to_owned(), JsonValue::Str(edit.new_text.clone()));
    JsonValue::Object(obj)
}

fn encode_diagnostic(d: &IdeDiagnostic) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert("range".to_owned(), encode_range(d.range));
    obj.insert(
        "severity".to_owned(),
        JsonValue::Number(f64::from(d.severity.lsp_code())),
    );
    obj.insert("code".to_owned(), JsonValue::Str(d.code.to_owned()));
    obj.insert(
        "source".to_owned(),
        JsonValue::Str(DIAGNOSTIC_SOURCE.to_owned()),
    );
    obj.insert("message".to_owned(), JsonValue::Str(d.message.clone()));
    JsonValue::Object(obj)
}

fn encode_completion_item(item: &CompletionItem) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert("label".to_owned(), JsonValue::Str(item.label.clone()));
    obj.insert(
        "kind".to_owned(),
        JsonValue::Number(f64::from(item.kind.lsp_code())),
    );
    obj.insert(
        "sortText".to_owned(),
        JsonValue::Str(format!("{}_{}", item.sort_priority, item.label)),
    );
    if let Some(detail) = &item.detail {
        obj.insert("detail".to_owned(), JsonValue::Str(detail.clone()));
    }
    if let Some(doc) = &item.documentation {
        let mut mc = BTreeMap::new();
        mc.insert("kind".to_owned(), JsonValue::Str("markdown".to_owned()));
        mc.insert("value".to_owned(), JsonValue::Str(doc.clone()));
        obj.insert("documentation".to_owned(), JsonValue::Object(mc));
    }
    if let Some(te) = &item.text_edit {
        obj.insert("textEdit".to_owned(), encode_text_edit(te));
    } else if let Some(ins) = &item.insert_text {
        obj.insert("insertText".to_owned(), JsonValue::Str(ins.clone()));
    }
    JsonValue::Object(obj)
}

fn encode_hover(h: &HoverInfo) -> JsonValue {
    let mut mc = BTreeMap::new();
    mc.insert("kind".to_owned(), JsonValue::Str("markdown".to_owned()));
    mc.insert("value".to_owned(), JsonValue::Str(h.markdown.clone()));
    let mut obj = BTreeMap::new();
    obj.insert("contents".to_owned(), JsonValue::Object(mc));
    if let Some(r) = h.range {
        obj.insert("range".to_owned(), encode_range(r));
    }
    JsonValue::Object(obj)
}

fn encode_location(server: &LspServer, loc: &IdeLocation) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert(
        "uri".to_owned(),
        JsonValue::Str(uri_for_path(server, &loc.path)),
    );
    obj.insert("range".to_owned(), encode_range(loc.range));
    JsonValue::Object(obj)
}

fn encode_document_symbol(sym: &DocumentSymbol) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert("name".to_owned(), JsonValue::Str(sym.name.clone()));
    if let Some(detail) = &sym.detail {
        obj.insert("detail".to_owned(), JsonValue::Str(detail.clone()));
    }
    obj.insert(
        "kind".to_owned(),
        JsonValue::Number(f64::from(sym.kind.lsp_code())),
    );
    obj.insert("range".to_owned(), encode_range(sym.range));
    obj.insert(
        "selectionRange".to_owned(),
        encode_range(sym.selection_range),
    );
    if !sym.children.is_empty() {
        obj.insert(
            "children".to_owned(),
            JsonValue::Array(sym.children.iter().map(encode_document_symbol).collect()),
        );
    }
    JsonValue::Object(obj)
}
