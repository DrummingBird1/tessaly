//! Checked-in compiled shaders and their manifest.
//!
//! Engine and example shaders live as `*.slang` files in a directory. The
//! `tessaly-shaderc build <dir>` tool compiles every file with entry points
//! into `<dir>/spirv/<name>.spv` for Vulkan and, unless asked not to, into
//! `<dir>/dxil/<name>.<entry point>.dxil` for Direct3D 12 and
//! `<dir>/msl/<name>.metal` for Metal, and records the
//! hash of every `*.slang` file in `<dir>/spirv/manifest.txt`. [`check`] compares those hashes with the
//! sources, so a test can catch a shader that was edited but not recompiled,
//! even on machines without `slangc`.

use std::path::{Path, PathBuf};

use crate::compiler::{CompileOptions, Compiler};
use crate::hash::content_hash;
use crate::{Result, io_error};

/// Name of the output directory inside a shader directory.
pub const OUTPUT_DIR: &str = "spirv";
/// Name of the DXIL output directory inside a shader directory.
pub const DXIL_DIR: &str = "dxil";
/// Name of the Metal Shading Language output directory inside a shader
/// directory.
pub const MSL_DIR: &str = "msl";
/// Name of the manifest file inside the output directory.
pub const MANIFEST: &str = "manifest.txt";

/// The `*.slang` files in `dir`, sorted by name.
pub fn sources(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut sources: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(io_error(dir))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "slang"))
        .collect();
    sources.sort();
    Ok(sources)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Normalizes line endings so the hash is the same on every platform, even
/// when git converts them on checkout.
fn normalized_hash(path: &Path) -> Result<u64> {
    let text = std::fs::read(path).map_err(io_error(path))?;
    let normalized: Vec<u8> = text.into_iter().filter(|&byte| byte != b'\r').collect();
    Ok(content_hash(&normalized))
}

fn manifest_text(dir: &Path) -> Result<String> {
    let mut text = String::from(
        "# Written by `tessaly-shaderc build`. Hashes of the sources the shaders were built from.\n",
    );
    for source in sources(dir)? {
        text.push_str(&format!(
            "{:016x} {}\n",
            normalized_hash(&source)?,
            file_name(&source)
        ));
    }
    Ok(text)
}

/// Which formats [`build`] writes besides SPIR-V.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Targets {
    /// DXIL for Direct3D 12, one file per entry point.
    pub dxil: bool,
    /// Metal Shading Language source, one file per source file.
    pub msl: bool,
}

impl Default for Targets {
    fn default() -> Self {
        Self {
            dxil: true,
            msl: true,
        }
    }
}

/// Compiles every `*.slang` file in `dir` that has entry points and writes
/// the compiled shaders and the manifest. Files without `[shader(...)]`
/// entry points are shared modules, compiled only as part of the files that
/// include them. Returns the written files.
pub fn build(compiler: &Compiler, dir: &Path, targets: Targets) -> Result<Vec<PathBuf>> {
    let out = dir.join(OUTPUT_DIR);
    std::fs::create_dir_all(&out).map_err(io_error(&out))?;
    let dxil_out = dir.join(DXIL_DIR);
    if targets.dxil {
        std::fs::create_dir_all(&dxil_out).map_err(io_error(&dxil_out))?;
    }
    let msl_out = dir.join(MSL_DIR);
    if targets.msl {
        std::fs::create_dir_all(&msl_out).map_err(io_error(&msl_out))?;
    }
    let options = CompileOptions {
        include_dirs: vec![dir.to_owned()],
        ..CompileOptions::default()
    };
    let mut written = Vec::new();
    for source in sources(dir)? {
        let text = std::fs::read_to_string(&source).map_err(io_error(&source))?;
        if !text.contains("[shader(") {
            continue; // A shared module: compiled only as part of others.
        }
        let compiled = compiler.compile(&source, &options)?;
        let stem = source
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let path = out.join(format!("{stem}.spv"));
        std::fs::write(&path, &compiled.code).map_err(io_error(&path))?;
        written.push(path);
        if targets.dxil {
            for entry in &compiled.reflection.entry_points {
                let code = compiler.compile_dxil(&source, &options, entry)?;
                let path = dxil_out.join(format!("{stem}.{}.dxil", entry.name));
                std::fs::write(&path, &code).map_err(io_error(&path))?;
                written.push(path);
            }
        }
        if targets.msl {
            let code = compiler.compile_msl(&source, &options)?;
            let code = with_thread_group_sizes(&compiled.reflection, &code);
            let path = msl_out.join(format!("{stem}.metal"));
            std::fs::write(&path, code).map_err(io_error(&path))?;
            written.push(path);
        }
    }
    let manifest = out.join(MANIFEST);
    std::fs::write(&manifest, manifest_text(dir)?).map_err(io_error(&manifest))?;
    Ok(written)
}

/// Returns the sources in `dir` whose current contents differ from the
/// manifest, including sources that were added or removed. An empty result
/// means the checked-in shaders are up to date.
pub fn check(dir: &Path) -> Result<Vec<String>> {
    let manifest = dir.join(OUTPUT_DIR).join(MANIFEST);
    let recorded = std::fs::read_to_string(&manifest).map_err(io_error(&manifest))?;
    let recorded: Vec<&str> = recorded
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .collect();
    let current = manifest_text(dir)?;
    let current: Vec<&str> = current
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect();

    let mut stale = Vec::new();
    for line in &current {
        if !recorded.contains(line) {
            stale.push(
                line.split_once(' ')
                    .map_or(*line, |(_, name)| name)
                    .to_owned(),
            );
        }
    }
    for line in &recorded {
        if !current.contains(line) {
            let name = line.split_once(' ').map_or(*line, |(_, name)| name);
            if !stale.iter().any(|s| s == name) {
                stale.push(name.to_owned());
            }
        }
    }
    Ok(stale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_edits_without_slangc() {
        let dir = std::env::temp_dir().join(format!("tessaly-manifest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(OUTPUT_DIR)).unwrap();
        std::fs::write(dir.join("a.slang"), "// a\r\n").unwrap();
        std::fs::write(dir.join("b.slang"), "// b\n").unwrap();
        std::fs::write(
            dir.join(OUTPUT_DIR).join(MANIFEST),
            manifest_text(&dir).unwrap(),
        )
        .unwrap();
        assert!(check(&dir).unwrap().is_empty());

        // Line endings do not matter.
        std::fs::write(dir.join("a.slang"), "// a\n").unwrap();
        assert!(check(&dir).unwrap().is_empty());

        std::fs::write(dir.join("b.slang"), "// b changed\n").unwrap();
        std::fs::write(dir.join("c.slang"), "// new\n").unwrap();
        assert_eq!(check(&dir).unwrap(), vec!["b.slang", "c.slang"]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The comment that records a compute entry point's threads per workgroup
/// in Metal source, which Metal takes from the API instead of the shader.
pub const MSL_THREADS_PREFIX: &str = "// tessaly:threads ";

/// Prepends one [`MSL_THREADS_PREFIX`] line per compute entry point, such as
/// `// tessaly:threads cs_main 8 8 1`.
fn with_thread_group_sizes(reflection: &crate::Reflection, code: &str) -> String {
    let mut out = String::new();
    for entry in &reflection.entry_points {
        if let Some([x, y, z]) = entry.thread_group_size {
            out.push_str(&format!("{MSL_THREADS_PREFIX}{} {x} {y} {z}\n", entry.name));
        }
    }
    out.push_str(code);
    out
}
