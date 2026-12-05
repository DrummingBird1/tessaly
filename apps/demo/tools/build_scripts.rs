//! Builds the game's scripts in `scripts/` into WebAssembly components in
//! `assets/scripts`, and records what they were built from, so a test can
//! tell when a compiled script is older than its source.
//!
//! ```text
//! rustup target add wasm32-unknown-unknown
//! cargo run -p tessaly_demo --bin build_scripts
//! ```

use std::path::Path;
use std::process::{Command, ExitCode};

include!("../src/source_hash.rs");

fn main() -> ExitCode {
    let demo = Path::new(env!("CARGO_MANIFEST_DIR"));
    let scripts = demo.join("scripts");
    let target = demo.join("../../target/demo-scripts");
    let status = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned()))
        .args([
            "build",
            "--release",
            "--locked",
            "--target",
            "wasm32-unknown-unknown",
        ])
        .current_dir(&scripts)
        .env("CARGO_TARGET_DIR", &target)
        .status();
    match status {
        Ok(status) if status.success() => {}
        Ok(status) => {
            eprintln!("building the scripts failed: {status}");
            return ExitCode::FAILURE;
        }
        Err(err) => {
            eprintln!("cannot run cargo: {err}");
            return ExitCode::FAILURE;
        }
    }
    let out = demo.join("assets/scripts");
    if let Err(err) = std::fs::create_dir_all(&out) {
        eprintln!("{}: {err}", out.display());
        return ExitCode::FAILURE;
    }
    let mut manifest =
        String::from("# Written by `cargo run -p tessaly_demo --bin build_scripts`.\n");
    for script in SCRIPTS {
        let module = target
            .join("wasm32-unknown-unknown/release")
            .join(format!("{script}.wasm"));
        let bytes = match std::fs::read(&module) {
            Ok(bytes) => bytes,
            Err(err) => {
                eprintln!("{}: {err}", module.display());
                return ExitCode::FAILURE;
            }
        };
        let component = match wit_component::ComponentEncoder::default()
            .module(&bytes)
            .and_then(|encoder| encoder.validate(true).encode())
        {
            Ok(component) => component,
            Err(err) => {
                eprintln!("{script}: {err:#}");
                return ExitCode::FAILURE;
            }
        };
        let path = out.join(format!("{script}.wasm"));
        if let Err(err) = std::fs::write(&path, &component) {
            eprintln!("{}: {err}", path.display());
            return ExitCode::FAILURE;
        }
        println!("{} ({} bytes)", path.display(), component.len());
        manifest.push_str(&format!("{script} {:016x}\n", source_hash(demo, script)));
    }
    let path = out.join("manifest.txt");
    if let Err(err) = std::fs::write(&path, manifest) {
        eprintln!("{}: {err}", path.display());
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
