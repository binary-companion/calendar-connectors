//! Exact bytes for the shared percent-encoding policies.

use crate::percent_encoding::{
    encode_query, encode_unreserved, encode_with, is_query_allowed, is_unreserved,
};

#[test]
fn unreserved_policy_escapes_plus_slash_space_percent_ampersand_and_unicode() {
    assert_eq!(encode_unreserved("AZaz09-._~"), "AZaz09-._~");
    assert_eq!(encode_unreserved("+/ %&"), "%2B%2F%20%25%26");
    assert_eq!(encode_unreserved("&="), "%26%3D");
    assert_eq!(encode_unreserved("é"), "%C3%A9");
    assert_eq!(encode_unreserved("🙂"), "%F0%9F%99%82");
    assert_eq!(encode_unreserved(""), "");
}

#[test]
fn query_policy_keeps_plus_and_slash_and_escapes_the_rest() {
    assert_eq!(encode_query("a+b/c"), "a+b/c");
    assert_eq!(encode_query("!$'()*+,-./:;?@_~"), "!$'()*+,-./:;?@_~");
    assert_eq!(encode_query(" +/%&"), "%20+/%25%26");
    assert_eq!(encode_query("a=b#c"), "a%3Db%23c");
    assert_eq!(encode_query("é"), "%C3%A9");
    assert_eq!(encode_query("🙂"), "%F0%9F%99%82");
}

#[test]
fn policies_agree_on_alphanumerics_and_differ_on_plus_and_slash() {
    for byte in 0u8..=127 {
        if byte.is_ascii_alphanumeric() {
            assert!(is_unreserved(byte));
            assert!(is_query_allowed(byte));
        }
        if matches!(byte, b'+' | b'/') {
            assert!(!is_unreserved(byte));
            assert!(is_query_allowed(byte));
        }
    }
    assert_eq!(
        encode_with("a1b2", |byte| byte.is_ascii_digit()),
        "%611%622"
    );
}
