//! The shell's theme: one [`Appearance`] keeps every shell window up to date.

use crate::Tokens;

origiri_appearance::bind_tokens!(pub Theme = Tokens);

/// The theme of the shell's windows. Attach each window to it.
pub type Appearance = origiri_appearance::Appearance<Theme>;

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use deskmat_core::config::DeskmatConfig;
    use slint::ComponentHandle;
    use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
    use slint::platform::{Platform, PlatformError, WindowAdapter};

    use super::*;
    use crate::{LauncherWindow, MainBar};

    struct TestPlatform;

    impl Platform for TestPlatform {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
            Ok(MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer))
        }
    }

    #[test]
    fn every_attached_window_follows_the_system() {
        slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
        let bar = MainBar::new().unwrap();
        let launcher = LauncherWindow::new().unwrap();
        let appearance = Appearance::manual(DeskmatConfig::default().theme.to_settings());
        appearance.attach(&bar);
        appearance.attach(&launcher);

        let mut system = appearance.system();
        system.desktop_palette = None;
        let mut shown = Vec::new();
        for scheme in [
            origiri_theme::ColorScheme::Light,
            origiri_theme::ColorScheme::Dark,
        ] {
            system.color_scheme = scheme;
            appearance.system_changed(system);
            let surface = bar.global::<Tokens>().get_surface();
            assert_eq!(surface, launcher.global::<Tokens>().get_surface());
            shown.push(surface);
        }
        assert_ne!(shown[0], shown[1]);
    }
}
