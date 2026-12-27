//! The configuration on the settings screen.

use deskmat_core::config::{BarPosition, DeskmatConfig, NotificationPosition};
use origiri_settings::{ACCENT_SWATCHES, theme_options};
use origiri_theme::palette::RgbColor;
use origiri_theme::{ColorScheme, Environment, MaterialSupport, Platform, SystemAppearance};
use slint::{Color, ComponentHandle, ModelRc, VecModel};

use crate::{Config, SettingsColor, SettingsSearch, SettingsWindow, ThemeOption};

fn color(color: RgbColor) -> Color {
    Color::from_rgb_u8(color.r, color.g, color.b)
}

fn hex(color: Color) -> String {
    RgbColor::new(color.red(), color.green(), color.blue()).to_hex()
}

/// The light or the dark themes to choose from.
fn themes(kind: ColorScheme) -> ModelRc<ThemeOption> {
    ModelRc::new(VecModel::from_iter(theme_options(kind).into_iter().map(
        |theme| ThemeOption {
            id: theme.id.into(),
            name: theme.name.into(),
            background: color(theme.background),
            surface: color(theme.surface),
            accent: color(theme.accent),
        },
    )))
}

/// Give the screen what does not depend on the configuration.
pub fn prepare(window: &SettingsWindow, system: SystemAppearance) {
    window
        .global::<SettingsSearch>()
        .on_matches(|words, text| origiri_settings::matches(&words, &text));
    let colors = window.global::<SettingsColor>();
    colors.on_format(|value| hex(value).into());
    colors.on_parse(|text, otherwise| RgbColor::from_hex(&text).map_or(otherwise, color));

    let ui = window.global::<Config>();
    ui.set_light_themes(themes(ColorScheme::Light));
    ui.set_dark_themes(themes(ColorScheme::Dark));
    ui.set_accent_swatches(ModelRc::new(VecModel::from_iter(
        ACCENT_SWATCHES.into_iter().map(color),
    )));
    let environment = Environment {
        platform: Platform::current(),
        system,
        materials: MaterialSupport::NONE,
    };
    ui.set_system_has_colors(environment.has_own_colors());
}

/// Show `config`.
pub fn show(window: &SettingsWindow, config: &DeskmatConfig) {
    let ui = window.global::<Config>();

    let theme = &config.theme;
    ui.set_theme_mode(theme.mode.as_str().into());
    ui.set_theme_system_colors(theme.system_colors);
    ui.set_theme_light(theme.light.as_str().into());
    ui.set_theme_dark(theme.dark.as_str().into());
    ui.set_accent(theme.accent.as_str().into());
    ui.set_accent_color(color(
        RgbColor::from_hex(&theme.accent_color).unwrap_or(ACCENT_SWATCHES[0]),
    ));
    ui.set_corner_radius(theme.corner_radius.as_str().into());
    ui.set_border_width(theme.border_width.as_str().into());
    ui.set_spacing(theme.spacing.as_str().into());
    ui.set_animation(theme.animation.as_str().into());

    let bar = &config.bar;
    ui.set_bar_position(
        match bar.position {
            BarPosition::Top => "top",
            BarPosition::Bottom => "bottom",
            BarPosition::Left => "left",
            BarPosition::Right => "right",
        }
        .into(),
    );
    ui.set_bar_thickness(bar.thickness as f32);
    ui.set_bar_opacity(bar.opacity);
    ui.set_bar_edge_gap(bar.edge_gap as f32);
    ui.set_bar_end_gap(bar.end_gap as f32);
    ui.set_bar_window_gap(bar.window_gap as f32);
    ui.set_bar_exclusive(bar.exclusive_zone);

    let launcher = &config.launcher;
    ui.set_launcher_width(launcher.width as f32);
    ui.set_launcher_height(launcher.height as f32);
    ui.set_launcher_results(launcher.max_results as f32);

    let notifications = &config.notifications;
    ui.set_notifications_position(
        match notifications.position {
            NotificationPosition::TopLeft => "top-left",
            NotificationPosition::TopRight => "top-right",
            NotificationPosition::BottomLeft => "bottom-left",
            NotificationPosition::BottomRight => "bottom-right",
        }
        .into(),
    );
    ui.set_notifications_width(notifications.width as f32);
    ui.set_notifications_visible(notifications.max_visible as f32);
    ui.set_notifications_seconds(notifications.default_timeout_secs as f32);
}

