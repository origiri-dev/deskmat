//! The picture of a notification, from its hints.

use std::collections::HashMap;
use std::path::PathBuf;

use deskmat_core::models::NotificationImage;
use zbus::zvariant::{Structure, Value};

use crate::uri;

/// In the order the specification gives: pixels, a path, the application's icon.
pub fn from_hints(hints: &HashMap<String, Value<'_>>, app_icon: &str) -> Option<NotificationImage> {
    let pixels = |name| match hints.get(name) {
        Some(Value::Structure(raw)) => from_pixels(raw),
        _ => None,
    };
    let named = |name| match hints.get(name) {
        Some(Value::Str(text)) => from_name(text),
        _ => None,
    };
    pixels("image-data")
        .or_else(|| pixels("image_data"))
        .or_else(|| named("image-path"))
        .or_else(|| named("image_path"))
        .or_else(|| from_name(app_icon))
        .or_else(|| pixels("icon_data"))
        .or_else(|| named("desktop-entry"))
}

fn from_name(name: &str) -> Option<NotificationImage> {
    if name.is_empty() {
        return None;
    }
    Some(if let Some(path) = uri::file(name) {
        NotificationImage::File(path)
    } else if name.starts_with('/') {
        NotificationImage::File(PathBuf::from(name))
    } else {
        NotificationImage::Icon(name.to_string())
    })
}

/// `(width, height, rowstride, has_alpha, bits_per_sample, channels, data)`
fn from_pixels(raw: &Structure<'_>) -> Option<NotificationImage> {
    let [
        Value::I32(width),
        Value::I32(height),
        Value::I32(stride),
        Value::Bool(_),
        Value::I32(8),
        Value::I32(channels @ (3 | 4)),
        Value::Array(data),
    ] = raw.fields()
    else {
        return None;
    };
    let data = Vec::<u8>::try_from(data.try_clone().ok()?).ok()?;
    to_rgba(
        usize::try_from(*width).ok()?,
        usize::try_from(*height).ok()?,
        usize::try_from(*stride).ok()?,
        *channels as usize,
        &data,
    )
}

fn to_rgba(
    width: usize,
    height: usize,
    stride: usize,
    channels: usize,
    data: &[u8],
) -> Option<NotificationImage> {
    let row = width.checked_mul(channels)?;
    // Sizes come from the application: check them before trusting the data.
    let needed = height
        .checked_sub(1)?
        .checked_mul(stride)?
        .checked_add(row)?;
    if row == 0 || stride < row || data.len() < needed {
        return None;
    }
    let mut rgba = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for pixel in data[y * stride..][..row].chunks_exact(channels) {
            rgba.extend_from_slice(&pixel[..3]);
            rgba.push(pixel.get(3).copied().unwrap_or(255));
        }
    }
    Some(NotificationImage::Pixels {
        width: width as u32,
        height: height as u32,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_lose_their_padding_and_gain_alpha() {
        let data = [1, 2, 3, 0, 4, 5, 6];
        assert_eq!(
            to_rgba(1, 2, 4, 3, &data),
            Some(NotificationImage::Pixels {
                width: 1,
                height: 2,
                rgba: vec![1, 2, 3, 255, 4, 5, 6, 255],
            })
        );
    }

    #[test]
    fn sizes_that_do_not_fit_the_data_are_refused() {
        assert_eq!(to_rgba(100, 100, 400, 4, &[0; 16]), None);
        assert_eq!(to_rgba(usize::MAX, 2, 4, 4, &[0; 16]), None);
        assert_eq!(to_rgba(0, 0, 0, 4, &[]), None);
    }

    #[test]
    fn names_and_paths_are_told_apart() {
        assert_eq!(from_name(""), None);
        assert_eq!(
            from_name("file:///a/b.png"),
            Some(NotificationImage::File("/a/b.png".into()))
        );
        assert_eq!(
            from_name("firefox"),
            Some(NotificationImage::Icon("firefox".into()))
        );
    }
}
