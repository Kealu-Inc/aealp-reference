//! The two rules of a JSON pointer (RFC 6901) that the checks apply to the pointers of the schemas
//! and of the expect files: the escaping of a reference token, and the order of a pointer and the
//! pointers below it.

/// The reference token for a member name: `~` is written `~0` and `/` is written `~1`.
pub(crate) fn escape(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

/// The member name that the reference token `token` stands for.
pub(crate) fn unescape(token: &str) -> String {
    token.replace("~1", "/").replace("~0", "~")
}

/// True when `candidate` is `ancestor` or lies under it.
pub(crate) fn within(candidate: &str, ancestor: &str) -> bool {
    candidate == ancestor
        || candidate
            .strip_prefix(ancestor)
            .is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::{escape, unescape, within};

    #[test]
    fn a_token_is_escaped_and_read_back() {
        assert_eq!(escape("a/b~c"), "a~1b~0c");
        assert_eq!(unescape("a~1b~0c"), "a/b~c");
        // The order matters: `~01` is the name `~1`, not the name `/`.
        assert_eq!(unescape("~01"), "~1");
        assert_eq!(unescape(&escape("~1/~0")), "~1/~0");
    }

    #[test]
    fn a_pointer_is_within_itself_and_what_is_below_it() {
        assert!(within("/a", "/a"));
        assert!(within("/a/b", "/a"));
        assert!(!within("/ab", "/a"));
        assert!(!within("/a", "/a/b"));
        assert!(!within("", "/a"));
        assert!(within("/a", ""));
    }
}
