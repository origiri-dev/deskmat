//! Removes the markup applications may put into notification texts.

/// `text` without tags and with its entities resolved. A `<` that starts no
/// tag stays, since many applications send plain text.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['<', '&']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let (shown, taken) = tag(rest)
            .map(|(line_break, length)| (if line_break { "\n" } else { "" }, length))
            .or_else(|| entity(rest))
            .unwrap_or((&rest[..1], 1));
        out.push_str(shown);
        rest = &rest[taken..];
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// Whether the tag `text` starts with breaks the line, and its length.
fn tag(text: &str) -> Option<(bool, usize)> {
    let end = text.strip_prefix('<')?.find('>')? + 2;
    let inner = &text[1..end - 1];
    let name = inner
        .trim_start_matches('/')
        .split(|c: char| c.is_whitespace() || c == '/')
        .next()?;
    ["b", "i", "u", "a", "img", "br", "p", "span"]
        .contains(&name.to_ascii_lowercase().as_str())
        .then_some((name.eq_ignore_ascii_case("br"), end))
}

fn entity(text: &str) -> Option<(&'static str, usize)> {
    [
        ("&amp;", "&"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&apos;", "'"),
        ("&#39;", "'"),
        ("&nbsp;", " "),
    ]
    .into_iter()
    .find(|(name, _)| text.starts_with(name))
    .map(|(name, shown)| (shown, name.len()))
}

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn tags_go_and_entities_resolve() {
        assert_eq!(
            plain("<b>New</b> mail from <a href=\"x\">A &amp; B</a>"),
            "New mail from A & B"
        );
        assert_eq!(plain("one<br/>two"), "one\ntwo");
    }

    #[test]
    fn text_that_is_no_markup_stays() {
        assert_eq!(plain("1 < 2 && 3 > 2"), "1 < 2 && 3 > 2");
        assert_eq!(plain("Vec<u8> と <日本語>"), "Vec<u8> と <日本語>");
    }
}
