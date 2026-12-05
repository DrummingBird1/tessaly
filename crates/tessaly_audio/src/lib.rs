//! Audio: a real-time mixer, decoded sounds and 3D sound for entities
//! (RFC 0009).
//!
//! [`Audio`] is a resource that owns the output device. Entities play
//! sounds with an [`AudioSource`] and hear them through the entity with an
//! [`AudioListener`]; [`update_audio`] keeps the voices in step once per
//! frame:
//!
//! ```no_run
//! use tessaly_audio::{Audio, AudioListener, AudioSource, update_audio};
//! use tessaly_ecs::World;
//! use tessaly_math::Transform;
//!
//! let mut world = World::new();
//! world.insert_resource(Audio::new("assets"));
//! world.spawn((Transform::IDENTITY, AudioListener));
//! world.spawn((Transform::IDENTITY, AudioSource::new("sounds/hum.ogg").looping()));
//! // Each frame, after transforms are propagated:
//! update_audio(&mut world, 1.0 / 60.0);
//! ```
//!
//! The mixer runs on the device's thread and never locks, allocates or
//! frees memory there: commands reach it through a ring buffer, and
//! finished voices come back through another so their sounds are dropped
//! on the game thread.

mod error;
mod mixer;
mod output;
mod sound;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tessaly_ecs::{Entity, GlobalTransform, SceneRegistry, World};
use tessaly_math::Vec3;

#[allow(deprecated)]
pub use error::DecodeError;
pub use error::{Error, Result};
pub use mixer::{Mixer, VoiceId, VoiceParams};
pub use sound::{Sound, SoundData};

use output::{Backend, Command, Device, Frontend};

/// Voices that can play at once.
pub const MAX_VOICES: usize = 256;

/// Plays a sound from an entity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSource {
    /// The `.wav` or `.ogg` file, relative to the project.
    pub sound: String,
    /// Linear volume; 1 plays the sound as recorded.
    pub volume: f32,
    /// Playback speed; 1 plays the sound as recorded.
    pub pitch: f32,
    /// Plays again from the start when it ends. A sound that does not loop
    /// removes its `AudioSource` when it ends.
    pub looping: bool,
    /// Heard from the entity's position, or as is when `false`.
    pub spatial: bool,
    /// Closer than this, the sound plays at full volume.
    pub min_distance: f32,
    /// Farther than this, the sound is silent.
    pub max_distance: f32,
}

impl Default for AudioSource {
    fn default() -> Self {
        Self {
            sound: String::new(),
            volume: 1.0,
            pitch: 1.0,
            looping: false,
            spatial: true,
            min_distance: 1.0,
            max_distance: 50.0,
        }
    }
}

impl AudioSource {
    /// A spatial source that plays `sound` once.
    pub fn new(sound: impl Into<String>) -> Self {
        Self {
            sound: sound.into(),
            ..Self::default()
        }
    }

    /// Makes the source loop.
    #[must_use]
    pub fn looping(mut self) -> Self {
        self.looping = true;
        self
    }

    /// Sets the volume.
    #[must_use]
    pub fn with_volume(mut self, volume: f32) -> Self {
        self.volume = volume;
        self
    }
}

/// Marks the entity whose position and orientation hear spatial sounds.
/// Without one, the listener is at the origin, facing −Z.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioListener;

/// Registers [`AudioSource`] and [`AudioListener`] with a scene registry,
/// saved as `tessaly::AudioSource` and `tessaly::AudioListener`.
pub fn register_scene_components(registry: &mut SceneRegistry) {
    registry
        .register_default::<AudioSource>("tessaly::AudioSource")
        .register_default::<AudioListener>("tessaly::AudioListener");
}

