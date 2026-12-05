# 8. Audio

`tessaly::audio` plays sounds from entities, in 3D: a sound to the left is
heard on the left, and a sound far away is quiet.

## Playing sounds

The `Audio` resource owns the sound card and the sounds loaded from the
project. An entity with an `AudioSource` plays a sound. The entity with the
`AudioListener` hears the sounds, usually the camera or the player. Call
`update_audio` once per frame, after `propagate_transforms`:

```rust no_run
use tessaly::audio::update_audio;
use tessaly::ecs::propagate_transforms;
use tessaly::prelude::*;

fn main() {
    let mut world = World::new();
    // Sound files are relative to `assets`.
    world.insert_resource(Audio::new("assets"));

    world.spawn((Transform::from_translation(Vec3::new(0.0, 1.6, 5.0)), AudioListener));
    // A waterfall that rushes on and on, 20 metres away.
    world.spawn((
        Transform::from_translation(Vec3::new(20.0, 0.0, 0.0)),
        AudioSource::new("sounds/waterfall.ogg").looping().with_volume(0.8),
    ));

    loop {
        // ... update the game ...
        propagate_transforms(&mut world);
        update_audio(&mut world, 1.0 / 60.0);
    }
}
```

`update_audio` keeps the sounds in step with the world. It starts sounds
for new sources and stops those whose entities or sources are gone. A sound
that does not loop removes its `AudioSource` when it ends, so the entity
can play another one later. It also sets each sound's volume and
left-right balance from where the source is, seen from the listener.

An `AudioSource` has these settings:

| Field | Meaning | Default |
|---|---|---|
| `sound` | the `.wav` or `.ogg` (Vorbis) file | |
| `volume` | linear volume; 1 plays the file as recorded | 1 |
| `pitch` | playback speed; 2 is an octave higher and twice as fast | 1 |
| `looping` | start again at the end | `false` |
| `spatial` | heard from the entity's position; `false` plays it as is, for music and menus | `true` |
| `min_distance` | closer than this, the sound plays at full volume | 1 m |
| `max_distance` | farther than this, the sound is silent | 50 m |

Sources are components, so scenes save them and scripts can set them
(chapter 7). Beacons' beacon script starts its chime that way:

```ron
"tessaly::AudioSource": (sound: "sounds/chime.wav", volume: 1.0, pitch: 1.0, looping: false, spatial: true, min_distance: 3.0, max_distance: 60.0),
```

When the camera is not an entity, as in an editor or a third-person
camera that the game computes, `update_audio_at(world, dt, position, right)`
hears from that point instead.

## Volume and the settings menu

`Audio::set_volume` multiplies every sound, from 0 to 1. It is the game's
volume setting:

```rust
use tessaly::prelude::*;

fn main() {
    let mut audio = Audio::silent("assets");
    audio.set_volume(0.5);
    assert_eq!(audio.volume(), 0.5);
    audio.set_volume(3.0); // Clamped.
    assert_eq!(audio.volume(), 1.0);
}
```

## Without a sound card

`Audio::new` plays silently when the machine has no sound card, so the
game behaves the same. `Audio::has_device()` says which case it is. Two
other constructors never open a device:

- `Audio::silent(root)` keeps time with `update_audio`, so sounds still
  end and remove their sources. Use it for tests and servers.
- `Audio::headless(root, sample_rate)` mixes only when `Audio::render` is
  called, into a buffer you pass. Use it for offline rendering and for
  tests that check the samples.

```rust
use tessaly::audio::update_audio;
use tessaly::prelude::*;

fn main() {
    let mut world = World::new();
    world.insert_resource(Audio::silent("assets"));
    world.spawn((Transform::IDENTITY, AudioSource::new("sounds/missing.wav")));
    update_audio(&mut world, 1.0 / 60.0);

    // A file that cannot be loaded is reported, and the game goes on.
    let audio = world.resource::<Audio>().unwrap();
    let errors = audio.errors();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].0, "sounds/missing.wav");
}
```

`Audio::reload(path)` loads a file again after it changed.

## How the mixer works

The mixer runs on the sound card's thread and never waits for a lock,
allocates memory or frees memory there. Such pauses would be heard as
clicks. The game thread sends it commands through a ring buffer, and
finished sounds come back through another one, so they are freed on the
game thread. Up to 256 sounds play at once (`audio::MAX_VOICES`). Gains
change smoothly over each buffer, so moving sources do not click either.

Next: [animation](09-animation.md).
