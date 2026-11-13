//! `deskmat-settings`: Standalone settings window for `deskmat`.

use anyhow::Result;
use deskmat_core::config::{AnchorPosition, DeskmatConfig};
use deskmat_ipc::{default_socket_path, send_command, IpcCommand};
use origiri_theme::os::{ColorScheme, OsTheme};
use origiri_theme::{BorderWidth, MaterialSettings, MaterialVariant, ResolvedTheme, Rgba, ThemeSettings};
use slint::{Color, ComponentHandle};

slint::include_modules!();

fn to_slint_color(rgba: Rgba) -> Color {
    Color::from_argb_u8(rgba.a, rgba.r, rgba.g, rgba.b)
}

fn system_theme_settings(os: &OsTheme) -> ThemeSettings {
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

fn apply_resolved(window: &SettingsWindow, theme: &ResolvedTheme) {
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

fn apply_os(window: &SettingsWindow, os: &OsTheme) {
    let resolved = origiri_theme::resolve(&system_theme_settings(os));
    apply_resolved(window, &resolved);
}

fn populate(window: &SettingsWindow, cfg: &DeskmatConfig) {
    window.set_position_top(cfg.bar.position == AnchorPosition::Top);
    window.set_bar_height(cfg.bar.height.to_string().into());
    window.set_margin_top(cfg.bar.margin_top.to_string().into());
    window.set_margin_bottom(cfg.bar.margin_bottom.to_string().into());
    window.set_margin_left(cfg.bar.margin_left.to_string().into());
    window.set_margin_right(cfg.bar.margin_right.to_string().into());
    window.set_exclusive_zone(cfg.bar.exclusive_zone);

    window.set_launcher_width(cfg.launcher.width.to_string().into());
    window.set_launcher_height(cfg.launcher.height.to_string().into());
    window.set_launcher_max_results(cfg.launcher.max_results.to_string().into());

    window.set_notif_max_visible(cfg.notifications.max_visible.to_string().into());
    window.set_notif_timeout_secs(cfg.notifications.default_timeout_secs.to_string().into());
}

fn collect(window: &SettingsWindow) -> DeskmatConfig {
    let mut cfg = DeskmatConfig::default();
    cfg.bar.position = if window.get_position_top() {
        AnchorPosition::Top
    } else {
        AnchorPosition::Bottom
    };
    cfg.bar.height = window.get_bar_height().parse().unwrap_or(cfg.bar.height);
    cfg.bar.margin_top = window.get_margin_top().parse().unwrap_or(cfg.bar.margin_top);
    cfg.bar.margin_bottom = window.get_margin_bottom().parse().unwrap_or(cfg.bar.margin_bottom);
    cfg.bar.margin_left = window.get_margin_left().parse().unwrap_or(cfg.bar.margin_left);
    cfg.bar.margin_right = window.get_margin_right().parse().unwrap_or(cfg.bar.margin_right);
    cfg.bar.exclusive_zone = window.get_exclusive_zone();

    cfg.launcher.width = window.get_launcher_width().parse().unwrap_or(cfg.launcher.width);
    cfg.launcher.height = window.get_launcher_height().parse().unwrap_or(cfg.launcher.height);
    cfg.launcher.max_results = window
        .get_launcher_max_results()
        .parse()
        .unwrap_or(cfg.launcher.max_results);

    cfg.notifications.max_visible = window
        .get_notif_max_visible()
        .parse()
        .unwrap_or(cfg.notifications.max_visible);
    cfg.notifications.default_timeout_secs = window
        .get_notif_timeout_secs()
        .parse()
        .unwrap_or(cfg.notifications.default_timeout_secs);
    cfg
}

fn main() -> Result<()> {
    let window = SettingsWindow::new()?;

    apply_os(&window, &origiri_theme::os::detect());
    let weak_theme = window.as_weak();
    let _theme_watch = origiri_theme::os::watch(move |os| {
        let _ = weak_theme.upgrade_in_event_loop(move |win| apply_os(&win, &os));
    });

    let config = DeskmatConfig::load_or_default();
    populate(&window, &config);

    let weak_reset = window.as_weak();
    window.on_reset_clicked(move || {
        if let Some(win) = weak_reset.upgrade() {
            populate(&win, &DeskmatConfig::default());
            win.set_status_text("Reset to defaults (unsaved)".into());
        }
    });

    let weak_save = window.as_weak();
    window.on_save_clicked(move || {
        let Some(win) = weak_save.upgrade() else {
            return;
        };
        let cfg = collect(&win);
        let Some(path) = DeskmatConfig::default_config_path() else {
            win.set_status_text("Could not determine config path".into());
            return;
        };
        if let Err(e) = cfg.save_to_file(&path) {
            win.set_status_text(format!("Save failed: {e}").into());
            return;
        }

        let socket = default_socket_path();
        let reload_status = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .ok()
            .map(|rt| rt.block_on(send_command(&socket, &IpcCommand::ReloadConfig)));

        match reload_status {
            Some(Ok(_)) => win.set_status_text(format!("Saved to {} & reloaded", path.display()).into()),
            _ => win.set_status_text(format!("Saved to {} (daemon offline)", path.display()).into()),
        }
    });

    window.run()?;
    Ok(())
}