enum Output {
    /// A device mixes on its own thread.
    Device(#[allow(dead_code, reason = "dropping it stops the device")] Device),
    /// No device: the mixer runs on the game thread. `automatic` mixers
    /// advance with [`update_audio`] and discard the samples; manual ones
    /// are rendered with [`Audio::render`].
    Local {
        backend: Box<Backend>,
        automatic: bool,
        scratch: Vec<f32>,
    },
}

struct Playing {
    voice: VoiceId,
    sound: String,
}

/// The audio output, and the sounds and voices of the world.
pub struct Audio {
    frontend: std::sync::Mutex<Frontend>,
    output: std::sync::Mutex<Output>,
    sample_rate: u32,
    next_voice: u64,
    root: PathBuf,
    sounds: HashMap<String, Result<Sound>>,
    playing: HashMap<Entity, Playing>,
    volume: f32,
}

impl std::fmt::Debug for Audio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Audio")
            .field("sample_rate", &self.sample_rate)
            .field("root", &self.root)
            .field("sounds", &self.sounds.len())
            .field("playing", &self.playing.len())
            .finish_non_exhaustive()
    }
}

impl Audio {
    /// Opens the default output device, loading sounds relative to `root`.
    /// Without a device, sounds play silently, so the game behaves the same.
    pub fn new(root: impl AsRef<Path>) -> Self {
        match output::open(MAX_VOICES) {
            Ok((frontend, device, rate)) => {
                log::info!("audio output at {rate} Hz");
                Self::with_output(root, frontend, Output::Device(device), rate)
            }
            Err(err) => {
                log::warn!("no audio output, sounds are silent: {err}");
                Self::silent(root)
            }
        }
    }

    /// Audio that never opens a device: sounds play silently, in time with
    /// [`update_audio`], so they still end. For servers and tests.
    pub fn silent(root: impl AsRef<Path>) -> Self {
        Self::local(root, 48_000, true)
    }

    /// Audio without a device, mixed only when [`render`](Self::render) is
    /// called: for tests and offline rendering.
    pub fn headless(root: impl AsRef<Path>, sample_rate: u32) -> Self {
        Self::local(root, sample_rate, false)
    }

    fn local(root: impl AsRef<Path>, sample_rate: u32, automatic: bool) -> Self {
        let (frontend, backend) = output::channel(sample_rate, MAX_VOICES);
        let output = Output::Local {
            backend: Box::new(backend),
            automatic,
            scratch: Vec::new(),
        };
        Self::with_output(root, frontend, output, sample_rate)
    }

    fn with_output(root: impl AsRef<Path>, frontend: Frontend, output: Output, rate: u32) -> Self {
        Self {
            frontend: std::sync::Mutex::new(frontend),
            output: std::sync::Mutex::new(output),
            sample_rate: rate,
            next_voice: 1,
            root: root.as_ref().to_path_buf(),
            sounds: HashMap::new(),
            playing: HashMap::new(),
            volume: 1.0,
        }
    }

    /// The output's sample rate.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The volume every sound is multiplied by, from 0 (silent) to 1 (as
    /// recorded): the game's volume setting.
    pub fn volume(&self) -> f32 {
        self.volume
    }

    /// Sets [`volume`](Self::volume), clamped to 0 to 1. Voices that are
    /// already playing change at the next [`update_audio`] or
    /// [`set`](Self::set).
    pub fn set_volume(&mut self, volume: f32) {
        self.volume = if volume.is_nan() {
            1.0
        } else {
            volume.clamp(0.0, 1.0)
        };
    }

    /// Whether sounds reach a device.
    pub fn has_device(&self) -> bool {
        let output = self.output.lock().unwrap_or_else(|e| e.into_inner());
        matches!(*output, Output::Device(_))
    }

    fn frontend(&mut self) -> &mut Frontend {
        self.frontend.get_mut().unwrap_or_else(|e| e.into_inner())
    }

    fn output_mut(&mut self) -> &mut Output {
        self.output.get_mut().unwrap_or_else(|e| e.into_inner())
    }

    fn send(&mut self, command: Command) {
        if self.frontend().commands.push(command).is_err() {
            log::warn!("too many audio commands in one frame; one was dropped");
        }
    }

    /// The sound at `path` (relative to the root), decoded on first use.
    pub fn load(&mut self, path: &str) -> Result<Sound> {
        let root = &self.root;
        self.sounds
            .entry(path.to_owned())
            .or_insert_with(|| {
                let file = root.join(path);
                let result = match std::fs::read(&file) {
                    Ok(bytes) => Sound::decode(&bytes).map_err(|e| e.in_file(PathBuf::from(path))),
                    Err(err) => Err(Error::Read {
                        path: file,
                        source: std::sync::Arc::new(err),
                    }),
                };
                if let Err(err) = &result {
                    log::error!("{err}");
                }
                result
            })
            .clone()
    }

