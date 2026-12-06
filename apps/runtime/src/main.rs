//! The Tessaly runtime: runs, packages and creates projects, the games made
//! in the editor.
//!
//! ```text
//! tessaly_runtime run <project> [--scene scenes/x.scene.ron] [--frames N]
//!                 [--backend auto|vulkan|d3d12|metal] [--screenshot out.png]
//! tessaly_runtime package <project> --out <folder>
//! tessaly_runtime new <folder> [--template empty|3d-starter]
//! ```
//!
//! `run` plays a project as the editor's Play mode does: physics, scripts,
//! animation and audio, seen through the scene's camera. `package` writes a
//! folder that runs on its own: this executable, renamed after the game,
//! and the project in `assets` next to it. Started from such a folder, the
//! executable plays its game, and takes the options of `run`. `new` creates
//! a project that the editor and `run` open.
//!
//! `--frames` stops after that many frames, and the runtime then exits with
//! code 1 if the graphics API's validation reported errors, as the examples
//! do. `--screenshot` opens no window: it plays `--frames` frames (60 by
//! default) offscreen at the window's size from the manifest and saves the
//! last as a PNG. `--backend` chooses the graphics API; without it, the
//! `TESSALY_BACKEND` environment variable does. Escape closes the game and
//! F11 toggles full screen.

mod game;
mod new;
mod package;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use tessaly::gpu::Backend;
use tessaly::platform::{MANIFEST_FILE, PACKAGED_ASSETS_DIR, Project};

const USAGE: &str = "\
usage:
  tessaly_runtime run <project> [--scene <scene>] [--frames N] [--backend auto|vulkan|d3d12|metal] [--screenshot out.png]
  tessaly_runtime package <project> --out <folder>
  tessaly_runtime new <folder> [--template empty|3d-starter]

A packaged game takes the options of `run` without `run <project>`.";

/// How to play a project.
#[derive(Debug, Default)]
pub(crate) struct RunOptions {
    /// The scene to start with, instead of the manifest's.
    pub(crate) scene: Option<String>,
    /// Stop after this many frames.
    pub(crate) frames: Option<u64>,
    pub(crate) backend: Backend,
    /// Draw offscreen and save the last frame here.
    pub(crate) screenshot: Option<PathBuf>,
}

#[derive(Debug)]
enum Command {
    Run(PathBuf, RunOptions),
    Package {
        project: PathBuf,
        out: PathBuf,
    },
    New {
        dir: PathBuf,
        template: new::Template,
    },
    Help,
}

/// Why the command line was not understood.
#[derive(Debug)]
struct Usage(String);

fn value(args: &mut impl Iterator<Item = String>, option: &str) -> Result<String, Usage> {
    args.next()
        .ok_or_else(|| Usage(format!("{option} needs a value")))
}

/// Parses the options of `run`, or of a packaged game, after the project.
fn run_options(args: impl IntoIterator<Item = String>) -> Result<RunOptions, Usage> {
    let mut args = args.into_iter();
    let mut options = RunOptions {
        backend: Backend::from_env(),
        ..RunOptions::default()
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--scene" => options.scene = Some(value(&mut args, "--scene")?),
            "--frames" => {
                let text = value(&mut args, "--frames")?;
                options.frames = Some(
                    text.parse()
                        .map_err(|_| Usage(format!("--frames needs a number, not {text:?}")))?,
                );
            }
            "--backend" => {
                let name = value(&mut args, "--backend")?;
                options.backend = Backend::parse(&name)
                    .ok_or_else(|| Usage(format!("unknown backend: {name}")))?;
            }
            "--screenshot" => {
                options.screenshot = Some(PathBuf::from(value(&mut args, "--screenshot")?));
            }
            other => return Err(Usage(format!("unknown argument: {other}"))),
        }
    }
    Ok(options)
}

