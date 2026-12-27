//! Pictures for Slint: icons by name, files and raw pixels.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use deskmat_core::models::Picture;
use deskmat_services::icons::IconTheme;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

/// The size to look icons up in; they are drawn at half of it, so that they
/// stay sharp on dense outputs.
const ICON_SIZE: u16 = 64;

pub struct Pictures {
    theme: IconTheme,
    icons: RefCell<HashMap<String, Option<Image>>>,
    /// The last cover: it is asked for again every second.
    cover: RefCell<Option<(PathBuf, Option<Image>)>>,
}

impl Pictures {
    pub fn new() -> Self {
        Self {
            theme: IconTheme::detect(),
            icons: RefCell::default(),
            cover: RefCell::default(),
        }
    }

    /// The icon called `name`, which may also be a path.
    pub fn icon(&self, name: &str) -> Option<Image> {
        if let Some(known) = self.icons.borrow().get(name) {
            return known.clone();
        }
        let icon = self
            .theme
            .find(name, ICON_SIZE)
            .and_then(|path| load(&path));
        self.icons
            .borrow_mut()
            .insert(name.to_string(), icon.clone());
        icon
    }

    pub fn cover(&self, path: &Path) -> Option<Image> {
        let mut last = self.cover.borrow_mut();
        if let Some((known, cover)) = &*last
            && known == path
        {
            return cover.clone();
        }
        let cover = load(path);
        *last = Some((path.to_path_buf(), cover.clone()));
        cover
    }

    pub fn picture(&self, picture: &Picture) -> Option<Image> {
        match picture {
            Picture::Icon(name) => self.icon(name),
            Picture::File(path) => load(path),
            Picture::Pixels {
                width,
                height,
                rgba,
            } => Some(Image::from_rgba8(
                SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(rgba, *width, *height),
            )),
            Picture::Encoded(data) => Image::load_from_data(data, None).ok(),
        }
    }
}

fn load(path: &Path) -> Option<Image> {
    Image::load_from_path(path)
        .inspect_err(|_| tracing::debug!("Not a picture Slint reads: {}", path.display()))
        .ok()
}
