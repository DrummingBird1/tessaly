//! Decoded sounds.

use std::io::Cursor;
use std::sync::Arc;

/// Samples of a decoded sound.
#[derive(Debug, PartialEq)]
pub struct SoundData {
    /// Frames per second.
    pub sample_rate: u32,
    /// 1 (mono) or 2 (stereo).
    pub channels: u16,
    /// Interleaved samples between -1 and 1.
    pub samples: Vec<f32>,
}

/// A decoded sound, cheap to clone.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound(pub(crate) Arc<SoundData>);

/// Why a sound could not be decoded.
#[derive(Debug)]
pub struct DecodeError(String);

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DecodeError {}

impl Sound {
    /// A sound from interleaved samples. Panics if `channels` is not 1 or
    /// 2, or the samples are not a whole number of frames.
    pub fn from_samples(sample_rate: u32, channels: u16, samples: Vec<f32>) -> Self {
        assert!(matches!(channels, 1 | 2), "sounds are mono or stereo");
        assert!(
            samples.len().is_multiple_of(usize::from(channels)),
            "the samples are whole frames"
        );
        assert!(sample_rate > 0, "the sample rate is positive");
        Self(Arc::new(SoundData {
            sample_rate,
            channels,
            samples,
        }))
    }

    /// Decodes a WAV or Ogg Vorbis file, telling them apart by the header.
    /// Sounds with more than two channels keep the first two.
    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        if bytes.starts_with(b"RIFF") {
            decode_wav(bytes)
        } else if bytes.starts_with(b"OggS") {
            decode_vorbis(bytes)
        } else {
            Err(DecodeError("not a WAV or Ogg Vorbis file".to_owned()))
        }
    }

    /// The samples.
    pub fn data(&self) -> &SoundData {
        &self.0
    }

    /// The length in seconds.
    pub fn duration(&self) -> f64 {
        let frames = self.0.samples.len() / usize::from(self.0.channels);
        frames as f64 / f64::from(self.0.sample_rate)
    }

    /// Encodes the sound as a 16-bit WAV file, for tools and tests.
    pub fn to_wav(&self) -> Vec<u8> {
        let spec = hound::WavSpec {
            channels: self.0.channels,
            sample_rate: self.0.sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut bytes = Cursor::new(Vec::new());
        let mut writer = hound::WavWriter::new(&mut bytes, spec).expect("writing to memory");
        for &sample in &self.0.samples {
            let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
            writer.write_sample(value).expect("writing to memory");
        }
        writer.finalize().expect("writing to memory");
        bytes.into_inner()
    }
}

/// Keeps the first two channels of interleaved samples.
fn first_two(samples: Vec<f32>, channels: u16) -> (Vec<f32>, u16) {
    if channels <= 2 {
        return (samples, channels);
    }
    let kept = samples
        .chunks_exact(usize::from(channels))
        .flat_map(|frame| [frame[0], frame[1]])
        .collect();
    (kept, 2)
}

fn decode_wav(bytes: &[u8]) -> Result<Sound, DecodeError> {
    let reader =
        hound::WavReader::new(Cursor::new(bytes)).map_err(|e| DecodeError(format!("WAV: {e}")))?;
    let spec = reader.spec();
    if spec.channels == 0 || spec.sample_rate == 0 {
        return Err(DecodeError("WAV: no channels or no sample rate".to_owned()));
    }
    let samples: Result<Vec<f32>, _> = match spec.sample_format {
        hound::SampleFormat::Float => reader.into_samples::<f32>().collect(),
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1_i64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .into_samples::<i32>()
                .map(|s| s.map(|s| s as f32 * scale))
                .collect()
        }
    };
    let samples = samples.map_err(|e| DecodeError(format!("WAV: {e}")))?;
    let (samples, channels) = first_two(samples, spec.channels);
    Ok(Sound::from_samples(spec.sample_rate, channels, samples))
}

fn decode_vorbis(bytes: &[u8]) -> Result<Sound, DecodeError> {
    let mut reader = lewton::inside_ogg::OggStreamReader::new(Cursor::new(bytes))
        .map_err(|e| DecodeError(format!("Ogg Vorbis: {e}")))?;
    let channels = u16::from(reader.ident_hdr.audio_channels);
    let sample_rate = reader.ident_hdr.audio_sample_rate;
    if channels == 0 || sample_rate == 0 {
        return Err(DecodeError(
            "Ogg Vorbis: no channels or no sample rate".to_owned(),
        ));
    }
    let mut samples = Vec::new();
    while let Some(packet) = reader
        .read_dec_packet_itl()
        .map_err(|e| DecodeError(format!("Ogg Vorbis: {e}")))?
    {
        samples.extend(packet.iter().map(|&s| f32::from(s) / 32768.0));
    }
    let (samples, channels) = first_two(samples, channels);
    Ok(Sound::from_samples(sample_rate, channels, samples))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_round_trips() {
        let samples: Vec<f32> = (0..200).map(|i| (i as f32 * 0.1).sin() * 0.5).collect();
        let sound = Sound::from_samples(22_050, 2, samples.clone());
        let decoded = Sound::decode(&sound.to_wav()).unwrap();
        assert_eq!(decoded.data().sample_rate, 22_050);
        assert_eq!(decoded.data().channels, 2);
        for (a, b) in decoded.data().samples.iter().zip(&samples) {
            assert!((a - b).abs() < 1e-4);
        }
        assert!((decoded.duration() - 100.0 / 22_050.0).abs() < 1e-9);
    }

    #[test]
    fn other_files_are_errors() {
        assert!(Sound::decode(b"not audio").is_err());
        assert!(Sound::decode(b"RIFF....").is_err());
        assert!(Sound::decode(b"OggS....").is_err());
    }

    #[test]
    fn extra_channels_are_dropped() {
        let (kept, channels) = first_two(vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 3);
        assert_eq!((kept, channels), (vec![1.0, 2.0, 4.0, 5.0], 2));
    }
}
