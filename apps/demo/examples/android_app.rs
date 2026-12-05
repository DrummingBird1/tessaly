//! Beacons as an Android app. Needs the Android NDK and `cargo-apk` (see
//! CONTRIBUTING.md):
//!
//! ```text
//! cargo apk run -p tessaly_demo --example android_app --target aarch64-linux-android
//! cargo apk run -p tessaly_demo --example android_app --target x86_64-linux-android  # emulator
//! adb logcat -s beacons
//! ```
//!
//! On other systems this example builds to an empty library.

// The game's modules, as `src/main.rs` declares them, without its `main`.
#[cfg(target_os = "android")]
#[path = "../src/app.rs"]
// Recording, replays and screenshots are desktop options.
#[allow(dead_code)]
mod app;
#[cfg(target_os = "android")]
#[path = "../src/components.rs"]
mod components;
#[cfg(target_os = "android")]
#[path = "../src/game.rs"]
mod game;
#[cfg(target_os = "android")]
#[path = "../src/lang.rs"]
mod lang;
#[cfg(target_os = "android")]
#[path = "../src/menu.rs"]
mod menu;
#[cfg(target_os = "android")]
#[path = "../src/replay.rs"]
// Recording and replays are desktop options.
#[allow(dead_code)]
mod replay;
#[cfg(target_os = "android")]
#[path = "../src/touch.rs"]
mod touch;

#[cfg(target_os = "android")]
mod entry {
    use std::ffi::CString;
    use std::io::Read;
    use std::path::{Path, PathBuf};

    use winit::event_loop::EventLoop;
    use winit::platform::android::EventLoopBuilderExtAndroid;
    use winit::platform::android::activity::AndroidApp;

    use super::app;
    use super::game::Game;
    use super::lang::Language;
    use super::menu::Screen;
    use tessaly::gpu::Backend;

    /// The entry point that `android-activity` calls on its own thread.
    // SAFETY: `android_main` is the one symbol of this name in the library,
    // with the signature that `android-activity` declares for it.
    #[unsafe(no_mangle)]
    fn android_main(app: AndroidApp) {
        run_android(app);
    }

    /// Playing in a window with the assets in `assets`.
    fn args(assets: PathBuf) -> app::Args {
        app::Args {
            assets,
            replay: None,
            record: None,
            language: Language::default(),
            screen: Screen::Title,
            touch: false,
            frames: None,
            screenshot: None,
            backend: Backend::from_env(),
        }
    }

    /// Runs the game. The assets come out of the APK into the app's own
    /// storage on every start, since the game reads them as files.
    fn run_android(app: AndroidApp) {
        android_logger::init_once(
            android_logger::Config::default()
                .with_max_level(log::LevelFilter::Info)
                .with_tag("beacons"),
        );
        let Some(data) = app.internal_data_path() else {
            log::error!("the app has no storage of its own");
            return;
        };
        let assets = data.join("assets");
        if let Err(err) = extract_assets(&app, &assets) {
            log::error!("cannot extract the assets: {err}");
            return;
        }
        let game = match Game::new(&assets, true) {
            Ok(game) => game,
            Err(err) => {
                log::error!("{err}");
                return;
            }
        };
        let event_loop = match EventLoop::builder().with_android_app(app).build() {
            Ok(event_loop) => event_loop,
            Err(err) => {
                log::error!("failed to create the event loop: {err}");
                return;
            }
        };
        let code = app::play(event_loop, args(assets), game, false);
        log::info!("exiting: {code:?}");
    }

    /// Copies the APK's assets, one directory deep, into `target`.
    fn extract_assets(app: &AndroidApp, target: &Path) -> std::io::Result<()> {
        let manager = app.asset_manager();
        for dir in ["models", "scenes", "scripts", "sounds"] {
            std::fs::create_dir_all(target.join(dir))?;
            let dir_name = CString::new(dir).expect("no NUL in the name");
            let Some(files) = manager.open_dir(&dir_name) else {
                continue;
            };
            for file in files {
                let name = file.to_string_lossy().into_owned();
                let path = CString::new(format!("{dir}/{name}")).expect("no NUL in the name");
                let Some(mut asset) = manager.open(&path) else {
                    continue;
                };
                let mut bytes = Vec::new();
                asset.read_to_end(&mut bytes)?;
                std::fs::write(target.join(dir).join(&name), bytes)?;
            }
        }
        Ok(())
    }
}
