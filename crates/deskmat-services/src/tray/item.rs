//! What a tray item shows, from its properties.

use std::path::Path;

use deskmat_core::models::{Picture, TrayItem};
use zbus::zvariant::Value;

use crate::icons;
use crate::properties::{Properties, text};

/// The width to look for among an item's pictures, twice what is drawn, so
/// that it stays sharp on dense outputs.
const ICON_WIDTH: i32 = 48;

/// An item as it describes itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Description {
    pub shown: TrayItem,
    /// It has nothing to say at the moment, and is not to be shown.
    pub is_passive: bool,
    /// Where its menu is, on the same connection.
    pub menu: Option<String>,
    /// It has no action but its menu.
    pub is_menu: bool,
}

pub fn read(id: &str, properties: &Properties) -> Description {
    let status = text(properties, "Status");
    let mut icons = Vec::new();
    if status.as_deref() == Some("NeedsAttention") {
        icons.extend(pictures(properties, "AttentionIcon"));
    }
    icons.extend(pictures(properties, "Icon"));
    Description {
        shown: TrayItem {
            id: id.to_string(),
            title: text(properties, "Title")
                .or_else(|| text(properties, "Id"))
                .unwrap_or_default(),
            icons,
        },
        is_passive: status.as_deref() == Some("Passive"),
        // Some without a menu say so with a path of their own.
        menu: text(properties, "Menu").filter(|path| path != "/" && path != "/NO_DBUSMENU"),
        is_menu: matches!(
            properties.get("ItemIsMenu").map(|value| &**value),
            Some(Value::Bool(true))
        ),
    }
}

/// The icon of one `kind`: by its name, then as pixels.
fn pictures(properties: &Properties, kind: &str) -> Vec<Picture> {
    let mut pictures = Vec::new();
    if let Some(name) = text(properties, &format!("{kind}Name")) {
        let own = text(properties, "IconThemePath")
            .and_then(|dir| icons::find_in(Path::new(&dir), &name));
        pictures.extend(own.map(Picture::File));
        pictures.push(Picture::Icon(name));
    }
    pictures.extend(
        properties
            .get(&format!("{kind}Pixmap"))
            .and_then(|value| Vec::<(i32, i32, Vec<u8>)>::try_from(value.try_clone().ok()?).ok())
            .and_then(best),
    );
    pictures
}

/// The smallest that is large enough, else the largest.
fn best(mut pixmaps: Vec<(i32, i32, Vec<u8>)>) -> Option<Picture> {
    pixmaps.sort_by_key(|(width, ..)| {
        if *width >= ICON_WIDTH {
            (0, *width)
        } else {
            (1, -width.max(&0))
        }
    });
    pixmaps
        .into_iter()
        .find_map(|(width, height, argb)| to_rgba(width, height, argb))
}

/// From ARGB with the highest byte first.
fn to_rgba(width: i32, height: i32, mut data: Vec<u8>) -> Option<Picture> {
    let (width, height) = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    let size = usize::try_from(u64::from(width) * u64::from(height))
        .ok()?
        .checked_mul(4)?;
    if size == 0 || data.len() < size {
        return None;
    }
    data.truncate(size);
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.rotate_left(1);
    }
    Some(Picture::Pixels {
        width,
        height,
        rgba: data,
    })
}

#[cfg(test)]
mod tests {
    use zbus::zvariant::ObjectPath;

    use super::*;

    fn properties(entries: Vec<(&str, Value<'_>)>) -> Properties {
        entries
            .into_iter()
            .map(|(name, value)| (name.to_string(), value.try_into().unwrap()))
            .collect()
    }

    #[test]
    fn an_item_reads_its_name_first_and_its_pixels_after() {
        let item = read(
            ":1.5/a",
            &properties(vec![
                ("Id", "app".into()),
                ("Title", "".into()),
                ("Status", "Active".into()),
                ("IconName", "app-tray".into()),
                (
                    "IconPixmap",
                    vec![
                        (1, 1, vec![1u8, 2, 3, 4]),
                        (2, 1, vec![255, 10, 20, 30, 0, 0, 0, 0]),
                    ]
                    .into(),
                ),
                ("Menu", ObjectPath::try_from("/MenuBar").unwrap().into()),
            ]),
        );
        assert_eq!(item.shown.title, "app");
        assert_eq!(item.menu.as_deref(), Some("/MenuBar"));
        assert!(!item.is_passive && !item.is_menu);
        assert_eq!(
            item.shown.icons,
            [
                Picture::Icon("app-tray".into()),
                Picture::Pixels {
                    width: 2,
                    height: 1,
                    rgba: vec![10, 20, 30, 255, 0, 0, 0, 0],
                }
            ]
        );
    }

    #[test]
    fn an_icon_asking_for_attention_comes_first() {
        let item = read(
            "x",
            &properties(vec![
                ("Status", "NeedsAttention".into()),
                ("IconName", "calm".into()),
                ("AttentionIconName", "alarm".into()),
            ]),
        );
        assert_eq!(
            item.shown.icons,
            [Picture::Icon("alarm".into()), Picture::Icon("calm".into())]
        );
    }

    #[test]
    fn the_picture_nearest_to_the_wanted_size_is_taken() {
        let of = |width: i32| (width, 1, vec![0; width as usize * 4]);
        let width = |pixmaps| match best(pixmaps) {
            Some(Picture::Pixels { width, .. }) => width,
            _ => 0,
        };
        assert_eq!(width(vec![of(16), of(256), of(64), of(22)]), 64);
        assert_eq!(width(vec![of(16), of(32), of(22)]), 32);
        assert_eq!(width(vec![(64, 64, vec![0; 3]), of(22)]), 22);
        assert_eq!(width(vec![(-1, 5, Vec::new())]), 0);
    }
}
