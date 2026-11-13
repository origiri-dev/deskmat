//! System theme detection and token application via `origiri-theme`.

use origiri_theme::os::{ColorScheme, OsTheme, Watch};
use origiri_theme::{
    BorderWidth, MaterialSettings, MaterialVariant, ResolvedTheme, Rgba, ThemeSettings,
};
use slint::{Color, ComponentHandle};

use crate::{MainBar, Tokens};

/// Convert an `origiri-theme` [`Rgba`] value to a [`slint::Color`].
pub fn to_slint_color(rgba: Rgba) -> Color {
    Color::from_argb_u8(rgba.a, rgba.r, rgba.g, rgba.b)
}

/// Build [`ThemeSettings`] from an OS appearance snapshot.
pub fn system_theme_settings(os: &OsTheme) -> ThemeSettings {
    let is_dark = os.color_scheme == ColorScheme::Dark;

    let mut settings = if let Some(full_palette) = os.full_palette {
        let variant = if is_dark { "dark" } else { "light" };
        let mut s = ThemeSettings::preset(variant, os.accent);
        s.preset_override = Some(full_palette);
        s
    } else if let Some(seed) = os.accent {
        ThemeSettings::material(MaterialSettings {
            seed,
            variant: MaterialVariant::TonalSpot,
            is_dark,
            ..Default::default()
        })
    } else {
        let variant = if is_dark { "dark" } else { "light" };
        ThemeSettings::preset(variant, None)
    };
    settings.border_width = BorderWidth::Disabled;
    settings
}

/// Push a [`ResolvedTheme`] into Slint's global [`Tokens`].
pub fn apply_resolved(window: &MainBar, theme: &ResolvedTheme) {
    let tokens = window.global::<Tokens>();

    origiri::push_color_tokens!(&tokens, theme.colors, to_slint_color);

    tokens.set_corner_radius(theme.shape.corner_radius_px);
    tokens.set_border_width(theme.shape.border_width_px);

    tokens.set_spacing_small(theme.spacing.small_px);
    tokens.set_spacing_medium(theme.spacing.medium_px);
    tokens.set_spacing_large(theme.spacing.large_px);

    tokens.set_anim_very_short(theme.animation.very_short_ms);
    tokens.set_anim_short(theme.animation.short_ms);
    tokens.set_anim_long(theme.animation.long_ms);
    tokens.set_anim_very_long(theme.animation.very_long_ms);
}

/// Apply an OS theme snapshot to `window`.
pub fn apply_os(window: &MainBar, os: &OsTheme) {
    let settings = system_theme_settings(os);
    let resolved = origiri_theme::resolve(&settings);
    apply_resolved(window, &resolved);
}

/// Detect and apply the current OS theme once.
pub fn apply_system(window: &MainBar) {
    apply_os(window, &origiri_theme::os::detect());
}

/// Watch OS appearance changes and re-apply tokens on the Slint event loop.
///
/// Keep the returned [`Watch`] guard alive for as long as live updates are desired.
pub fn follow_system(window: &MainBar) -> Option<Watch> {
    let weak = window.as_weak();
    match origiri_theme::os::watch(move |os| {
        let _ = weak.upgrade_in_event_loop(move |window| apply_os(&window, &os));
    }) {
        Ok(guard) => Some(guard),
        Err(e) => {
            tracing::warn!("Failed to watch OS theme changes: {e}");
            None
        }
    }
}
