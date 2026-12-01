//! Pure-Rust RFC 8089 `file://` URI parser and UTF-8 percent-decoder for MCP `roots/list`.

use std::path::PathBuf;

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
    fn parses_local_and_percent_encoded_file_uris() {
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
        // Must not panic on multi-byte UTF-8 straddling byte index 7.
        assert_eq!(parse_file_uri("file:/é"), None);
        assert_eq!(parse_file_uri("éééé"), None);
    }
}
