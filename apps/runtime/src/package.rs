//! Packaging a project as a folder that runs on its own.
//!
//! ```text
//! <out>/
//!   <name>[.exe]     this executable, named after the game
//!   assets/          the project: tessaly.toml, scenes, models, scripts, sounds
//! ```

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};

use tessaly::audio::AudioSource;
use tessaly::ecs::World;
use tessaly::platform::{MANIFEST_FILE, PACKAGED_ASSETS_DIR, Project};
use tessaly::render::Model;
use tessaly::script::Script;

/// What [`package`] wrote.
#[derive(Debug)]
pub(crate) struct Summary {
    executable: PathBuf,
    files: usize,
    bytes: u64,
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "packaged {} with {} files ({:.1} MB) of assets",
            self.executable.display(),
            self.files,
            self.bytes as f64 / 1e6
        )
    }
}

/// The files that the scenes of `project` use: models, scripts and sounds.
/// Every scene must load.
fn referenced_files(project: &Project) -> Result<BTreeSet<String>, String> {
    let registry = tessaly::scene_registry();
    let mut files = BTreeSet::new();
    for scene in project.scenes().map_err(|e| e.to_string())? {
        let path = project.path(&scene).map_err(|e| e.to_string())?;
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{scene}: {e}"))?;
        let mut world = World::new();
        world
            .load_scene(&registry, &text)
            .map_err(|e| format!("{scene}: {e}"))?;
        files.extend(
            world
                .query::<&Model>()
                .into_iter()
                .map(|m| m.path.clone())
                .filter(|path| !path.starts_with("builtin:")),
        );
        files.extend(world.query::<&Script>().into_iter().map(|s| s.path.clone()));
        files.extend(
            world
                .query::<&AudioSource>()
                .into_iter()
                .map(|s| s.sound.clone()),
        );
    }
    files.remove("");
    Ok(files)
}

/// Writes `project_dir` as a packaged game into `out`, which must not exist
/// or be empty, and must not be inside the project.
pub(crate) fn package(project_dir: &Path, out: &Path) -> Result<Summary, String> {
    let project = crate::open_project(project_dir).map_err(|e| e.to_string())?;
    let out = std::path::absolute(out).map_err(|e| format!("{}: {e}", out.display()))?;
    if out.starts_with(project.root()) {
        return Err(format!(
            "{} is inside the project; package into a folder outside it",
            out.display()
        ));
    }
    if std::fs::read_dir(&out).is_ok_and(|mut entries| entries.next().is_some()) {
        return Err(format!(
            "{} is not empty; package into a new or empty folder",
            out.display()
        ));
    }

    // Check before writing anything: the start scene exists, every scene
    // loads, and the files they use are in the project.
    let manifest = project.manifest();
    let start = project
        .path(&manifest.start_scene)
        .map_err(|e| e.to_string())?;
    if !start.is_file() {
        return Err(format!(
            "the start scene {} does not exist",
            manifest.start_scene
        ));
    }
    let files = project.files().map_err(|e| e.to_string())?;
    for used in referenced_files(&project)? {
        if !files.contains(&used) {
            return Err(format!("a scene uses {used}, which is not in the project"));
        }
        if used.ends_with(".gltf") || used.ends_with(".glb") {
            log::warn!(
                "{used} is imported from glTF each time the game starts; \
                 cook it with tessaly_cook and use the .tscene for faster loading"
            );
        }
    }

    let assets = out.join(PACKAGED_ASSETS_DIR);
    let mut bytes = 0;
    for file in &files {
        let from = project.path(file).map_err(|e| e.to_string())?;
        let to = assets.join(file);
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        bytes += std::fs::copy(&from, &to).map_err(|e| format!("{}: {e}", from.display()))?;
    }
    let mut count = files.len();
    if !project.has_manifest() {
        let path = assets.join(MANIFEST_FILE);
        let text = manifest.to_toml();
        std::fs::write(&path, &text).map_err(|e| format!("{}: {e}", path.display()))?;
        bytes += text.len() as u64;
        count += 1;
        log::info!("the project has no {MANIFEST_FILE}; wrote one into the package");
    }

    let runtime = std::env::current_exe().map_err(|e| format!("cannot find the runtime: {e}"))?;
    let executable = out.join(manifest.executable_name());
    std::fs::copy(&runtime, &executable).map_err(|e| format!("{}: {e}", executable.display()))?;

    // Compare what arrived with what was sent.
    let packaged = Project::open(&assets).map_err(|e| e.to_string())?;
    let arrived = packaged.files().map_err(|e| e.to_string())?;
    let arrived_bytes: u64 = arrived
        .iter()
        .filter_map(|f| std::fs::metadata(assets.join(f)).ok())
        .map(|m| m.len())
        .sum();
    if arrived.len() != count || arrived_bytes != bytes {
        return Err(format!(
            "the package has {} files ({arrived_bytes} bytes), but {count} files ({bytes} bytes) were copied",
            arrived.len()
        ));
    }
    Ok(Summary {
        executable,
        files: count,
        bytes,
    })
}
