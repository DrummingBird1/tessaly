//! The examples as an iOS app: the same scenes as the Android app, in one
//! app; each tap moves on to the next scene.
//!
//! Build and wrap it into an app bundle with `tools/ios/bundle.sh`, on a
//! Mac with Xcode's command-line tools (see CONTRIBUTING.md):
//!
//! ```text
//! tools/ios/bundle.sh --simulator --run
//! ```
//!
//! On other systems this example only says so.

#[cfg(target_os = "ios")]
mod common;

#[cfg(target_os = "ios")]
fn main() -> std::process::ExitCode {
    common::run::<common::mobile::Scenes>()
}

#[cfg(not(target_os = "ios"))]
fn main() {
    eprintln!("ios_app runs on iOS; build it with tools/ios/bundle.sh");
}
