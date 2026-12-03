//! Builds the scripts in `scripts/` into WebAssembly components in
//! `scripts/compiled`, and records what they were built from.
//!
//! ```text
//! rustup target add wasm32-unknown-unknown
//! cargo run -p tessaly_script --example build_scripts
//! ```
//!
//! Your own scripts build the same way: compile a `cdylib` that uses
//! `wit-bindgen` for `wasm32-unknown-unknown`, then turn the module into a
//! component, here with the `wit-component` crate or with
//! `wasm-tools component new`.

use std::path::Path;
use std::process::{Command, ExitCode};

include!("../scripts/source_hash.rs");

fn main() -> ExitCode {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let scripts = crate_dir.join("scripts");
    let target = crate_dir.join("../../target/scripts");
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
    let out = scripts.join("compiled");
    std::fs::create_dir_all(&out).expect("create scripts/compiled");
    let mut manifest =
        String::from("# Written by `cargo run -p tessaly_script --example build_scripts`.\n");
    for script in SCRIPTS {
        let module = target
            .join("wasm32-unknown-unknown/release")
            .join(format!("{script}.wasm"));
        let bytes = std::fs::read(&module).unwrap_or_else(|e| panic!("{}: {e}", module.display()));
        let component = wit_component::ComponentEncoder::default()
            .module(&bytes)
            .and_then(|encoder| encoder.validate(true).encode())
            .unwrap_or_else(|e| panic!("{script}: {e:#}"));
        let path = out.join(format!("{script}.wasm"));
        std::fs::write(&path, &component).expect("write the component");
        println!("{} ({} bytes)", path.display(), component.len());
        manifest.push_str(&format!(
            "{script} {:016x}\n",
            source_hash(crate_dir, script)
        ));
    }
    std::fs::write(out.join("manifest.txt"), manifest).expect("write the manifest");
    ExitCode::SUCCESS
}
