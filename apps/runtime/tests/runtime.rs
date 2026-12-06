//! The runtime's commands, run as a player would: create a project,
//! package it and start the packaged game.
//!
//! The parts that draw run offscreen (`--screenshot`) and are skipped
//! without a GPU, like the renderer's image tests, unless
//! `TESSALY_REQUIRE_GPU=1` is set.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tessaly::gpu::{AnyDevice, Backend, DeviceOptions};
use tessaly::platform::{MANIFEST_FILE, Manifest, PACKAGED_ASSETS_DIR, Project};
use tessaly::play::{PlayOptions, ScenePlayer};

const RUNTIME: &str = env!("CARGO_BIN_EXE_tessaly_runtime");

/// An empty folder for one test.
fn temp_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(program: impl AsRef<std::ffi::OsStr>, args: &[&dyn AsRef<std::ffi::OsStr>]) -> Output {
    let output = Command::new(program.as_ref())
        .args(args.iter().map(|a| a.as_ref()))
        .env("RUST_LOG", "info")
        .output()
        .unwrap();
    eprintln!(
        "{:?} {:?}: {}\n{}{}",
        program.as_ref(),
        args.iter().map(|a| a.as_ref()).collect::<Vec<_>>(),
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn env_flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v == "1")
}

/// Whether there is a GPU to draw with.
fn has_gpu() -> bool {
    let backend = Backend::from_env();
    match AnyDevice::new_headless(backend, &DeviceOptions::new("runtime tests")) {
        Ok(_) => true,
        Err(err) if !env_flag("TESSALY_REQUIRE_GPU") => {
            eprintln!("drawing skipped: no {backend:?} device ({err})");
            false
        }
        Err(err) => panic!("TESSALY_REQUIRE_GPU=1 but no {backend:?} device: {err}"),
    }
}

/// Checks that a screenshot shows more than one flat color.
fn check_screenshot(path: &Path) {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height), (1280, 720));
    let colors: std::collections::HashSet<&[u8]> = pixels.chunks(4).collect();
    assert!(colors.len() > 100, "only {} colors", colors.len());
}

#[test]
fn a_new_project_packages_and_runs() {
    let dir = temp_dir("a_new_project_packages_and_runs");
    let project_dir = dir.join("starter");
    let out = dir.join("out");

    assert!(
        run(
            RUNTIME,
            &[&"new", &project_dir, &"--template", &"3d-starter"]
        )
        .status
        .success()
    );
    let project = Project::open(&project_dir).unwrap();
    assert!(project.has_manifest());
    assert_eq!(project.manifest().name, "starter");
    assert_eq!(project.scenes().unwrap(), ["scenes/main.scene.ron"]);
    // Making a project in a folder that is not empty is refused.
    assert!(!run(RUNTIME, &[&"new", &project_dir]).status.success());

    // The scene plays: the crate falls onto the ground.
    let mut player = ScenePlayer::open(&project, None, &PlayOptions::silent()).unwrap();
    for _ in 0..120 {
        player.update(1.0 / 60.0);
    }
    assert!(player.script_errors().is_empty());

    assert!(
        run(RUNTIME, &[&"package", &project_dir, &"--out", &out])
            .status
            .success()
    );
    let executable = out.join(project.manifest().executable_name());
    assert!(executable.is_file());
    let assets = out.join(PACKAGED_ASSETS_DIR);
    let packaged = Project::open(&assets).unwrap();
    assert_eq!(packaged.manifest(), project.manifest());
    assert_eq!(packaged.files().unwrap(), project.files().unwrap());
    // Packaging over a package, or into the project, is refused.
    assert!(
        !run(RUNTIME, &[&"package", &project_dir, &"--out", &out])
            .status
            .success()
    );
    let inside = project_dir.join("dist");
    assert!(
        !run(RUNTIME, &[&"package", &project_dir, &"--out", &inside])
            .status
            .success()
    );
    assert!(!inside.exists());

    if !has_gpu() {
        return;
    }
    // The packaged game, started on its own.
    let shot = dir.join("packaged.png");
    let output = run(&executable, &[&"--screenshot", &shot, &"--frames", &"30"]);
    assert!(output.status.success());
    check_screenshot(&shot);
    // And `run` on the project and on the package's folder.
    let shot = dir.join("run.png");
    assert!(
        run(
            RUNTIME,
            &[
                &"run",
                &project_dir,
                &"--screenshot",
                &shot,
                &"--frames",
                &"5"
            ]
        )
        .status
        .success()
    );
    check_screenshot(&shot);
    let shot = dir.join("run-package.png");
    assert!(
        run(
            RUNTIME,
            &[&"run", &out, &"--screenshot", &shot, &"--frames", &"5"]
        )
        .status
        .success()
    );
    check_screenshot(&shot);
}

#[test]
fn projects_without_a_manifest_and_mistakes() {
    let dir = temp_dir("projects_without_a_manifest_and_mistakes");
    let project_dir = dir.join("empty");
    assert!(
        run(RUNTIME, &[&"new", &project_dir, &"--template", &"empty"])
            .status
            .success()
    );
    std::fs::remove_file(project_dir.join(MANIFEST_FILE)).unwrap();

    // Without a manifest the folder is still a project, and its package
    // gets one.
    let out = dir.join("out");
    assert!(
        run(RUNTIME, &[&"package", &project_dir, &"--out", &out])
            .status
            .success()
    );
    let text = std::fs::read_to_string(out.join(PACKAGED_ASSETS_DIR).join(MANIFEST_FILE)).unwrap();
    let manifest = Manifest::parse(&text).unwrap();
    assert_eq!(manifest.name, "empty");
    assert_eq!(manifest.start_scene, "scenes/main.scene.ron");

    // A scene that uses a missing model is not packaged.
    std::fs::write(
        project_dir.join("scenes/broken.scene.ron"),
        r#"(entities: [(id: 1, components: {"tessaly::Model": (path: "models/missing.tscene")})])"#,
    )
    .unwrap();
    let output = run(
        RUNTIME,
        &[&"package", &project_dir, &"--out", &dir.join("out2")],
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("models/missing.tscene"));

    // Mistakes on the command line exit with code 2, a missing scene with 1.
    assert_eq!(run(RUNTIME, &[&"jump"]).status.code(), Some(2));
    assert_eq!(
        run(RUNTIME, &[&"run", &project_dir, &"--frames"])
            .status
            .code(),
        Some(2)
    );
    let output = run(
        RUNTIME,
        &[
            &"run",
            &project_dir,
            &"--scene",
            &"scenes/nothing.scene.ron",
            &"--frames",
            &"1",
        ],
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(run(RUNTIME, &[&"help"]).status.success());
}
