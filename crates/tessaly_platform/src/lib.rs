//! Projects and game folders: the project manifest, and where a game finds
//! its files on each platform.
//!
//! A *project* is a folder with the scenes, models, scripts and sounds of a
//! game, and a manifest, [`MANIFEST_FILE`] (`tessaly.toml`), at its root.
//! The editor edits projects, and `tessaly_runtime` runs and packages them.
//! Files inside a project are named by paths relative to its root, with
//! forward slashes on every platform (`"models/crate.tscene"`), as scenes
//! store them.
//!
//! A *packaged* game is a folder with the game's executable and, next to
//! it, the project in a folder named [`PACKAGED_ASSETS_DIR`] (`assets`).
//! [`packaged_project_dir`] finds that folder from the running executable.
//!
//! ```
//! use tessaly_platform::{Manifest, Project};
//!
//! let dir = std::env::temp_dir().join(format!("tessaly-platform-doc-{}", std::process::id()));
//! std::fs::create_dir_all(dir.join("scenes")).unwrap();
//! std::fs::write(dir.join("scenes/main.scene.ron"), "(entities: [])").unwrap();
//! std::fs::write(
//!     dir.join("tessaly.toml"),
//!     Manifest::new("Rolling", "scenes/main.scene.ron").to_toml(),
//! )
//! .unwrap();
//!
//! let project = Project::open(&dir)?;
//! assert_eq!(project.manifest().title(), "Rolling");
//! assert_eq!(project.scenes()?, ["scenes/main.scene.ron"]);
//! let scene = project.path(&project.manifest().start_scene)?;
//! assert!(scene.is_file());
//! # std::fs::remove_dir_all(&dir).unwrap();
//! # Ok::<(), tessaly_platform::Error>(())
//! ```
//!
//! On Android the files of a game are packed into its APK, where
//! `std::fs` cannot read them; the game copies them to its internal
//! storage when it starts and opens the project there (Beacons'
//! `examples/android_app.rs` does this).

mod error;
mod manifest;

use std::path::{Component, Path, PathBuf};

pub use error::{Error, Result};
pub use manifest::{MANIFEST_FILE, Manifest, WindowSettings};

/// The folder next to a packaged game's executable that holds the project.
pub const PACKAGED_ASSETS_DIR: &str = "assets";

/// The extension of scene files.
pub const SCENE_EXTENSION: &str = ".scene.ron";

/// A project folder and its manifest.
#[derive(Clone, Debug)]
pub struct Project {
    root: PathBuf,
    manifest: Manifest,
    has_manifest: bool,
}

impl Project {
    /// Opens the project in `dir`.
    ///
    /// A folder without a `tessaly.toml` is a project too: its name is the
    /// folder's name, and it starts with `scenes/main.scene.ron` if that
    /// exists, or else with the first scene file found, in sorted order.
    pub fn open(dir: impl AsRef<Path>) -> Result<Self> {
        let dir = dir.as_ref();
        let root = std::path::absolute(dir).map_err(|e| Error::io(dir, e))?;
        if !root.is_dir() {
            return Err(Error::io(
                &root,
                std::io::Error::new(std::io::ErrorKind::NotFound, "not a folder"),
            ));
        }
        let manifest_path = root.join(MANIFEST_FILE);
        if manifest_path.is_file() {
            let text = std::fs::read_to_string(&manifest_path)
                .map_err(|e| Error::io(&manifest_path, e))?;
            let manifest = Manifest::parse(&text).map_err(|error| match error {
                Error::Manifest { source, .. } => Error::Manifest {
                    path: Some(manifest_path.clone()),
                    source,
                },
                Error::InvalidPath { path } => Error::Manifest {
                    path: Some(manifest_path.clone()),
                    source: format!("`start_scene` {path:?} is not a path inside the project")
                        .into(),
                },
                other => other,
            })?;
            return Ok(Self {
                root,
                manifest,
                has_manifest: true,
            });
        }
        let mut project = Self {
            manifest: Manifest::new(
                root.file_name()
                    .map_or_else(|| "game".to_owned(), |n| n.to_string_lossy().into_owned()),
                String::new(),
            ),
            root,
            has_manifest: false,
        };
        let scenes = project.scenes()?;
        let start = scenes
            .iter()
            .find(|s| *s == "scenes/main.scene.ron")
            .or_else(|| scenes.first())
            .ok_or_else(|| Error::NoScene {
                dir: project.root.clone(),
            })?;
        project.manifest.start_scene = start.clone();
        Ok(project)
    }

    /// The project folder, as an absolute path.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The manifest: read from `tessaly.toml`, or made up as
    /// [`open`](Self::open) describes.
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// Whether the manifest was read from a `tessaly.toml`.
    pub fn has_manifest(&self) -> bool {
        self.has_manifest
    }

    /// The full path of a file in the project, from its path relative to
    /// the project. Absolute paths, backslashes, drive letters and `..`
    /// are refused, so that a project only reads its own files.
    pub fn path(&self, relative: &str) -> Result<PathBuf> {
        check_relative(relative)?;
        Ok(self.root.join(relative))
    }

