//! Viewer-namespace sanitization helpers for `v0.2` `faro_render`.

use crate::v02::check::e0_resolve::ResolvedCatalog;
use crate::v02::query::sensitivity::sanitize_message_for_viewer;

pub(super) fn sanitize_text(
    text: &str,
    resolved: &ResolvedCatalog,
    diag_ns: Option<&str>,
    viewer_ns: Option<&str>,
) -> String {
    sanitize_message_for_viewer(text, resolved, diag_ns, viewer_ns)
}
