//! The system material behind the translucent sidebar: the sidebar material on
//! macOS, Mica on Windows 11.
//!
//! The window is transparent on every system, so the page may leave its
//! sidebar see-through only where something is drawn behind it. Linux and
//! Windows 10 draw nothing, and there the desktop would show through. The page
//! cannot tell these systems apart, so it is told before it first paints.

use tauri::plugin::{Builder, TauriPlugin};
use tauri::window::{Effect, EffectState, EffectsBuilder};
use tauri::{Manager, Runtime};

/// Read by `public/theme-bootstrap.js` and `src/lib/dom/windowMaterial.ts`.
const TELL_THE_PAGE: &str = "window.__SOURCEWORK_WINDOW_MATERIAL__ = true;";

/// The first Windows 11 build, and the first that can draw Mica.
const FIRST_BUILD_WITH_MICA: u32 = 22000;

/// Tells the page whether it has a material to show. Register it on the app
/// builder: the window is created before the setup hook runs.
pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
    let builder = Builder::new("window-material");
    if is_drawn_here() {
        builder.js_init_script(TELL_THE_PAGE).build()
    } else {
        builder.build()
    }
}

/// Puts the material behind the main window, where the system has one.
pub fn apply_to_main_window<R: Runtime>(manager: &impl Manager<R>) {
    if !is_drawn_here() {
        return;
    }
    let Some(window) = manager.get_webview_window("main") else {
        return;
    };
    // Each system uses the effect it knows and passes over the other.
    let effects = EffectsBuilder::new()
        .effects([Effect::Sidebar, Effect::Mica])
        .state(EffectState::FollowsWindowActiveState)
        .build();
    if let Err(error) = window.set_effects(effects) {
        tracing::warn!(%error, "could not put the system material behind the window");
    }
}

fn is_drawn_here() -> bool {
    // On Windows sysinfo reports the build number as the kernel version.
    cfg!(target_os = "macos")
        || (cfg!(windows) && draws_mica(sysinfo::System::kernel_version().ok().as_deref()))
}

/// An unknown build counts as one without Mica: an opaque sidebar is always
/// readable, a see-through one over the desktop is not.
fn draws_mica(windows_build: Option<&str>) -> bool {
    windows_build
        .and_then(|build| build.trim().parse::<u32>().ok())
        .is_some_and(|build| build >= FIRST_BUILD_WITH_MICA)
}

#[cfg(test)]
mod tests {
    use super::draws_mica;

    #[test]
    fn windows_11_draws_mica() {
        assert!(draws_mica(Some("22000")));
        assert!(draws_mica(Some("26100")));
    }

    #[test]
    fn windows_10_and_an_unknown_build_do_not() {
        assert!(!draws_mica(Some("19045")));
        assert!(!draws_mica(Some("")));
        assert!(!draws_mica(Some("10.0.22631")));
        assert!(!draws_mica(None));
    }
}
