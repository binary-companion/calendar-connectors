//! Percent-encoding bytes with explicit allow-lists shared by connectors and OAuth.
//!
//! Text is encoded as UTF-8 bytes and every escaped byte is written as upper-case `%XX`.

/// The RFC 3986 unreserved bytes: ASCII letters, digits and `- . _ ~`. Use this for path segments and OAuth token
/// form values, where `+` and `/` must be escaped.
pub(crate) fn is_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
}

/// What `URLComponents` leaves unescaped in a query item's name or value (probed on macOS): letters, digits and
/// `! $ ' ( ) * + , - . / : ; ? @ _ ~`. Everything else, including space, `& = # % < > " [ \ ] ^ { | }` and
/// non-ASCII, is escaped. A literal `+` and `/` survive here but are escaped by [`is_unreserved`].
pub(crate) fn is_query_allowed(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'$'
                | b'\''
                | b'('
                | b')'
                | b'*'
                | b'+'
                | b','
                | b'-'
                | b'.'
                | b'/'
                | b':'
                | b';'
                | b'?'
                | b'@'
                | b'_'
                | b'~'
        )
}

/// Encodes `text` as UTF-8, keeping every byte `allowed` accepts and writing every other byte as `%XX`.
pub(crate) fn encode_with(text: &str, allowed: impl Fn(u8) -> bool) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len());
    for &byte in text.as_bytes() {
        if allowed(byte) {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0F)]));
        }
    }
    out
}

/// Encodes with the RFC 3986 unreserved set: path segments and OAuth token form values.
pub fn encode_unreserved(text: &str) -> String {
    encode_with(text, is_unreserved)
}

/// Encodes with the query allow-list used by `URLComponents`: query item names and values.
pub fn encode_query(text: &str) -> String {
    encode_with(text, is_query_allowed)
}
