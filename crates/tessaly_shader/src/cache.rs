//! An on-disk cache of compiled shaders.

use std::path::{Path, PathBuf};

use crate::compiler::{CompileOptions, CompiledShader, Compiler};
use crate::hash::{Hasher, content_hash};
use crate::reflection::Reflection;
use crate::{Result, io_error};

/// Caches compiled shaders in a directory.
///
/// An entry is reused when the compiler version, the options and the
/// contents of the source and of every file it included are unchanged.
#[derive(Clone, Debug)]
pub struct ShaderCache {
    compiler: Compiler,
    dir: PathBuf,
}

impl ShaderCache {
    /// Creates a cache in `dir`, which is created if needed.
    pub fn new(compiler: Compiler, dir: impl Into<PathBuf>) -> Result<Self> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir).map_err(io_error(&dir))?;
        Ok(Self { compiler, dir })
    }

    /// The compiler behind the cache.
    pub fn compiler(&self) -> &Compiler {
        &self.compiler
    }

    /// Returns the cached module for `source`, compiling it if the cache has
    /// no valid entry.
    pub fn compile(&self, source: &Path, options: &CompileOptions) -> Result<CompiledShader> {
        let key = self.key(source, options)?;
        if let Some(hit) = self.load(&key) {
            return Ok(hit);
        }
        let compiled = self.compiler.compile(source, options)?;
        self.store(&key, &compiled)?;
        Ok(compiled)
    }

    fn key(&self, source: &Path, options: &CompileOptions) -> Result<String> {
        let contents = std::fs::read(source).map_err(io_error(source))?;
        let mut hasher = Hasher::new();
        hasher.field(self.compiler.version().as_bytes());
        hasher.field(options.fingerprint().as_bytes());
        hasher.field(source.to_string_lossy().as_bytes());
        hasher.field(&contents);
        Ok(format!("{:016x}", hasher.finish()))
    }

    fn paths(&self, key: &str) -> (PathBuf, PathBuf, PathBuf) {
        (
            self.dir.join(format!("{key}.spv")),
            self.dir.join(format!("{key}.json")),
            self.dir.join(format!("{key}.deps")),
        )
    }

    fn load(&self, key: &str) -> Option<CompiledShader> {
        let (spv, json, deps) = self.paths(key);
        let deps_text = std::fs::read_to_string(deps).ok()?;
        let mut dependencies = Vec::new();
        for line in deps_text.lines() {
            let (hash, path) = line.split_once(' ')?;
            let path = PathBuf::from(path);
            let current = std::fs::read(&path).ok()?;
            if format!("{:016x}", content_hash(&current)) != hash {
                return None; // An included file changed.
            }
            dependencies.push(path);
        }
        let code = std::fs::read(spv).ok()?;
        let reflection = Reflection::from_json(&std::fs::read_to_string(json).ok()?).ok()?;
        Some(CompiledShader {
            code,
            reflection,
            dependencies,
        })
    }

    fn store(&self, key: &str, compiled: &CompiledShader) -> Result<()> {
        let (spv, json, deps) = self.paths(key);
        let mut deps_text = String::new();
        for path in &compiled.dependencies {
            let contents = std::fs::read(path).map_err(io_error(path))?;
            deps_text.push_str(&format!(
                "{:016x} {}\n",
                content_hash(&contents),
                path.display()
            ));
        }
        std::fs::write(&spv, &compiled.code).map_err(io_error(&spv))?;
        std::fs::write(&json, compiled.reflection.json.to_string()).map_err(io_error(&json))?;
        // Written last: an entry without it is never loaded.
        std::fs::write(&deps, deps_text).map_err(io_error(&deps))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuses_entries_until_an_include_changes() {
        let Ok(compiler) = Compiler::find() else {
            eprintln!("skipped: slangc not found");
            return;
        };
        let dir = std::env::temp_dir().join(format!("tessaly-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let include = dir.join("color.slang");
        let source = dir.join("main.slang");
        std::fs::write(
            &include,
            "static const float4 COLOR = float4(1, 0, 0, 1);\n",
        )
        .unwrap();
        std::fs::write(
            &source,
            "#include \"color.slang\"\n\
             [shader(\"fragment\")] float4 fs_main() : SV_Target { return COLOR; }\n",
        )
        .unwrap();

        let cache = ShaderCache::new(compiler, dir.join("cache")).unwrap();
        let options = CompileOptions::default();
        let first = cache.compile(&source, &options).unwrap();
        assert!(
            first
                .dependencies
                .iter()
                .any(|dep| dep.ends_with("color.slang")),
            "includes are tracked: {:?}",
            first.dependencies
        );
        let key = cache.key(&source, &options).unwrap();
        assert!(cache.load(&key).is_some(), "the entry was stored");

        std::fs::write(
            &include,
            "static const float4 COLOR = float4(0, 1, 0, 1);\n",
        )
        .unwrap();
        assert!(
            cache.load(&key).is_none(),
            "a changed include invalidates it"
        );
        let second = cache.compile(&source, &options).unwrap();
        assert_ne!(first.code, second.code);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
