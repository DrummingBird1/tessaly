# RFC 0009: Audio

- **Status:** Draft
- **Author(s):** Tessaly contributors
- **Pull request:** the M5 pull request that implements `tessaly_audio`

## Summary

Implement `tessaly_audio`: a mixer that runs on the audio device's thread
without locks or allocations, sounds decoded from WAV and Ogg Vorbis, and
3D sound for entities. An `AudioSource` component plays a sound file from
an entity, and an `AudioListener` component marks the entity that hears
(usually the camera). The engine-facing parts are plain ECS components and
one system, so scenes save them and the editor edits them like any other
component.

## Motivation

A game without sound is not finished, and M5 is about gameplay. Audio also
needs care from the start: an audio callback that waits on a lock or
allocates memory glitches, and the API should be shaped so that it cannot.

## Design

### Layers

1. **`Sound`**: decoded samples in memory, `Arc<SoundData>` with a sample
   rate, a channel count (1 or 2) and interleaved `f32` samples.
   `Sound::decode(bytes)` reads WAV (`hound`) and Ogg Vorbis (`lewton`);
   the format is detected from the header. Streaming long music from disk
   is left for later.
2. **`Mixer`**: plays voices into an interleaved stereo `f32` buffer at the
   output rate. Each voice has a sound, a gain for each ear, a pitch, a
   position and whether it loops. Rate conversion is linear interpolation,
   and gain changes ramp over one buffer so they never click. The mixer
   knows nothing about devices, which makes it testable sample by sample.
3. **`Audio`**: a resource that owns the output stream (`cpal`: WASAPI on
   Windows, ALSA on Linux, AAudio on Android, Core Audio on Apple) and
   talks to the mixer on the device thread through two single-producer,
   single-consumer ring buffers (`rtrb`). Commands go in (play, set gains
   and pitch, stop); finished voices and their sounds come back, so the
   last reference to a sound is dropped on the game thread and the audio
   thread never frees memory. Without a device (servers, CI) `Audio`
   still accepts commands and drops them, and `Audio::headless()` makes
   one on purpose.

### Components and the system

```rust
pub struct AudioSource {
    pub sound: String,       // project-relative path of a .wav or .ogg
    pub volume: f32,         // linear, 1.0 = as recorded
    pub pitch: f32,          // playback speed, 1.0 = as recorded
    pub looping: bool,
    pub spatial: bool,       // positioned in 3D, or heard as is
    pub min_distance: f32,   // full volume closer than this
    pub max_distance: f32,   // silent beyond this
}
pub struct AudioListener;
```

`update_audio(world)` runs once per frame. It loads sounds by path (once,
cached in the `Audio` resource, relative to the project directory), starts
a voice for each `AudioSource` without one, stops voices whose entity or
component went away, and sets each voice's gains from the listener:

- Distance attenuation follows the inverse distance law between
  `min_distance` and `max_distance`, then fades linearly to zero at
  `max_distance`, so far sounds stop instead of lingering.
- Panning is equal-power, from the angle between the listener's right
  vector and the direction to the source.

Positions come from `GlobalTransform`. One-shot sounds that end remove
their `AudioSource`, so a script or system can add one to play a sound
again. `Audio::play(sound, volume)` plays a sound without an entity, for
interface clicks.

### Threading and platforms

Only the device callback runs on the audio thread. It never locks, never
allocates and never frees: voices are a fixed-size array (256 by
default), and commands that do not fit are dropped with a warning on the
game thread. On Linux the build needs ALSA's development files
(`libasound2-dev`).

## Performance and safety

Mixing costs about 5 ns per voice per output frame (measured: 64 voices
into 1024 frames in 0.32 ms), so 256 voices at 48 kHz take about 6% of one
core. Sounds are kept
decoded in memory, 4 bytes per sample. No new `unsafe` code.

## Alternatives

- **Symphonia** decodes more formats, but its MPL-2.0 license is not on
  the list `deny.toml` allows.
- **Kira or rodio** are complete audio libraries; owning the mixer keeps
  the real-time rules visible and lets the engine add buses and effects
  without fighting an abstraction.
- **A mutex around the mixer**: simpler, but a game thread holding it would
  glitch the audio.

## Migration

None: this adds a crate and components.

## Unresolved questions

- Mixer buses (music, effects, voice) and effects such as reverb.
- Streaming long files instead of decoding them whole.
- Sound from scripts: a new `audio` interface in the WIT API.
