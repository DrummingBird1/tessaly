//! Compiles a directory of Slang shaders into checked-in SPIR-V.
//!
//! ```text
//! tessaly-shaderc build <dir>   compile <dir>/*.slang into <dir>/spirv/
//! tessaly-shaderc check <dir>   fail if a source changed since the last build
//! ```
//!
//! `build` needs `slangc` (from the Vulkan SDK, or set `TESSALY_SLANGC`);
//! `check` does not.

use std::path::PathBuf;
use std::process::ExitCode;

use tessaly_shader::{Compiler, manifest};

fn usage() -> ExitCode {
    eprintln!("usage: tessaly-shaderc <build|check> <shader-dir>");
    ExitCode::FAILURE
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [command, dir] = args.as_slice() else {
        return usage();
    };
    let dir = PathBuf::from(dir);
    match command.as_str() {
        "build" => {
            let compiler = match Compiler::find() {
                Ok(compiler) => compiler,
                Err(err) => {
                    eprintln!("error: {err}");
                    return ExitCode::FAILURE;
                }
            };
            println!(
                "using {} ({})",
                compiler.path().display(),
                compiler.version()
            );
            match manifest::build(&compiler, &dir) {
                Ok(written) => {
                    for path in written {
                        println!("wrote {}", path.display());
                    }
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("error: {err}");
                    ExitCode::FAILURE
                }
            }
        }
        "check" => match manifest::check(&dir) {
            Ok(stale) if stale.is_empty() => {
                println!("SPIR-V in {} is up to date", dir.display());
                ExitCode::SUCCESS
            }
            Ok(stale) => {
                eprintln!(
                    "out of date: {}; run `cargo run -p tessaly_shader -- build {}`",
                    stale.join(", "),
                    dir.display()
                );
                ExitCode::FAILURE
            }
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::FAILURE
            }
        },
        _ => usage(),
    }
}
