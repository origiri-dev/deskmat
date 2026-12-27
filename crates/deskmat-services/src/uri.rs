//! `file://` addresses.

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

/// The file `uri` names, if it names a local one.
pub fn file(uri: &str) -> Option<PathBuf> {
    let path = uri.strip_prefix("file://")?;
    // A host may stand before the path; only this one can be meant.
    let path = path.strip_prefix("localhost").unwrap_or(path);
    path.starts_with('/').then(|| decode(path).into())
}

/// Resolve `%` and two digits to the byte they stand for.
fn decode(text: &str) -> OsString {
    let mut bytes = text.bytes();
    let mut out = Vec::with_capacity(text.len());
    while let Some(byte) = bytes.next() {
        let mut ahead = bytes.clone();
        let escaped = (byte == b'%')
            .then(|| Some((digit(ahead.next()?)? << 4) | digit(ahead.next()?)?))
            .flatten();
        match escaped {
            Some(escaped) => {
                out.push(escaped);
                bytes = ahead;
            }
            None => out.push(byte),
        }
    }
    OsString::from_vec(out)
}

fn digit(byte: u8) -> Option<u8> {
    (byte as char).to_digit(16).map(|digit| digit as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_of_local_files_become_paths() {
        assert_eq!(
            file("file:///a%20b/%E6%9B%B2.png"),
            Some("/a b/曲.png".into())
        );
        assert_eq!(file("file://localhost/a"), Some("/a".into()));
        assert_eq!(file("file:///100%"), Some("/100%".into()));
        assert_eq!(file("https://example.com/a.png"), None);
    }
}