    /// The scene files of the project, relative to it, sorted.
    pub fn scenes(&self) -> Result<Vec<String>> {
        Ok(self
            .files()?
            .into_iter()
            .filter(|path| path.ends_with(SCENE_EXTENSION))
            .collect())
    }

    /// Every file of the project, relative to it and sorted: what a
    /// packaged game takes along. Files and folders whose names start with
    /// a dot (such as `.git`), the `target` folder at the root (Cargo's
    /// build output) and symbolic links are left out.
    pub fn files(&self) -> Result<Vec<String>> {
        let mut files = Vec::new();
        let mut pending = vec![(self.root.clone(), String::new())];
        while let Some((dir, prefix)) = pending.pop() {
            let entries = std::fs::read_dir(&dir).map_err(|e| Error::io(&dir, e))?;
            for entry in entries {
                let entry = entry.map_err(|e| Error::io(&dir, e))?;
                let name = entry.file_name();
                let Some(name) = name.to_str() else {
                    log::warn!("skipped {}: not UTF-8", entry.path().display());
                    continue;
                };
                if name.starts_with('.') || (prefix.is_empty() && name == "target") {
                    continue;
                }
                let relative = format!("{prefix}{name}");
                let file_type = entry.file_type().map_err(|e| Error::io(entry.path(), e))?;
                if file_type.is_dir() {
                    pending.push((entry.path(), format!("{relative}/")));
                } else if file_type.is_file() {
                    files.push(relative);
                } else {
                    log::warn!("skipped {}: not a file or folder", entry.path().display());
                }
            }
        }
        files.sort();
        Ok(files)
    }
}

/// Checks that `path` names a file inside a project: relative, with
/// forward slashes, and without `.`, `..` or drive letters.
pub(crate) fn check_relative(path: &str) -> Result<()> {
    let invalid = || Error::InvalidPath {
        path: path.to_owned(),
    };
    if path.is_empty() || path.contains(['\\', ':']) || path.starts_with('/') {
        return Err(invalid());
    }
    if Path::new(path)
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
        && !path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        Ok(())
    } else {
        Err(invalid())
    }
}

/// The project of the packaged game that is running: the
/// [`PACKAGED_ASSETS_DIR`] folder next to the executable, if it holds a
/// `tessaly.toml`. In a macOS app bundle, the folder in `Contents/Resources`
/// is found too.
pub fn packaged_project_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let mut candidates = vec![dir.join(PACKAGED_ASSETS_DIR)];
    if cfg!(target_os = "macos") {
        candidates.push(dir.join("../Resources").join(PACKAGED_ASSETS_DIR));
    }
    candidates
        .into_iter()
        .find(|candidate| candidate.join(MANIFEST_FILE).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("tessaly-platform-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn relative_paths() {
        for good in ["a", "scenes/main.scene.ron", "a b/c-d_e.f"] {
            assert!(check_relative(good).is_ok(), "{good}");
        }
        for bad in [
            "", "/a", "a/../b", "..", "./a", "a//b", "a/", "a\\b", "C:/a", "c:a", "a/./b",
        ] {
            assert!(
                matches!(check_relative(bad), Err(Error::InvalidPath { .. })),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_folder_without_a_manifest_is_a_project() {
        let dir = temp_dir("no-manifest");
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::create_dir_all(dir.join("target/debug")).unwrap();
        std::fs::create_dir_all(dir.join("models/target")).unwrap();
        for file in [
            "scenes/b.scene.ron",
            "scenes/a.scene.ron",
            ".git/HEAD",
            "target/debug/x.scene.ron",
            "models/target/m.tscene",
            "models/.hidden",
        ] {
            std::fs::write(dir.join(file), "(entities: [])").unwrap();
        }
        let project = Project::open(&dir).unwrap();
        assert!(!project.has_manifest());
        assert_eq!(project.manifest().start_scene, "scenes/a.scene.ron");
        assert_eq!(
            project.files().unwrap(),
            [
                "models/target/m.tscene",
                "scenes/a.scene.ron",
                "scenes/b.scene.ron"
            ]
        );
        std::fs::write(dir.join("scenes/main.scene.ron"), "(entities: [])").unwrap();
        let project = Project::open(&dir).unwrap();
        assert_eq!(project.manifest().start_scene, "scenes/main.scene.ron");
        assert!(project.path("../outside").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn manifests_are_read_and_checked() {
        let dir = temp_dir("manifest");
        assert!(matches!(Project::open(&dir), Err(Error::NoScene { .. })));
        std::fs::write(
            dir.join(MANIFEST_FILE),
            "name = \"x\"\nstart_scene = \"../x.scene.ron\"\n",
        )
        .unwrap();
        let error = Project::open(&dir).unwrap_err();
        assert!(
            matches!(&error, Error::Manifest { path: Some(_), .. }),
            "{error}"
        );
        std::fs::write(
            dir.join(MANIFEST_FILE),
            Manifest::new("x", "levels/one.scene.ron").to_toml(),
        )
        .unwrap();
        let project = Project::open(&dir).unwrap();
        assert!(project.has_manifest());
        assert_eq!(project.manifest().start_scene, "levels/one.scene.ron");
        assert!(Project::open(dir.join("missing")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
