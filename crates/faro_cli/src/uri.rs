//! Pure-Rust RFC 8089 `file://` URI codec (decode & encode) shared by `faro mcp` and `faro lsp`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Parses an RFC 8089 local `file://` URI into a [`PathBuf`].
///
/// Accepts `file:///abs/path`, `file://localhost/abs/path`, and Windows drive URIs such as
/// `file:///C:/work/repo`. Rejects remote hosts, query/fragment suffixes (`?`, `#`), invalid
/// percent-escapes, NUL bytes (`%00`), and invalid UTF-8 sequences.
#[must_use]
pub fn parse_file_uri(uri: &str) -> Option<PathBuf> {
    if !uri
        .as_bytes()
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case(b"file://"))
    {
        return None;
    }
    if uri.contains('?') || uri.contains('#') {
        return None;
    }
    let rest = &uri[7..];
    let raw_path = if rest.starts_with('/') {
        rest
    } else {
        let slash = rest.find('/')?;
        let authority = &rest[..slash];
        if !authority.eq_ignore_ascii_case("localhost") {
            return None;
        }
        &rest[slash..]
    };

    let decoded = percent_decode_utf8(raw_path)?;
    if decoded.is_empty() {
        return None;
    }

    // Strip leading `/` before a Windows drive prefix like `/C:/work/repo` or `/C:`.
    let bytes = decoded.as_bytes();
    let normalized = if bytes.len() >= 3
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':'
        && (bytes.len() == 3 || bytes[3] == b'/')
    {
        &decoded[1..]
    } else {
        decoded.as_str()
    };

    Some(PathBuf::from(normalized))
}

/// Encodes a local filesystem [`Path`] into an RFC 8089 `file://` URI string.
///
/// Normalizes Windows backslashes, prefixes `/` before drive letters (`C:/...` -> `file:///C:/...`),
/// and percent-encodes spaces, reserved characters, and non-ASCII UTF-8 bytes deterministically.
#[must_use]
pub fn path_to_file_uri(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file://");
    if !raw.starts_with('/') {
        out.push('/');
    }
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/' | b':') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn percent_decode_utf8(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_nibble(bytes[i + 1])?;
            let lo = hex_nibble(bytes[i + 2])?;
            let byte = (hi << 4) | lo;
            if byte == 0 {
                return None;
            }
            out.push(byte);
            i += 3;
        } else {
            if bytes[i] == 0 {
                return None;
            }
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

const fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_encodes_file_uris() {
        assert_eq!(
            parse_file_uri("file:///work/my%20repo"),
            Some(PathBuf::from("/work/my repo"))
        );
        assert_eq!(
            parse_file_uri("file://localhost/tmp/caf%C3%A9"),
            Some(PathBuf::from("/tmp/café"))
        );
        assert_eq!(
            parse_file_uri("file:///C:/work/orders"),
            Some(PathBuf::from("C:/work/orders"))
        );
        assert_eq!(parse_file_uri("file://remote-host/work/repo"), None);
        assert_eq!(parse_file_uri("file:///work/repo?x=1"), None);
        assert_eq!(parse_file_uri("file:///work/repo#frag"), None);
        assert_eq!(parse_file_uri("file:///work/bad%00path"), None);
        assert_eq!(parse_file_uri("file:///work/bad%ZZ"), None);
        assert_eq!(parse_file_uri("file:///work/%FF"), None);
        assert_eq!(parse_file_uri("https://example.com/repo"), None);
        assert_eq!(parse_file_uri("file:/é"), None);
        assert_eq!(parse_file_uri("éééé"), None);

        assert_eq!(
            path_to_file_uri(Path::new("/work/my repo/café.faro")),
            "file:///work/my%20repo/caf%C3%A9.faro"
        );
        assert_eq!(
            parse_file_uri(&path_to_file_uri(Path::new("/work/my repo/café.faro"))),
            Some(PathBuf::from("/work/my repo/café.faro"))
        );
        assert_eq!(
            path_to_file_uri(Path::new("C:\\work\\orders.faro")),
            "file:///C:/work/orders.faro"
        );
    }
}
