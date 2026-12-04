//! The examples as an Android app: the atrium first, where the left half of
//! the screen moves and the right half looks around; each tap moves on to the
//! next scene (PBR scene, textured mesh, cube field, triangle, then back).
//!
//! Needs the Android NDK and `cargo-apk` (see CONTRIBUTING.md):
//!
//! ```text
//! cargo apk run -p tessaly_render --example android_app --target aarch64-linux-android
//! cargo apk run -p tessaly_render --example android_app --target x86_64-linux-android  # emulator
//! adb logcat -s tessaly
//! ```
//!
//! On other systems this example builds to an empty library.

#[cfg(target_os = "android")]
mod common;

#[cfg(target_os = "android")]
mod app {
    use super::common::mobile::Scenes;
    use winit::platform::android::activity::AndroidApp;

    /// The entry point that `android-activity` calls on its own thread.
    // SAFETY: `android_main` is the one symbol of this name in the library,
    // with the signature that `android-activity` declares for it.
    #[unsafe(no_mangle)]
    fn android_main(app: AndroidApp) {
        super::common::run_android::<Scenes>(app);
    }
}
