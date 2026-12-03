//! Recompiling shaders when their sources change, for hot-reload.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use tessaly_core::watch::{FileWatcher, WatchError};

use crate::compiler::{CompileOptions, CompiledShader, Compiler};
use crate::manifest;
use crate::{Result, io_error};

/// A shader that was recompiled because its source, or a module it uses,
/// changed.
#[derive(Debug)]
pub struct ReloadedShader {
    /// The stem of the source file (`pbr` for `pbr.slang`).
    pub name: String,
    /// The source file.
    pub source: PathBuf,
    /// The new module, or the compiler's errors.
    pub result: Result<CompiledShader>,
}

/// Watches a shader directory (laid out as for [`manifest::build`]) and
/// recompiles the shaders whose sources change.
///
/// A changed file with entry points is recompiled on its own. A changed
/// shared module (a file without entry points) recompiles every file with
/// entry points, since any of them may import it. The checked-in SPIR-V is
/// left alone: run `tessaly-shaderc build` before committing.
#[derive(Debug)]
pub struct ShaderReloader {
    compiler: Compiler,
    dir: PathBuf,
    options: CompileOptions,
    watcher: FileWatcher,
}

impl ShaderReloader {
    /// Starts watching `dir`.
    pub fn new(
        compiler: Compiler,
        dir: impl Into<PathBuf>,
    ) -> std::result::Result<Self, WatchError> {
        let dir = dir.into();
        let mut watcher = FileWatcher::new()?;
        watcher.watch(&dir)?;
        let options = CompileOptions {
            include_dirs: vec![dir.clone()],
            ..CompileOptions::default()
        };
        Ok(Self {
            compiler,
            dir,
            options,
            watcher,
        })
    }

    /// The watched directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Recompiles the shaders affected by changes since the last call.
    /// Compiling runs on the calling thread and takes a moment per shader.
    pub fn poll(&mut self) -> Vec<ReloadedShader> {
        let changed: Vec<PathBuf> = self
            .watcher
            .changed()
            .into_iter()
            .filter(|path| path.extension().is_some_and(|ext| ext == "slang"))
            .collect();
        if changed.is_empty() {
            return Vec::new();
        }
        let mut to_compile = Vec::new();
        for path in changed {
            match has_entry_points(&path) {
                Ok(true) => to_compile.push(path),
                // A shared module: every shader may use it.
                Ok(false) => match manifest::sources(&self.dir) {
                    Ok(sources) => to_compile.extend(
                        sources
                            .into_iter()
                            .filter(|s| has_entry_points(s).unwrap_or(false)),
                    ),
                    Err(e) => log::warn!("shader reload: {e}"),
                },
                Err(e) => log::warn!("shader reload: {e}"),
            }
        }
        // The watcher and the directory listing may spell the same file
        // differently; one compile per file, in name order.
        let to_compile: BTreeMap<PathBuf, PathBuf> = to_compile
            .into_iter()
            .map(|path| (path.canonicalize().unwrap_or_else(|_| path.clone()), path))
            .collect();
        to_compile
            .into_values()
            .map(|source| ReloadedShader {
                name: source
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                result: self.compiler.compile(&source, &self.options),
                source,
            })
            .collect()
    }
}

/// Whether a Slang file declares entry points, as [`manifest::build`]
/// decides it.
fn has_entry_points(path: &Path) -> Result<bool> {
    let text = std::fs::read_to_string(path).map_err(io_error(path))?;
    Ok(text.contains("[shader("))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    const MODULE: &str = "float brightness() { return 0.5; }
";
    const SHADER: &str = r#"#include "common.slang"
[shader("fragment")]
float4 fs_main() : SV_Target { return float4(brightness(), 0.0, 0.0, 1.0); }
"#;

    fn wait_for(reloader: &mut ShaderReloader, count: usize) -> Vec<ReloadedShader> {
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut reloaded = Vec::new();
        while reloaded.len() < count {
            assert!(Instant::now() < deadline, "only {} reloads", reloaded.len());
            reloaded.extend(reloader.poll());
            std::thread::sleep(Duration::from_millis(20));
        }
        reloaded
    }

    #[test]
    fn recompiles_changed_shaders_and_their_users() {
        let Ok(compiler) = Compiler::find() else {
            eprintln!("skipped: slangc not found");
            return;
        };
        let dir = std::env::temp_dir().join(format!("tessaly-reload-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("common.slang"), MODULE).unwrap();
        std::fs::write(dir.join("red.slang"), SHADER).unwrap();
        std::fs::write(
            dir.join("green.slang"),
            SHADER.replace("brightness(), 0.0", "0.0, brightness()"),
        )
        .unwrap();

        let mut reloader = ShaderReloader::new(compiler, &dir).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(reloader.poll().is_empty());

        // Editing a shader recompiles that shader.
        std::fs::write(dir.join("red.slang"), SHADER.replace("1.0)", "0.5)")).unwrap();
        let reloaded = wait_for(&mut reloader, 1);
        assert_eq!(reloaded.len(), 1);
        assert_eq!(reloaded[0].name, "red");
        assert!(!reloaded[0].result.as_ref().unwrap().code.is_empty());

        // Editing the shared module recompiles every shader, in name order.
        std::fs::write(dir.join("common.slang"), MODULE.replace("0.5", "0.25")).unwrap();
        let reloaded = wait_for(&mut reloader, 2);
        let names: Vec<_> = reloaded.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["green", "red"]);

        // A compile error is reported, not fatal.
        std::fs::write(dir.join("green.slang"), "this is not slang [shader(").unwrap();
        let reloaded = wait_for(&mut reloader, 1);
        assert!(reloaded[0].result.is_err());

        drop(reloader);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