/// Parses the command line. `packaged` is the project of a packaged game
/// this executable belongs to.
fn parse(args: Vec<String>, packaged: Option<PathBuf>) -> Result<Command, Usage> {
    let mut args = args.into_iter();
    let Some(first) = args.next() else {
        return match packaged {
            Some(project) => Ok(Command::Run(project, run_options([])?)),
            None => Ok(Command::Help),
        };
    };
    match first.as_str() {
        "run" => {
            let project = args
                .next()
                .filter(|a| !a.starts_with("--"))
                .ok_or_else(|| Usage("run needs a project folder".to_owned()))?;
            Ok(Command::Run(PathBuf::from(project), run_options(args)?))
        }
        "package" => {
            let project = args
                .next()
                .filter(|a| !a.starts_with("--"))
                .ok_or_else(|| Usage("package needs a project folder".to_owned()))?;
            let mut out = None;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--out" => out = Some(PathBuf::from(value(&mut args, "--out")?)),
                    other => return Err(Usage(format!("unknown argument: {other}"))),
                }
            }
            Ok(Command::Package {
                project: PathBuf::from(project),
                out: out.ok_or_else(|| Usage("package needs --out <folder>".to_owned()))?,
            })
        }
        "new" => {
            let dir = args
                .next()
                .filter(|a| !a.starts_with("--"))
                .ok_or_else(|| Usage("new needs a folder".to_owned()))?;
            let mut template = new::Template::ThreeDStarter;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--template" => {
                        let name = value(&mut args, "--template")?;
                        template = new::Template::parse(&name).ok_or_else(|| {
                            Usage(format!(
                                "unknown template: {name} (the templates are empty and 3d-starter)"
                            ))
                        })?;
                    }
                    other => return Err(Usage(format!("unknown argument: {other}"))),
                }
            }
            Ok(Command::New {
                dir: PathBuf::from(dir),
                template,
            })
        }
        "help" | "--help" | "-h" => Ok(Command::Help),
        _ => match packaged {
            // A packaged game: every argument is an option of `run`.
            Some(project) => Ok(Command::Run(
                project,
                run_options(std::iter::once(first).chain(args))?,
            )),
            None => Err(Usage(format!("unknown command: {first}"))),
        },
    }
}

/// The project in `dir`: the folder itself, or the `assets` folder of a
/// packaged game.
fn open_project(dir: &Path) -> tessaly::Result<Project> {
    let packaged = dir.join(PACKAGED_ASSETS_DIR);
    if !dir.join(MANIFEST_FILE).is_file() && packaged.join(MANIFEST_FILE).is_file() {
        return Ok(Project::open(packaged)?);
    }
    Ok(Project::open(dir)?)
}

fn main() -> ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = match parse(args, tessaly::platform::packaged_project_dir()) {
        Ok(command) => command,
        Err(Usage(message)) => {
            eprintln!("{message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let result = match command {
        Command::Help => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Command::Run(dir, options) => match open_project(&dir) {
            Ok(project) => return game::run(&project, &options),
            Err(err) => Err(err.to_string()),
        },
        Command::Package { project, out } => package::package(&project, &out).map(|summary| {
            println!("{summary}");
        }),
        Command::New { dir, template } => new::create(&dir, template).map(|()| {
            println!(
                "created {}; play it with `tessaly_runtime run {}`",
                dir.display(),
                dir.display()
            );
        }),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            log::error!("{message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn commands() {
        let Ok(Command::Run(dir, options)) = parse(
            args("run game --scene s.scene.ron --frames 5 --backend vulkan"),
            None,
        ) else {
            panic!("not run");
        };
        assert_eq!(dir, PathBuf::from("game"));
        assert_eq!(options.scene.as_deref(), Some("s.scene.ron"));
        assert_eq!(options.frames, Some(5));
        assert_eq!(options.backend, Backend::Vulkan);
        assert!(matches!(
            parse(args("package game --out dist"), None),
            Ok(Command::Package { .. })
        ));
        assert!(matches!(
            parse(args("new game --template empty"), None),
            Ok(Command::New {
                template: new::Template::Empty,
                ..
            })
        ));
        assert!(matches!(parse(vec![], None), Ok(Command::Help)));
        for bad in [
            "run",
            "run --frames 3",
            "run game --frames x",
            "run game --backend glide",
            "package game",
            "new game --template huge",
            "jump",
        ] {
            assert!(parse(args(bad), None).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_packaged_game_takes_the_options_of_run() {
        let packaged = Some(PathBuf::from("assets"));
        let Ok(Command::Run(dir, options)) = parse(args("--frames 9"), packaged.clone()) else {
            panic!("not run");
        };
        assert_eq!(dir, PathBuf::from("assets"));
        assert_eq!(options.frames, Some(9));
        assert!(matches!(
            parse(vec![], packaged.clone()),
            Ok(Command::Run(..))
        ));
        assert!(parse(args("--fly"), packaged).is_err());
    }
}
