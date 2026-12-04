//! Mixes voices into a stereo buffer, without locks or allocations.

use crate::sound::Sound;

/// Identifies a playing voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VoiceId(pub u64);

/// How a voice plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceParams {
    /// Linear gain of the left and right outputs.
    pub gains: [f32; 2],
    /// Playback speed; 1 plays the sound as recorded.
    pub pitch: f32,
    /// Starts again at the end instead of stopping.
    pub looping: bool,
}

impl Default for VoiceParams {
    fn default() -> Self {
        Self {
            gains: [1.0, 1.0],
            pitch: 1.0,
            looping: false,
        }
    }
}

struct Voice {
    id: VoiceId,
    sound: Sound,
    /// Position in source frames.
    position: f64,
    /// Gains reached at the end of the current buffer.
    target: [f32; 2],
    /// Gains at the start of the current buffer.
    current: [f32; 2],
    pitch: f32,
    looping: bool,
}

/// Plays sounds into an interleaved stereo buffer at a fixed rate.
pub struct Mixer {
    sample_rate: u32,
    voices: Vec<Option<Voice>>,
    /// Voices that ended, with their sounds, for the caller to collect so
    /// that no sound is freed while mixing.
    finished: Vec<(VoiceId, Sound)>,
}

impl std::fmt::Debug for Mixer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mixer")
            .field("sample_rate", &self.sample_rate)
            .field("voices", &self.voices.iter().flatten().count())
            .finish_non_exhaustive()
    }
}

impl Mixer {
    /// A mixer for output at `sample_rate` that plays at most `max_voices`
    /// voices at once.
    pub fn new(sample_rate: u32, max_voices: usize) -> Self {
        Self {
            sample_rate,
            voices: (0..max_voices).map(|_| None).collect(),
            finished: Vec::with_capacity(max_voices),
        }
    }

    /// The output rate.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// How many voices are playing.
    pub fn voice_count(&self) -> usize {
        self.voices.iter().filter(|v| v.is_some()).count()
    }

    /// Starts a voice. Gives the sound back if every voice is in use.
    pub fn play(&mut self, id: VoiceId, sound: Sound, params: VoiceParams) -> Result<(), Sound> {
        let Some(slot) = self.voices.iter_mut().find(|v| v.is_none()) else {
            return Err(sound);
        };
        *slot = Some(Voice {
            id,
            sound,
            position: 0.0,
            // A new voice starts at its gains: there is nothing to ramp from.
            target: params.gains,
            current: params.gains,
            pitch: params.pitch,
            looping: params.looping,
        });
        Ok(())
    }

    /// Changes a voice's gains, reached smoothly over the next buffer, and
    /// its pitch.
    pub fn set(&mut self, id: VoiceId, gains: [f32; 2], pitch: f32) {
        if let Some(voice) = self.voice_mut(id) {
            voice.target = gains;
            voice.pitch = pitch;
        }
    }

    /// Stops a voice; it is reported as finished.
    pub fn stop(&mut self, id: VoiceId) {
        if let Some(slot) = self
            .voices
            .iter_mut()
            .find(|v| v.as_ref().is_some_and(|v| v.id == id))
            && let Some(voice) = slot.take()
        {
            self.finished.push((voice.id, voice.sound));
        }
    }

    fn voice_mut(&mut self, id: VoiceId) -> Option<&mut Voice> {
        self.voices.iter_mut().flatten().find(|v| v.id == id)
    }

    /// The voices that ended since the last call, with their sounds.
    pub fn drain_finished(&mut self) -> impl Iterator<Item = (VoiceId, Sound)> + '_ {
        self.finished.drain(..)
    }

    /// Mixes every voice into `out`, interleaved stereo, overwriting it.
    pub fn render(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        let frames = out.len() / 2;
        if frames == 0 {
            return;
        }
        let output_rate = f64::from(self.sample_rate);
        for slot in &mut self.voices {
            let Some(voice) = slot else {
                continue;
            };
            // A second reference, never the last: the voice keeps its own.
            let sound = voice.sound.clone();
            let data = sound.data();
            let step = f64::from(voice.pitch.max(0.0)) * f64::from(data.sample_rate) / output_rate;
            let ended = match data.channels {
                1 => mix_voice::<1>(voice, &data.samples, out, step),
                _ => mix_voice::<2>(voice, &data.samples, out, step),
            };
            voice.current = voice.target;
            if ended && let Some(voice) = slot.take() {
                self.finished.push((voice.id, voice.sound));
            }
        }
    }
}

