//! The menus of tray items (`com.canonical.dbusmenu`).

use deskmat_core::models::{Picture, TrayMenuEntry, TrayMenuKind};
use zbus::zvariant::{Structure, Value};

use crate::properties::{Properties, text};

/// The entries of a menu, as `GetLayout` nests them.
pub fn read(children: &[Value<'_>]) -> Vec<TrayMenuEntry> {
    let entries = children.iter().filter_map(|child| match inner(child) {
        Value::Structure(node) => entry(node),
        _ => None,
    });
    let mut menu: Vec<TrayMenuEntry> = Vec::new();
    for entry in entries {
        // Those around entries that are not visible would be left over.
        if entry.kind == TrayMenuKind::Separator
            && menu
                .last()
                .is_none_or(|last| last.kind == TrayMenuKind::Separator)
        {
            continue;
        }
        menu.push(entry);
    }
    menu.pop_if(|last| last.kind == TrayMenuKind::Separator);
    menu
}

/// `(id, properties, children)`; `None` for an entry that is not visible.
fn entry(node: &Structure<'_>) -> Option<TrayMenuEntry> {
    let [
        Value::I32(id),
        Value::Dict(properties),
        Value::Array(children),
    ] = node.fields()
    else {
        return None;
    };
    let properties: Properties = properties.try_clone().ok()?.try_into().ok()?;
    let is = |name: &str| match properties.get(name).map(|value| &**value) {
        Some(Value::Bool(set)) => *set,
        _ => true,
    };
    if !is("visible") {
        return None;
    }
    let is_on = matches!(
        properties.get("toggle-state").map(|value| &**value),
        Some(Value::I32(1))
    );
    let kind = if text(&properties, "type").as_deref() == Some("separator") {
        TrayMenuKind::Separator
    } else if text(&properties, "children-display").as_deref() == Some("submenu") {
        TrayMenuKind::Submenu(read(children.inner()))
    } else {
        match text(&properties, "toggle-type").as_deref() {
            Some("checkmark") => TrayMenuKind::Toggle { is_on },
            Some("radio") => TrayMenuKind::Radio { is_on },
            _ => TrayMenuKind::Action,
        }
    };
    Some(TrayMenuEntry {
        id: *id,
        kind,
        label: plain(&text(&properties, "label").unwrap_or_default()),
        icon: text(&properties, "icon-name")
            .map(Picture::Icon)
            .or_else(|| {
                let data = properties.get("icon-data")?.try_clone().ok()?;
                let data = Vec::<u8>::try_from(data).ok()?;
                (!data.is_empty()).then_some(Picture::Encoded(data))
            }),
        is_enabled: is("enabled"),
    })
}

/// What is in a variant.
fn inner<'v, 'a>(mut value: &'v Value<'a>) -> &'v Value<'a> {
    while let Value::Value(inside) = value {
        value = inside;
    }
    value
}

/// Without the underscores that mark access keys; two of them are one.
fn plain(label: &str) -> String {
    let mut plain = String::with_capacity(label.len());
    let mut letters = label.chars();
    while let Some(letter) = letters.next() {
        if letter == '_' {
            plain.extend(letters.next());
        } else {
            plain.push(letter);
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    type Entry<'a> = (i32, HashMap<&'a str, Value<'a>>, Vec<Value<'a>>);

    fn node<'a>(
        id: i32,
        properties: Vec<(&'a str, Value<'a>)>,
        below: Vec<Value<'a>>,
    ) -> Value<'a> {
        let entry: Entry<'a> = (id, properties.into_iter().collect(), below);
        // Children come as variants.
        Value::Value(Box::new(entry.into()))
    }

    #[test]
    fn a_menu_keeps_its_nesting_and_drops_what_is_not_visible() {
        let separator = |id| node(id, vec![("type", "separator".into())], Vec::new());
        let inner = node(
            3,
            vec![
                ("label", "_Hiragana".into()),
                ("toggle-type", "radio".into()),
                ("toggle-state", 1.into()),
                ("icon-name", "kana".into()),
            ],
            Vec::new(),
        );
        let menu = read(&[
            separator(1),
            node(
                2,
                vec![
                    ("label", "Mode".into()),
                    ("children-display", "submenu".into()),
                ],
                vec![inner],
            ),
            separator(4),
            node(5, vec![("visible", false.into())], Vec::new()),
            separator(6),
            node(
                7,
                vec![("label", "a__b".into()), ("enabled", false.into())],
                Vec::new(),
            ),
            separator(8),
        ]);
        let ids: Vec<i32> = menu.iter().map(|entry| entry.id).collect();
        assert_eq!(ids, [2, 4, 7]);
        assert_eq!(menu[2].label, "a_b");
        assert!(menu[0].is_enabled && !menu[2].is_enabled);
        assert_eq!(
            menu[0].kind,
            TrayMenuKind::Submenu(vec![TrayMenuEntry {
                id: 3,
                kind: TrayMenuKind::Radio { is_on: true },
                label: "Hiragana".into(),
                icon: Some(Picture::Icon("kana".into())),
                is_enabled: true,
            }])
        );
    }
}