/// Put what the screen shows into `config`.
pub fn read(window: &SettingsWindow, config: &mut DeskmatConfig) {
    let ui = window.global::<Config>();

    let theme = &mut config.theme;
    theme.mode = ui.get_theme_mode().into();
    theme.system_colors = ui.get_theme_system_colors();
    theme.light = ui.get_theme_light().into();
    theme.dark = ui.get_theme_dark().into();
    theme.accent = ui.get_accent().into();
    theme.accent_color = hex(ui.get_accent_color());
    theme.corner_radius = ui.get_corner_radius().into();
    theme.border_width = ui.get_border_width().into();
    theme.spacing = ui.get_spacing().into();
    theme.animation = ui.get_animation().into();

    let bar = &mut config.bar;
    bar.position = match ui.get_bar_position().as_str() {
        "bottom" => BarPosition::Bottom,
        "left" => BarPosition::Left,
        "right" => BarPosition::Right,
        _ => BarPosition::Top,
    };
    bar.thickness = ui.get_bar_thickness().round() as u32;
    bar.opacity = (ui.get_bar_opacity() * 100.0).round() / 100.0;
    bar.edge_gap = ui.get_bar_edge_gap().round() as i32;
    bar.end_gap = ui.get_bar_end_gap().round() as i32;
    bar.window_gap = ui.get_bar_window_gap().round() as i32;
    bar.exclusive_zone = ui.get_bar_exclusive();

    let launcher = &mut config.launcher;
    launcher.width = ui.get_launcher_width().round() as u32;
    launcher.height = ui.get_launcher_height().round() as u32;
    launcher.max_results = ui.get_launcher_results().round() as usize;

    let notifications = &mut config.notifications;
    notifications.position = match ui.get_notifications_position().as_str() {
        "top-left" => NotificationPosition::TopLeft,
        "bottom-left" => NotificationPosition::BottomLeft,
        "bottom-right" => NotificationPosition::BottomRight,
        _ => NotificationPosition::TopRight,
    };
    notifications.width = ui.get_notifications_width().round() as u32;
    notifications.max_visible = ui.get_notifications_visible().round() as usize;
    notifications.default_timeout_secs = ui.get_notifications_seconds().round() as u32;
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use deskmat_core::config::{BarConfig, LauncherConfig, NotificationConfig, TaskbarConfig};
    use origiri_settings::ThemeChoice;
    use slint::PlatformError;
    use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
    use slint::platform::{Platform, WindowAdapter};

    use super::*;

    struct TestPlatform;

    impl Platform for TestPlatform {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
            Ok(MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer))
        }
    }

    #[test]
    fn every_setting_survives_the_screen() {
        slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
        let window = SettingsWindow::new().unwrap();
        // Nothing here is a default, so nothing can be forgotten unnoticed.
        let config = DeskmatConfig {
            bar: BarConfig {
                position: BarPosition::Left,
                thickness: 33,
                edge_gap: 1,
                end_gap: 2,
                window_gap: 3,
                exclusive_zone: false,
                opacity: 0.35,
            },
            // It is changed on the bar itself.
            taskbar: TaskbarConfig::default(),
            launcher: LauncherConfig {
                width: 700,
                height: 500,
                max_results: 12,
                // It is changed in the launcher itself.
                pinned: Vec::new(),
            },
            notifications: NotificationConfig {
                position: NotificationPosition::BottomLeft,
                max_visible: 3,
                default_timeout_secs: 9,
                width: 420,
            },
            theme: ThemeChoice {
                mode: "dark".into(),
                system_colors: false,
                light: "blender/light".into(),
                dark: "blender/dark".into(),
                accent: "custom".into(),
                accent_color: "#123456".into(),
                corner_radius: "large".into(),
                border_width: "thick".into(),
                animation: "fast".into(),
                spacing: "wide".into(),
            },
        };
        for config in [config, DeskmatConfig::default()] {
            show(&window, &config);
            let mut read_back = DeskmatConfig::default();
            read(&window, &mut read_back);
            assert_eq!(read_back, config);
        }
    }
}