/// Adds one voice with `C` channels to `out`. Returns whether it ended.
fn mix_voice<const C: usize>(
    voice: &mut Voice,
    samples: &[f32],
    out: &mut [f32],
    step: f64,
) -> bool {
    let (frames_in, _) = samples.as_chunks::<C>();
    let length = frames_in.len();
    if length == 0 {
        return true;
    }
    let (frames_out, _) = out.as_chunks_mut::<2>();
    let count = frames_out.len() as f32;
    let ramp = [
        (voice.target[0] - voice.current[0]) / count,
        (voice.target[1] - voice.current[1]) / count,
    ];
    let mut gains = voice.current;
    let end = length as f64;
    let mut position = voice.position;
    for frame in frames_out {
        let index = position as usize;
        let next = if index + 1 < length {
            index + 1
        } else if voice.looping {
            0
        } else {
            index
        };
        let t = (position - index as f64) as f32;
        let (a, b) = (&frames_in[index], &frames_in[next]);
        let left = a[0] + (b[0] - a[0]) * t;
        let right = a[C - 1] + (b[C - 1] - a[C - 1]) * t;
        frame[0] += left * gains[0];
        frame[1] += right * gains[1];
        gains[0] += ramp[0];
        gains[1] += ramp[1];
        position += step;
        if position >= end {
            if voice.looping {
                position %= end;
            } else {
                voice.position = position;
                return true;
            }
        }
    }
    voice.position = position;
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn constant(value: f32, frames: usize) -> Sound {
        Sound::from_samples(48_000, 1, vec![value; frames])
    }

    #[test]
    fn voices_add_up_and_finish() {
        let mut mixer = Mixer::new(48_000, 4);
        mixer
            .play(VoiceId(1), constant(0.25, 100), VoiceParams::default())
            .unwrap();
        mixer
            .play(
                VoiceId(2),
                constant(0.5, 300),
                VoiceParams {
                    gains: [1.0, 0.0],
                    ..VoiceParams::default()
                },
            )
            .unwrap();
        let mut out = vec![0.0; 2 * 200];
        mixer.render(&mut out);
        assert_eq!(&out[..2], &[0.75, 0.25]);
        // The first voice ended after 100 frames.
        assert_eq!(&out[2 * 150..2 * 150 + 2], &[0.5, 0.0]);
        let finished: Vec<_> = mixer.drain_finished().map(|(id, _)| id).collect();
        assert_eq!(finished, [VoiceId(1)]);
        assert_eq!(mixer.voice_count(), 1);
    }

    #[test]
    fn pitch_and_rate_change_the_speed() {
        // A 24 kHz sound on a 48 kHz mixer at pitch 0.5 advances a quarter
        // of a source frame per output frame.
        let ramp: Vec<f32> = (0..10).map(|i| i as f32).collect();
        let sound = Sound::from_samples(24_000, 1, ramp);
        let mut mixer = Mixer::new(48_000, 1);
        let params = VoiceParams {
            pitch: 0.5,
            ..VoiceParams::default()
        };
        mixer.play(VoiceId(1), sound, params).unwrap();
        let mut out = vec![0.0; 2 * 4];
        mixer.render(&mut out);
        let left: Vec<f32> = out.chunks(2).map(|f| f[0]).collect();
        assert_eq!(left, [0.0, 0.25, 0.5, 0.75]);
    }

    #[test]
    fn looping_wraps_and_gains_ramp() {
        let mut mixer = Mixer::new(48_000, 1);
        let params = VoiceParams {
            looping: true,
            ..VoiceParams::default()
        };
        mixer.play(VoiceId(7), constant(1.0, 3), params).unwrap();
        let mut out = vec![0.0; 2 * 10];
        mixer.render(&mut out);
        assert!(out.iter().all(|&s| s == 1.0));
        mixer.set(VoiceId(7), [0.0, 0.0], 1.0);
        mixer.render(&mut out);
        // From 1 down towards 0 over the buffer, without a jump.
        let left: Vec<f32> = out.chunks(2).map(|f| f[0]).collect();
        assert_eq!(left[0], 1.0);
        assert!(left.windows(2).all(|w| w[1] < w[0] && w[0] - w[1] < 0.11));
        mixer.render(&mut out);
        assert!(out.iter().all(|&s| s == 0.0));
        assert_eq!(mixer.drain_finished().count(), 0);
        mixer.stop(VoiceId(7));
        assert_eq!(mixer.drain_finished().count(), 1);
    }

    #[test]
    fn a_full_mixer_gives_the_sound_back() {
        let mut mixer = Mixer::new(48_000, 1);
        mixer
            .play(VoiceId(1), constant(1.0, 10), VoiceParams::default())
            .unwrap();
        assert!(
            mixer
                .play(VoiceId(2), constant(1.0, 10), VoiceParams::default())
                .is_err()
        );
    }

    #[test]
    fn stereo_sounds_keep_their_channels() {
        let sound = Sound::from_samples(48_000, 2, vec![0.1, 0.9, 0.1, 0.9]);
        let mut mixer = Mixer::new(48_000, 1);
        mixer
            .play(VoiceId(1), sound, VoiceParams::default())
            .unwrap();
        let mut out = vec![0.0; 2];
        mixer.render(&mut out);
        assert_eq!(out, [0.1, 0.9]);
    }
}
