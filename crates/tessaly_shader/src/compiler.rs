//! Driving the `slangc` compiler.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::reflection::{EntryPoint, Reflection, Stage};
use crate::{Error, Result, io_error};

/// Options for compiling a shader.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct CompileOptions {
    /// Directories searched by `#include` and `import`.
    pub include_dirs: Vec<PathBuf>,
    /// Preprocessor macros, as `(name, value)`.
    pub defines: Vec<(String, String)>,
    /// Embeds debug information for GPU debuggers.
    pub debug_info: bool,
}

impl CompileOptions {
    /// A stable text form of the options, used in cache keys.
    pub(crate) fn fingerprint(&self) -> String {
        format!("{self:?}")
    }
}

/// A compiled shader module.
#[derive(Clone, Debug)]
pub struct CompiledShader {
    /// SPIR-V with every entry point of the source.
    pub code: Vec<u8>,
    /// Reflection data.
    pub reflection: Reflection,
    /// Files the compilation read: the source and everything it included.
    pub dependencies: Vec<PathBuf>,
}

/// The Slang compiler.
#[derive(Clone, Debug)]
pub struct Compiler {
    path: PathBuf,
    version: String,
}

impl Compiler {
    /// Finds `slangc`: the `TESSALY_SLANGC` environment variable, then the
    /// Vulkan SDK (`VULKAN_SDK`), then `PATH`.
    pub fn find() -> Result<Self> {
        candidates()
            .into_iter()
            .find_map(|path| Self::at(&path).ok())
            .ok_or(Error::CompilerNotFound)
    }

    /// Uses the `slangc` executable at `path`.
    pub fn at(path: &Path) -> Result<Self> {
        let output = Command::new(path)
            .arg("-version")
            .output()
            .map_err(|_| Error::CompilerNotFound)?;
        // Some versions print the version to stderr.
        let text = if output.stdout.is_empty() {
            output.stderr
        } else {
            output.stdout
        };
        let version = String::from_utf8_lossy(&text).trim().to_owned();
        if version.is_empty() {
            return Err(Error::CompilerNotFound);
        }
        Ok(Self {
            path: path.to_owned(),
            version,
        })
    }

    /// Path of the executable.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Version reported by `slangc -version`.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// Compiles `source` into one SPIR-V module with all its entry points.
    /// The source sees `TESSALY_TARGET_SPIRV` defined, and
    /// `TESSALY_TARGET_DXIL` or `TESSALY_TARGET_METAL` when compiled by
    /// [`compile_dxil`](Self::compile_dxil) or
    /// [`compile_msl`](Self::compile_msl).
    ///
    /// The reflection data lists the entry points, which
    /// [`compile_dxil`](Self::compile_dxil) then compiles one by one.
    pub fn compile(&self, source: &Path, options: &CompileOptions) -> Result<CompiledShader> {
        let scratch = ScratchDir::new()?;
        let spv = scratch.0.join("out.spv");
        let reflection_path = scratch.0.join("reflection.json");
        let depfile = scratch.0.join("deps.d");

        let mut command = Command::new(&self.path);
        command
            .arg(source)
            .args(["-target", "spirv"])
            .arg("-DTESSALY_TARGET_SPIRV=1")
            .arg("-fvk-use-entrypoint-name")
            .arg("-matrix-layout-column-major")
            .args(["-warnings-as-errors", "all"])
            // Bindless arrays alias one binding with different types (read-only
            // and writable storage buffers), which Vulkan allows.
            .args(["-warnings-disable", "39001"])
            .arg("-o")
            .arg(&spv)
            .arg("-reflection-json")
            .arg(&reflection_path)
            .arg("-depfile")
            .arg(&depfile);
        for dir in &options.include_dirs {
            command.arg("-I").arg(dir);
        }
        for (name, value) in &options.defines {
            command.arg(format!("-D{name}={value}"));
        }
        if options.debug_info {
            command.arg("-g");
        } else {
            command.arg("-O2");
        }

        let output = command.output().map_err(io_error(&self.path))?;
        if !output.status.success() || !spv.exists() {
            let mut log = String::from_utf8_lossy(&output.stderr).into_owned();
            log.push_str(&String::from_utf8_lossy(&output.stdout));
            return Err(Error::Compile {
                source_file: source.to_owned(),
                log,
            });
        }

        let code = std::fs::read(&spv).map_err(io_error(&spv))?;
        let reflection_text =
            std::fs::read_to_string(&reflection_path).map_err(io_error(&reflection_path))?;
        let reflection = Reflection::from_json(&reflection_text)?;
        let mut dependencies = std::fs::read_to_string(&depfile)
            .map(|text| parse_depfile(&text))
            .unwrap_or_default();
        if !dependencies.iter().any(|dep| same_file(dep, source)) {
            dependencies.insert(0, source.to_owned());
        }
        Ok(CompiledShader {
            code,
            reflection,
            dependencies,
        })
    }
}

