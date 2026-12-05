//! Beacons: a small game made with Tessaly (RFC 0016).
//!
//! ```text
//! tessaly_demo [--assets dir] [--frames N] [--backend auto|vulkan|d3d12]
//!              [--language en|he|ar] [--screenshot out.png]
//!              [--screen title|paused|settings|touch] [--replay walkthrough.ron]
//!              [--record walkthrough.ron]
//! ```
//!
//! Walk with W, A, S and D or the arrow keys, turn the camera with the mouse
//! while a button is held (or with Q and R), jump with Space, light a
//! beacon with E; Escape pauses. On a touch screen, a stick on the left
//! half walks, dragging on the right half turns the camera, and buttons
//! jump, light beacons and pause (`touch.rs`).
//!
//! `--frames` closes the game after that many frames, for smoke tests, and
//! the game then exits with code 1 if the graphics API's validation
//! reported errors. `--screenshot` opens no window: it walks the robot to
//! the first beacon offscreen, lights it, waits for its bridge and saves
//! the last frame as a PNG, with the HUD or the `--screen` given
//! (`touch` shows the touch controls, with a thumb on the stick).
//! `--replay` plays a walkthrough of recorded input without a window or a
//! GPU, with a fixed time step, and exits with code 1 unless it lit the
//! beacons it expects; see `replay.rs`. `--record` writes one while you
//! play, from the start of the last game, with the game stepping 1/60 s
//! each frame, and expects the beacons you lit. The assets default to the
//! `assets` directory next to the game's `Cargo.toml`.

mod app;
mod components;
mod game;
mod lang;
mod menu;
mod replay;
mod touch;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use app::{Args, Renderer, TITLE, play};
use game::{Game, Input};
use lang::Language;
use menu::{Menu, Screen};
use tessaly::gpu::{AnyDevice, Backend, DeviceOptions, validation_error_count};
use tessaly::math::Vec2;
use tessaly::rhi::{Access, Device, Format, TextureDesc, TextureUsage};
use tessaly::ui::UiInput;
use touch::TouchControls;
use winit::event_loop::EventLoop;

/// The input of the screenshot's walk, by frame at 60 frames per second:
/// forward to the first beacon's row, right to the beacon, light it, then
/// wait for the bridge to rise.
fn screenshot_input(frame: u32) -> Input {
    match frame {
        0..80 => Input {
            movement: Vec2::new(0.0, 1.0),
            ..Input::default()
        },
        80..128 => Input {
            movement: Vec2::new(1.0, 0.0),
            ..Input::default()
        },
        128 => Input {
            action: true,
            ..Input::default()
        },
        _ => Input::default(),
    }
}

/// Plays the screenshot's walk offscreen and saves the last frame as a PNG.
/// The interface shows `screen` in `language`.
fn screenshot(
    game: &mut Game,
    assets: &Path,
    path: &Path,
    backend: Backend,
    (screen, touch, language): (Screen, bool, Language),
) -> Result<(), String> {
    const WIDTH: u32 = 1280;
    const HEIGHT: u32 = 720;
    const FRAMES: u32 = 300;
    // Rgba, not the swapchain's Bgra: the bytes go straight into the PNG.
    const FORMAT: Format = Format::Rgba8Srgb;

    let mut device =
        AnyDevice::new_headless(backend, &DeviceOptions::new(TITLE)).map_err(|e| e.to_string())?;
    let target = device
        .create_texture(
            &TextureDesc::new_2d(
                WIDTH,
                HEIGHT,
                FORMAT,
                TextureUsage::COLOR_ATTACHMENT | TextureUsage::TRANSFER_SRC,
            ),
            "screenshot",
        )
        .map_err(|e| e.to_string())?;
    let mut renderer = Renderer::new(device, assets);
    let mut menu = Menu::new();
    menu.screen = screen;
    menu.settings.language = language;
    let layout = touch::Layout {
        size: [WIDTH as f32, HEIGHT as f32],
        scale: 1.0,
    };
    let mut controls = TouchControls::default();
    if touch {
        // A thumb pushing the stick forward and to the right.
        controls.touch(0, touch::Phase::Started, Vec2::new(150.0, 560.0), layout);
        controls.touch(0, touch::Phase::Moved, Vec2::new(180.0, 515.0), layout);
    }
    let mut draw = || -> tessaly::Result<Vec<u8>> {
        for frame in 0..FRAMES {
            game.update(&screenshot_input(frame), 1.0 / 60.0);
            renderer
                .device
                .begin_frame()?
                .expect("headless frames always run");
            let size = [WIDTH as f32, HEIGHT as f32];
            let (mut output, _) = menu.build(size, 1.0, UiInput::default(), game);
            controls.draw(layout, &mut output);
            renderer.draw(
                game,
                (&output, menu.ui.atlas_mut()),
                (target, FORMAT, Access::TransferSrc, WIDTH, HEIGHT),
            )?;
            renderer.device.end_frame()?;
        }
        renderer.device.wait_idle()?;
        Ok(renderer.device.read_texture(target, Access::TransferSrc)?)
    };
    let pixels = draw();
    log::info!("beacons lit: {}", game.lit_count());
    renderer.device.destroy_texture(target);
    renderer.shut_down();
    let pixels = pixels.map_err(|e| e.to_string())?;

    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), WIDTH, HEIGHT);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&pixels).map_err(|e| e.to_string())
}