    /// Forgets a decoded sound, after its file changed. Voices playing it
    /// keep the old samples.
    pub fn reload(&mut self, path: &str) {
        self.sounds.remove(path);
    }

    /// The sounds that failed to load, with the reasons.
    pub fn errors(&self) -> Vec<(&str, &Error)> {
        let mut errors: Vec<_> = self
            .sounds
            .iter()
            .filter_map(|(path, result)| Some((path.as_str(), result.as_ref().err()?)))
            .collect();
        errors.sort_unstable_by_key(|(path, _)| *path);
        errors
    }

    /// Plays a sound that belongs to no entity, such as an interface click.
    /// Its gains are multiplied by [`volume`](Self::volume).
    pub fn play(&mut self, sound: &Sound, mut params: VoiceParams) -> VoiceId {
        params.gains = params.gains.map(|gain| gain * self.volume);
        let id = VoiceId(self.next_voice);
        self.next_voice += 1;
        self.send(Command::Play(id, sound.clone(), params));
        id
    }

    /// Changes a voice's gains (reached smoothly, and multiplied by
    /// [`volume`](Self::volume)) and pitch.
    pub fn set(&mut self, voice: VoiceId, gains: [f32; 2], pitch: f32) {
        let gains = gains.map(|gain| gain * self.volume);
        self.send(Command::Set(voice, gains, pitch));
    }

    /// Stops a voice.
    pub fn stop(&mut self, voice: VoiceId) {
        self.send(Command::Stop(voice));
    }

    /// Mixes the next `out.len() / 2` frames into `out`, interleaved
    /// stereo. Only audio made with [`headless`](Self::headless) renders
    /// here; others leave `out` silent and return `false`.
    pub fn render(&mut self, out: &mut [f32]) -> bool {
        match self.output_mut() {
            Output::Local {
                backend,
                automatic: false,
                ..
            } => {
                backend.process(out);
                true
            }
            _ => {
                out.fill(0.0);
                false
            }
        }
    }

    /// Advances a silent local mixer by `dt` seconds.
    fn advance(&mut self, dt: f32) {
        let rate = self.sample_rate;
        if let Output::Local {
            backend,
            automatic: true,
            scratch,
        } = self.output_mut()
        {
            let frames = (f64::from(dt.max(0.0)) * f64::from(rate)).round() as usize;
            scratch.resize(frames * 2, 0.0);
            backend.process(scratch);
        }
    }

    /// The voices that ended since the last call.
    fn take_finished(&mut self) -> Vec<VoiceId> {
        let mut ended = Vec::new();
        while let Ok((voice, sound)) = self.frontend().finished.pop() {
            // The last reference to the sound may go here, on the game thread.
            drop(sound);
            ended.push(voice);
        }
        ended
    }
}