impl Compiler {
    /// Compiles one entry point of `source` to DXIL for Direct3D 12
    /// (Shader Model 6.6). `slangc` runs the DXC compiler for this, which
    /// the Vulkan SDK includes.
    pub fn compile_dxil(
        &self,
        source: &Path,
        options: &CompileOptions,
        entry_point: &EntryPoint,
    ) -> Result<Vec<u8>> {
        let stage = match &entry_point.stage {
            Stage::Vertex => "vertex",
            Stage::Fragment => "fragment",
            Stage::Compute => "compute",
            Stage::Other(name) => name.as_str(),
        };
        let scratch = ScratchDir::new()?;
        let out = scratch.0.join("out.dxil");
        let mut command = Command::new(&self.path);
        command
            .arg(source)
            .args(["-target", "dxil", "-profile", "sm_6_6"])
            .arg("-DTESSALY_TARGET_DXIL=1")
            .args(["-entry", &entry_point.name, "-stage", stage])
            .arg("-matrix-layout-column-major")
            .args(["-warnings-as-errors", "all"])
            .args(["-warnings-disable", "39001"])
            .arg("-o")
            .arg(&out);
        for dir in &options.include_dirs {
            command.arg("-I").arg(dir);
        }
        for (name, value) in &options.defines {
            command.arg(format!("-D{name}={value}"));
        }
        if options.debug_info {
            command.arg("-g");
        } else {
            command.arg("-O3");
        }
        let output = command.output().map_err(io_error(&self.path))?;
        if !output.status.success() || !out.exists() {
            let mut log = String::from_utf8_lossy(&output.stderr).into_owned();
            log.push_str(&String::from_utf8_lossy(&output.stdout));
            return Err(Error::Compile {
                source_file: source.to_owned(),
                log,
            });
        }
        std::fs::read(&out).map_err(io_error(&out))
    }

    /// Compiles every entry point of `source` to Metal Shading Language
    /// source for the Metal backend, which compiles it when it creates a
    /// pipeline. The bindless arrays become one argument buffer at buffer
    /// index 0 and push constants follow at index 1. The source carries no
    /// `#line` directives, so it names no paths.
    pub fn compile_msl(&self, source: &Path, options: &CompileOptions) -> Result<String> {
        let scratch = ScratchDir::new()?;
        let out = scratch.0.join("out.metal");
        let mut command = Command::new(&self.path);
        command
            .arg(source)
            .args(["-target", "metal"])
            .arg("-DTESSALY_TARGET_METAL=1")
            .arg("-matrix-layout-column-major")
            .args(["-line-directive-mode", "none"])
            .args(["-warnings-as-errors", "all"])
            .arg("-o")
            .arg(&out);
        for dir in &options.include_dirs {
            command.arg("-I").arg(dir);
        }
        for (name, value) in &options.defines {
            command.arg(format!("-D{name}={value}"));
        }
        if !options.debug_info {
            command.arg("-O2");
        }
        let output = command.output().map_err(io_error(&self.path))?;
        if !output.status.success() || !out.exists() {
            let mut log = String::from_utf8_lossy(&output.stderr).into_owned();
            log.push_str(&String::from_utf8_lossy(&output.stdout));
            return Err(Error::Compile {
                source_file: source.to_owned(),
                log,
            });
        }
        // slangc writes the platform's line endings; keep the checked-in
        // source the same on every system.
        let code = std::fs::read_to_string(&out).map_err(io_error(&out))?;
        Ok(code.replace("\r\n", "\n"))
    }
}

