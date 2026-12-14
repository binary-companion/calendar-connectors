//! Test URL resolution through the public domain API.
#![allow(clippy::unwrap_used)]

use calendar_core::UrlString;

#[test]
fn resolve_relative_returns_a_domain_url_without_changing_the_base() {
    let raw = "HTTPS://EXAMPLE.COM:443/a/b/feed?old=1#old";
    let base = UrlString::parse(raw).unwrap();
    for (reference, expected) in [
        (
            "../feed with space?new=2",
            "https://example.com/a/feed%20with%20space?new=2",
        ),
        ("//CDN.EXAMPLE.COM/x", "https://cdn.example.com/x"),
        ("?new=2", "https://example.com/a/b/feed?new=2"),
        ("#new", "https://example.com/a/b/feed?old=1#new"),
    ] {
        let resolved: Option<UrlString> = base.resolve_relative(reference);
        assert_eq!(
            resolved.as_ref().map(UrlString::as_str),
            Some(expected),
            "{reference}"
        );
    }
    assert_eq!(base.as_str(), raw);
}

#[test]
fn resolve_relative_rejects_bad_references_and_unusable_bases() {
    let base = UrlString::parse("https://example.com/a/feed").unwrap();
    for reference in [
        "",
        "//bad host/feed",
        "1:bad",
        "HTTPS://OTHER.EXAMPLE.COM/Feed",
    ] {
        assert_eq!(base.resolve_relative(reference), None, "{reference:?}");
    }
    for base in [
        "relative/path",
        "mailto:feed@example.com",
        "https://[not-an-ip]/",
    ] {
        assert_eq!(
            UrlString::parse(base).unwrap().resolve_relative("next"),
            None,
            "{base}"
        );
    }
    assert!(base.resolve_relative("next").is_some());
}