/// Plays the walkthrough at `path` and checks that it lit its beacons.
fn replay(game: &mut Game, path: &Path) -> ExitCode {
    let walkthrough = match std::fs::read_to_string(path)
        .map_err(|e| e.to_string())
        .and_then(|text| replay::Walkthrough::parse(&text))
    {
        Ok(walkthrough) => walkthrough,
        Err(err) => {
            log::error!("{}: {err}", path.display());
            return ExitCode::FAILURE;
        }
    };
    let started = Instant::now();
    let lit = walkthrough.play(game, |_| {});
    log::info!(
        "replayed {} frames ({:.0} s of play) in {:.2} s: {lit} of {} expected beacons lit",
        walkthrough.frames(),
        walkthrough.frames() as f32 * replay::DT,
        started.elapsed().as_secs_f32(),
        walkthrough.expect_lit,
    );
    if lit >= walkthrough.expect_lit {
        ExitCode::SUCCESS
    } else {
        log::error!("the robot ended at {}", game.robot_position());
        ExitCode::FAILURE
    }
}

fn parse_args() -> Result<Args, String> {
    let mut args = std::env::args().skip(1);
    let mut assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
    let mut frames = None;
    let mut screenshot = None;
    let mut backend = None;
    let mut language = Language::default();
    let mut screen = Screen::Playing;
    let mut touch = false;
    let mut replay = None;
    let mut record = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--record" => {
                record = Some(PathBuf::from(
                    args.next().ok_or("--record needs a file path")?,
                ));
            }
            "--replay" => {
                replay = Some(PathBuf::from(
                    args.next().ok_or("--replay needs a walkthrough file")?,
                ));
            }
            "--screen" => {
                let name = args.next().ok_or("--screen needs a name")?;
                screen = match name.as_str() {
                    "title" => Screen::Title,
                    "paused" => Screen::Paused,
                    "settings" => Screen::Settings {
                        from: menu::Back::Paused,
                    },
                    "touch" => {
                        touch = true;
                        Screen::Playing
                    }
                    _ => return Err(format!("unknown screen: {name}")),
                };
            }
            "--language" => {
                let code = args.next().ok_or("--language needs en, he or ar")?;
                language = match code.as_str() {
                    "en" => Language::English,
                    "he" => Language::Hebrew,
                    "ar" => Language::Arabic,
                    _ => return Err(format!("unknown language: {code}")),
                };
            }
            "--assets" => assets = PathBuf::from(args.next().ok_or("--assets needs a directory")?),
            "--frames" => {
                let value = args.next().ok_or("--frames needs a number")?;
                frames = Some(
                    value
                        .parse()
                        .map_err(|_| format!("not a number: {value}"))?,
                );
            }
            "--screenshot" => {
                screenshot = Some(PathBuf::from(
                    args.next().ok_or("--screenshot needs a file path")?,
                ));
            }
            "--backend" => {
                let name = args.next().ok_or("--backend needs a name")?;
                backend =
                    Some(Backend::parse(&name).ok_or_else(|| format!("unknown backend: {name}"))?);
            }
            "--help" | "-h" => {
                return Err(
                    "usage: tessaly_demo [--assets dir] [--frames N] [--backend name] [--language en|he|ar] [--screenshot out.png] [--screen title|paused|settings|touch] [--replay walkthrough.ron] [--record walkthrough.ron]"
                        .to_owned(),
                );
            }
            _ => return Err(format!("unknown argument: {arg}")),
        }
    }
    Ok(Args {
        assets,
        replay,
        record,
        language,
        screen,
        touch,
        frames,
        screenshot,
        backend: backend.unwrap_or_else(Backend::from_env),
    })
}

fn main() -> ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let args = match parse_args() {
        Ok(args) => args,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };
    let mut game = match Game::new(&args.assets, args.screenshot.is_none()) {
        Ok(game) => game,
        Err(err) => {
            log::error!("{err}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(path) = &args.replay {
        return replay(&mut game, path);
    }
    if let Some(path) = &args.screenshot {
        let result = screenshot(
            &mut game,
            &args.assets,
            path,
            args.backend,
            (args.screen, args.touch, args.language),
        );
        let errors = validation_error_count();
        return match result {
            Ok(()) if errors == 0 => {
                log::info!("saved {}", path.display());
                ExitCode::SUCCESS
            }
            Ok(()) => {
                log::error!("validation errors: {errors}");
                ExitCode::FAILURE
            }
            Err(err) => {
                log::error!("screenshot failed: {err}");
                ExitCode::FAILURE
            }
        };
    }
    let event_loop = match EventLoop::new() {
        Ok(event_loop) => event_loop,
        Err(err) => {
            log::error!("failed to create the event loop: {err}");
            return ExitCode::FAILURE;
        }
    };
    play(event_loop, args, game, true)
}