fn candidates() -> Vec<PathBuf> {
    let exe = if cfg!(windows) {
        "slangc.exe"
    } else {
        "slangc"
    };
    let mut paths = Vec::new();
    if let Some(path) = std::env::var_os("TESSALY_SLANGC") {
        paths.push(PathBuf::from(path));
    }
    if let Some(sdk) = std::env::var_os("VULKAN_SDK") {
        let sdk = PathBuf::from(sdk);
        paths.push(sdk.join("Bin").join(exe));
        paths.push(sdk.join("bin").join(exe));
    }
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    paths.extend(std::env::split_paths(&path_var).map(|dir| dir.join(exe)));
    paths
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Parses a Makefile-style dependency file: `target: dep1 dep2 ...`, where
/// spaces, colons and backslashes inside paths are escaped with `\`.
fn parse_depfile(text: &str) -> Vec<PathBuf> {
    let mut deps = Vec::new();
    for line in text.lines() {
        // Find the first unescaped ": " that ends the target.
        let mut rest = None;
        let bytes = line.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 2,
                b':' if bytes.get(i + 1).is_none_or(|b| *b == b' ') => {
                    rest = Some(&line[i + 1..]);
                    break;
                }
                _ => i += 1,
            }
        }
        let Some(rest) = rest else { continue };
        let mut current = String::new();
        let mut chars = rest.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                }
                ' ' | '\t' => {
                    if !current.is_empty() {
                        deps.push(PathBuf::from(std::mem::take(&mut current)));
                    }
                }
                _ => current.push(c),
            }
        }
        if !current.is_empty() {
            deps.push(PathBuf::from(current));
        }
    }
    deps
}

/// A temporary directory that is removed when dropped.
struct ScratchDir(PathBuf);

impl ScratchDir {
    fn new() -> Result<Self> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "tessaly-shaderc-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).map_err(io_error(&dir))?;
        Ok(Self(dir))
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_escaped_windows_depfile() {
        let deps =
            parse_depfile(r"out.spv: C\:\\shaders\\triangle.slang C\:\\shaders\\my\ lib.slang");
        assert_eq!(
            deps,
            vec![
                PathBuf::from(r"C:\shaders\triangle.slang"),
                PathBuf::from(r"C:\shaders\my lib.slang"),
            ]
        );
    }

    #[test]
    fn parses_unix_depfile() {
        let deps = parse_depfile("out.spv: /src/a.slang /src/b.slang\n");
        assert_eq!(
            deps,
            vec![PathBuf::from("/src/a.slang"), PathBuf::from("/src/b.slang")]
        );
    }

    #[test]
    fn compiles_when_slangc_is_available() {
        let Ok(compiler) = Compiler::find() else {
            eprintln!("skipped: slangc not found");
            return;
        };
        let dir = ScratchDir::new().unwrap();
        let source = dir.0.join("test.slang");
        std::fs::write(
            &source,
            r#"
struct Push { float4 color; };
[[vk::push_constant]] ConstantBuffer<Push> pc;
[shader("fragment")] float4 fs_main() : SV_Target { return pc.color; }
"#,
        )
        .unwrap();
        let compiled = compiler
            .compile(&source, &CompileOptions::default())
            .unwrap();
        assert_eq!(&compiled.code[..4], &0x0723_0203u32.to_le_bytes());
        assert_eq!(compiled.reflection.entry_points.len(), 1);
        assert_eq!(compiled.reflection.push_constant_size, Some(16));

        let dxil = compiler
            .compile_dxil(
                &source,
                &CompileOptions::default(),
                &compiled.reflection.entry_points[0],
            )
            .unwrap();
        // A DXIL container, signed: its digest is not all zeros.
        assert_eq!(&dxil[..4], b"DXBC");
        assert!(dxil[4..20].iter().any(|&byte| byte != 0));

        let msl = compiler
            .compile_msl(&source, &CompileOptions::default())
            .unwrap();
        assert!(msl.contains("[[fragment]]"), "{msl}");
        assert!(msl.contains("fs_main"), "{msl}");
        assert!(!msl.contains("#line"), "{msl}");

        std::fs::write(&source, "this is not slang").unwrap();
        assert!(matches!(
            compiler.compile(&source, &CompileOptions::default()),
            Err(Error::Compile { .. })
        ));
    }
}
