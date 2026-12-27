//! Ranks applications for what the user typed.

use super::{DesktopApp, Usage};

/// How well a word was found, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Found {
    NameStart,
    NameWord,
    Name,
    Keyword,
    Comment,
}

/// The applications every word of `query` is found in: the best found first,
/// then the most used, then by name. Without a query, all of them.
pub fn search<'a>(apps: &'a [DesktopApp], query: &str, usage: &Usage) -> Vec<&'a DesktopApp> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut found: Vec<(Option<Found>, f64, &DesktopApp)> = apps
        .iter()
        .filter_map(|app| {
            let rank = words
                .iter()
                .map(|word| find(app, word))
                .collect::<Option<Vec<_>>>()?;
            // As good as its worst word.
            Some((rank.into_iter().max(), usage.score(&app.id), app))
        })
        .collect();
    // Stable: what is equal stays in the order of names.
    found.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
    found.into_iter().map(|(.., app)| app).collect()
}

fn find(app: &DesktopApp, word: &str) -> Option<Found> {
    let name = app.name.to_lowercase();
    if name.starts_with(word) {
        return Some(Found::NameStart);
    }
    if name
        .split(|c: char| !c.is_alphanumeric())
        .any(|part| part.starts_with(word))
    {
        return Some(Found::NameWord);
    }
    if name.contains(word) {
        return Some(Found::Name);
    }
    let has = |text: &str| text.to_lowercase().contains(word);
    if app.keywords.iter().any(|keyword| has(keyword)) || has(&app.id) {
        return Some(Found::Keyword);
    }
    app.comment
        .as_deref()
        .is_some_and(has)
        .then_some(Found::Comment)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, keywords: &[&str], comment: &str) -> DesktopApp {
        DesktopApp {
            id: name.to_lowercase(),
            name: name.into(),
            comment: Some(comment.into()),
            keywords: keywords.iter().map(|word| word.to_string()).collect(),
            ..Default::default()
        }
    }

    fn names(apps: &[DesktopApp], query: &str, usage: &Usage) -> Vec<String> {
        search(apps, query, usage)
            .iter()
            .map(|app| app.name.clone())
            .collect()
    }

    #[test]
    fn better_matches_come_first() {
        let apps = [
            app("Archive", &[], "Fire up archives"),
            app("Campfire", &[], ""),
            app("Firefox", &[], ""),
            app("Light Fire", &[], ""),
            app("Stove", &["fire"], ""),
        ];
        assert_eq!(
            names(&apps, "fire", &Usage::default()),
            ["Firefox", "Light Fire", "Campfire", "Stove", "Archive"]
        );
        assert_eq!(
            names(&apps, "fire light", &Usage::default()),
            ["Light Fire"]
        );
        assert!(names(&apps, "water", &Usage::default()).is_empty());
    }

    #[test]
    fn use_decides_between_equal_matches() {
        let apps = [app("Files", &[], ""), app("Firefox", &[], "")];
        let mut usage = Usage::default();
        assert_eq!(names(&apps, "fi", &usage), ["Files", "Firefox"]);
        usage.launched("firefox").unwrap();
        assert_eq!(names(&apps, "fi", &usage), ["Firefox", "Files"]);
        assert_eq!(names(&apps, "", &usage), ["Firefox", "Files"]);
    }

    #[test]
    fn a_translated_name_is_found_by_the_original_too() {
        let apps = [app("ファイル", &["Files"], "")];
        assert_eq!(names(&apps, "ファ", &Usage::default()).len(), 1);
        assert_eq!(names(&apps, "files", &Usage::default()).len(), 1);
    }
}