/// The gains of a source heard by a listener at `listener` whose right is
/// `right`: inverse-distance attenuation that fades out at the maximum
/// distance, and equal-power panning.
pub fn spatial_gains(
    source: &AudioSource,
    position: Vec3,
    listener: Vec3,
    right: Vec3,
) -> [f32; 2] {
    let volume = source.volume.max(0.0);
    if !source.spatial {
        return [volume, volume];
    }
    let offset = position - listener;
    let distance = offset.length();
    let min = source.min_distance.max(1e-3);
    let max = source.max_distance.max(min + 1e-3);
    let attenuation = if distance <= min {
        1.0
    } else if distance >= max {
        0.0
    } else {
        (min / distance) * (1.0 - (distance - min) / (max - min))
    };
    let pan = if distance > 1e-4 {
        (offset / distance).dot(right).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
    let gain = volume * attenuation;
    [gain * angle.cos(), gain * angle.sin()]
}

/// Keeps the voices in step with the world's [`AudioSource`]s, once per
/// frame of `dt` seconds:
///
/// - starts sounds for new sources, and stops those whose entity or
///   source went away or changed its sound;
/// - removes the source of a sound that played to its end without looping;
/// - sets each voice's volume and panning from the [`AudioListener`], using
///   [`GlobalTransform`]s (run it after `propagate_transforms`).
///
/// Does nothing if the world has no [`Audio`] resource.
pub fn update_audio(world: &mut World, dt: f32) {
    let listener = world
        .query::<(&GlobalTransform, &AudioListener)>()
        .into_iter()
        .next()
        .map(|(global, _)| {
            (
                global.0.w_axis.truncate(),
                global.0.x_axis.truncate().normalize_or(Vec3::X),
            )
        });
    let (position, right) = listener.unwrap_or((Vec3::ZERO, Vec3::X));
    update_audio_at(world, dt, position, right);
}

/// [`update_audio`] with the listener at `position`, with `right` as its
/// right-hand direction, whatever entities have an [`AudioListener`]: for
/// tools such as an editor, whose camera is not an entity.
pub fn update_audio_at(world: &mut World, dt: f32, listener: Vec3, right: Vec3) {
    let Some(mut audio) = world.remove_resource::<Audio>() else {
        return;
    };
    audio.advance(dt);

    let ended = audio.take_finished();
    let mut done = Vec::new();
    audio.playing.retain(|&entity, playing| {
        let over = ended.contains(&playing.voice);
        if over {
            done.push(entity);
        }
        !over
    });
    for entity in done {
        if world.get::<AudioSource>(entity).is_some_and(|s| !s.looping) {
            world.remove::<AudioSource>(entity);
        }
    }

    // Sources that went away or changed their sound stop.
    let stale: Vec<(Entity, VoiceId)> = audio
        .playing
        .iter()
        .filter(|&(&entity, playing)| {
            world
                .get::<AudioSource>(entity)
                .is_none_or(|source| source.sound != playing.sound)
        })
        .map(|(&entity, playing)| (entity, playing.voice))
        .collect();
    for (entity, voice) in stale {
        audio.stop(voice);
        audio.playing.remove(&entity);
    }

    for (entity, source, global) in
        world.query::<(Entity, &AudioSource, Option<&GlobalTransform>)>()
    {
        let position = global.map_or(Vec3::ZERO, |g| g.0.w_axis.truncate());
        let gains = spatial_gains(source, position, listener, right);
        let pitch = source.pitch.max(0.0);
        if let Some(playing) = audio.playing.get(&entity) {
            let voice = playing.voice;
            audio.set(voice, gains, pitch);
            continue;
        }
        if source.sound.is_empty() {
            continue;
        }
        let Ok(sound) = audio.load(&source.sound) else {
            continue;
        };
        let params = VoiceParams {
            gains,
            pitch,
            looping: source.looping,
        };
        let voice = audio.play(&sound, params);
        audio.playing.insert(
            entity,
            Playing {
                voice,
                sound: source.sound.clone(),
            },
        );
    }
    world.insert_resource(audio);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_and_direction_shape_the_gains() {
        let source = AudioSource::new("x");
        let listener = Vec3::ZERO;
        let right = Vec3::X;
        let near = spatial_gains(&source, Vec3::new(0.0, 0.0, -0.5), listener, right);
        let half = std::f32::consts::FRAC_1_SQRT_2;
        assert!((near[0] - half).abs() < 1e-6 && (near[1] - half).abs() < 1e-6);

        let far = spatial_gains(&source, Vec3::new(0.0, 0.0, -10.0), listener, right);
        assert!(far[0] < near[0] * 0.1 && far[0] > 0.0);
        assert_eq!(
            spatial_gains(&source, Vec3::new(0.0, 0.0, -60.0), listener, right),
            [0.0, 0.0]
        );

        let to_the_right = spatial_gains(&source, Vec3::new(0.5, 0.0, 0.0), listener, right);
        assert!(to_the_right[0].abs() < 1e-6 && (to_the_right[1] - 1.0).abs() < 1e-6);

        let flat = AudioSource {
            spatial: false,
            volume: 0.5,
            ..AudioSource::new("x")
        };
        assert_eq!(
            spatial_gains(&flat, Vec3::new(0.0, 0.0, -60.0), listener, right),
            [0.5, 0.5]
        );
    }
}
