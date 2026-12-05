//! Sounds played by entities, mixed without a device.

use std::path::{Path, PathBuf};

use tessaly_audio::{Audio, AudioListener, AudioSource, Sound, VoiceParams, update_audio};
use tessaly_ecs::{World, propagate_transforms};
use tessaly_math::{Transform, Vec3};

const RATE: u32 = 48_000;

/// A directory of its own for test `name`, with a one-second 440 Hz mono
/// tone as `tone.wav`.
fn sounds(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("tessaly-audio-test-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let samples: Vec<f32> = (0..RATE)
        .map(|i| (i as f32 / RATE as f32 * 440.0 * std::f32::consts::TAU).sin() * 0.5)
        .collect();
    std::fs::write(
        dir.join("tone.wav"),
        Sound::from_samples(RATE, 1, samples).to_wav(),
    )
    .unwrap();
    dir
}

/// The loudness of each channel over `frames` frames.
fn render(audio: &mut Audio, frames: usize) -> [f32; 2] {
    let mut out = vec![0.0; frames * 2];
    assert!(audio.render(&mut out));
    let rms = |channel: usize| {
        (out.iter()
            .skip(channel)
            .step_by(2)
            .map(|s| s * s)
            .sum::<f32>()
            / frames as f32)
            .sqrt()
    };
    [rms(0), rms(1)]
}

fn frame(world: &mut World) {
    propagate_transforms(world);
    update_audio(world, 0.0);
}

fn audio(world: &mut World) -> &mut Audio {
    world.resource_mut::<Audio>().unwrap()
}

#[test]
fn sources_play_pan_and_end() {
    let mut world = World::new();
    world.insert_resource(Audio::headless(sounds("pan"), RATE));
    world.spawn((Transform::IDENTITY, AudioListener));
    let source = world.spawn((
        Transform::from_translation(Vec3::new(0.5, 0.0, 0.0)),
        AudioSource::new("tone.wav"),
    ));
    frame(&mut world);
    // The source is to the listener's right.
    let [left, right] = render(audio(&mut world), 4800);
    assert!(right > 0.3 && left < 0.01, "{left} {right}");

    // Moving it to the left pans it there, without a click: the change
    // ramps over one buffer.
    world
        .insert(
            source,
            Transform::from_translation(Vec3::new(-0.5, 0.0, 0.0)),
        )
        .unwrap();
    frame(&mut world);
    render(audio(&mut world), 4800);
    let [left, right] = render(audio(&mut world), 4800);
    assert!(left > 0.3 && right < 0.01, "{left} {right}");

    // Played to the end, the one-shot source is removed.
    render(audio(&mut world), RATE as usize);
    frame(&mut world);
    assert!(world.get::<AudioSource>(source).is_none());
    assert_eq!(render(audio(&mut world), 100), [0.0, 0.0]);
}

#[test]
fn looping_sources_keep_playing_until_removed() {
    let mut world = World::new();
    world.insert_resource(Audio::headless(sounds("loop"), RATE));
    let source = world.spawn((
        Transform::IDENTITY,
        AudioSource {
            spatial: false,
            ..AudioSource::new("tone.wav").looping()
        },
    ));
    frame(&mut world);
    render(audio(&mut world), 3 * RATE as usize);
    frame(&mut world);
    assert!(world.get::<AudioSource>(source).is_some());
    let [left, right] = render(audio(&mut world), 4800);
    assert!((left - right).abs() < 1e-6 && left > 0.3);

    world.remove::<AudioSource>(source);
    frame(&mut world);
    // The stop arrives with the next buffer.
    assert_eq!(render(audio(&mut world), 100), [0.0, 0.0]);
}

#[test]
fn the_volume_scales_every_source() {
    let mut world = World::new();
    world.insert_resource(Audio::headless(sounds("volume"), RATE));
    world.spawn((
        Transform::IDENTITY,
        AudioSource {
            spatial: false,
            ..AudioSource::new("tone.wav").looping()
        },
    ));
    frame(&mut world);
    let [full, _] = render(audio(&mut world), 4800);

    audio(&mut world).set_volume(0.25);
    assert_eq!(audio(&mut world).volume(), 0.25);
    frame(&mut world);
    // The change ramps over one buffer.
    render(audio(&mut world), 4800);
    let [quarter, _] = render(audio(&mut world), 4800);
    assert!(
        (quarter / full - 0.25).abs() < 0.01,
        "{full} became {quarter}"
    );

    audio(&mut world).set_volume(7.0);
    assert_eq!(audio(&mut world).volume(), 1.0, "clamped");
}

#[test]
fn distance_makes_sources_quieter() {
    let loudness = |distance: f32| {
        let mut world = World::new();
        world.insert_resource(Audio::headless(sounds("distance"), RATE));
        world.spawn((
            Transform::from_translation(Vec3::new(0.0, 0.0, -distance)),
            AudioSource::new("tone.wav"),
        ));
        frame(&mut world);
        let [left, right] = render(audio(&mut world), 4800);
        left + right
    };
    let (near, middle, far) = (loudness(1.0), loudness(5.0), loudness(100.0));
    assert!(
        near > middle && middle > 0.0 && far == 0.0,
        "{near} {middle} {far}"
    );
}

#[test]
fn missing_and_broken_files_are_reported() {
    let dir = sounds("errors");
    std::fs::write(dir.join("broken.wav"), b"RIFF nonsense").unwrap();
    let mut world = World::new();
    world.insert_resource(Audio::headless(&dir, RATE));
    world.spawn((Transform::IDENTITY, AudioSource::new("missing.wav")));
    world.spawn((Transform::IDENTITY, AudioSource::new("broken.wav")));
    frame(&mut world);
    let errors: Vec<String> = audio(&mut world)
        .errors()
        .into_iter()
        .map(|(path, _)| path.to_owned())
        .collect();
    assert_eq!(errors, ["broken.wav", "missing.wav"]);
    let audio = audio(&mut world);
    let errors = audio.errors();
    assert!(
        matches!(errors[0].1, tessaly_audio::Error::Decode { path: Some(path), .. } if path.ends_with("broken.wav")),
        "{:?}",
        errors[0].1
    );
    assert!(
        matches!(errors[1].1, tessaly_audio::Error::Read { .. }),
        "{:?}",
        errors[1].1
    );
    assert!(errors[0].1.to_string().starts_with("broken.wav: "));
}

#[test]
fn ogg_vorbis_decodes() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/tone.ogg");
    let sound = Sound::decode(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(sound.data().sample_rate, 22_050);
    assert_eq!(sound.data().channels, 2);
    assert!(
        (sound.duration_secs() - 0.25).abs() < 0.01,
        "{}",
        sound.duration_secs()
    );
    let peak = sound
        .data()
        .samples
        .iter()
        .fold(0.0_f32, |a, s| a.max(s.abs()));
    // ffmpeg's sine source is an eighth of full scale.
    assert!(peak > 0.05 && peak < 0.2, "{peak}");
}

#[test]
fn the_default_device_opens_or_falls_back() {
    // On machines without audio output this plays silently instead.
    let mut audio = Audio::new(sounds("device"));
    let sound = audio.load("tone.wav").unwrap();
    let quiet = VoiceParams {
        gains: [0.0, 0.0],
        ..VoiceParams::default()
    };
    audio.play(&sound, quiet);
    assert!(audio.sample_rate() > 0);
    eprintln!(
        "audio device: {}, {} Hz",
        audio.has_device(),
        audio.sample_rate()
    );
    let mut world = World::new();
    world.insert_resource(audio);
    update_audio(&mut world, 0.1);
}
