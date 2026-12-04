//! Checks what really comes out of the sound card, without a person
//! listening: plays a 440 Hz tone on the left and a 660 Hz tone on the right
//! through `Audio`, records the default output device with WASAPI loopback,
//! and measures the recording. Exits with code 1 if a tone is missing, on the
//! wrong side or at the wrong pitch.
//!
//! ```text
//! cargo run -p tessaly_audio --example loopback_check
//! ```
//!
//! The level is printed but not checked: Windows and the driver may change
//! it after the engine (volume, loudness or "enhancements"). It plays
//! quietly for about a second. Other sounds playing at the same
//! time are recorded too, which can make it fail. Windows only: loopback
//! recording is a WASAPI feature.

use std::process::ExitCode;

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("loopback recording needs WASAPI (Windows)");
    ExitCode::FAILURE
}

#[cfg(windows)]
fn main() -> ExitCode {
    match check() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("FAILED: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Power of `samples` at `frequency`, by the Goertzel algorithm, normalized
/// so that a full-scale sine gives about 0.25.
#[cfg(windows)]
fn power(samples: &[f32], frequency: f32, rate: f32) -> f32 {
    let w = 2.0 * std::f32::consts::PI * frequency / rate;
    let coefficient = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0_f32, 0.0_f32);
    for &x in samples {
        let s = x + coefficient * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    let n = samples.len() as f32;
    (s1 * s1 + s2 * s2 - coefficient * s1 * s2) / (n * n)
}

/// The frequency between `from` and `to` with the most power, in 1 Hz
/// steps.
#[cfg(windows)]
fn peak(samples: &[f32], from: u32, to: u32, rate: f32) -> f32 {
    (from..=to)
        .map(|f| f as f32)
        .max_by(|a, b| power(samples, *a, rate).total_cmp(&power(samples, *b, rate)))
        .unwrap_or(0.0)
}

#[cfg(windows)]
fn check() -> Result<(), String> {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use tessaly_audio::{Audio, Sound, VoiceParams};

    // Record the output device: building an input stream on an output
    // device is WASAPI's loopback mode.
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or("no audio output device")?;
    let config = device
        .default_output_config()
        .map_err(|e| format!("no output configuration: {e}"))?
        .config();
    let channels = usize::from(config.channels);
    let rate = config.sample_rate as f32;
    if channels < 2 {
        return Err(format!(
            "the output has {channels} channel; stereo is needed"
        ));
    }
    let recorded = Arc::new(Mutex::new(Vec::<f32>::new()));
    let sink = Arc::clone(&recorded);
    let stream = device
        .build_input_stream(
            config,
            move |data: &[f32], _: &cpal::InputCallbackInfo| {
                sink.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .extend_from_slice(data);
            },
            |err| eprintln!("loopback: {err}"),
            None,
        )
        .map_err(|e| format!("cannot record the output: {e}"))?;
    stream
        .play()
        .map_err(|e| format!("cannot start recording: {e}"))?;

    // Two quiet tones, one per side, at the engine's own rate.
    let mut audio = Audio::new(std::env::temp_dir());
    if !audio.has_device() {
        return Err("Audio opened no device".to_owned());
    }
    let tone = |frequency: f32| {
        let rate = audio.sample_rate();
        let samples = (0..rate)
            .map(|i| 0.2 * (2.0 * std::f32::consts::PI * frequency * i as f32 / rate as f32).sin())
            .collect();
        Sound::from_samples(rate, 1, samples)
    };
    let (low, high) = (tone(440.0), tone(660.0));
    std::thread::sleep(Duration::from_millis(200));
    audio.play(
        &low,
        VoiceParams {
            gains: [1.0, 0.0],
            ..VoiceParams::default()
        },
    );
    audio.play(
        &high,
        VoiceParams {
            gains: [0.0, 1.0],
            ..VoiceParams::default()
        },
    );
    std::thread::sleep(Duration::from_millis(1300));
    drop(stream);
    drop(audio);

    let recorded = recorded.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let left: Vec<f32> = recorded.iter().step_by(channels).copied().collect();
    let right: Vec<f32> = recorded.iter().skip(1).step_by(channels).copied().collect();
    println!(
        "recorded {:.2} s at {rate} Hz, {channels} channels",
        left.len() as f32 / rate
    );
    // The loudest half second: the tones, wherever they landed.
    let window = (rate * 0.5) as usize;
    let loudest = |side: &[f32]| -> Vec<f32> {
        if side.len() <= window {
            return side.to_vec();
        }
        let start = (0..side.len() - window)
            .step_by(window / 10)
            .max_by(|a, b| {
                let energy = |s: usize| side[s..s + window].iter().map(|x| x * x).sum::<f32>();
                energy(*a).total_cmp(&energy(*b))
            })
            .unwrap_or(0);
        side[start..start + window].to_vec()
    };
    let (left, right) = (loudest(&left), loudest(&right));
    let report = |name: &str, side: &[f32]| {
        let rms = (side.iter().map(|x| x * x).sum::<f32>() / side.len().max(1) as f32).sqrt();
        let (p440, p660) = (power(side, 440.0, rate), power(side, 660.0, rate));
        let at = peak(side, 300, 900, rate);
        // A sine of amplitude a has a power of a * a / 4.
        let amplitude = 2.0 * p440.max(p660).sqrt();
        println!(
            "{name}: peak {at} Hz, amplitude {amplitude:.3} (played 0.200), 440 Hz {p440:.2e}, 660 Hz {p660:.2e}, rms {rms:.4}"
        );
        (rms, p440, p660, at)
    };
    let (l_rms, l440, l660, l_peak) = report("left ", &left);
    let (r_rms, r440, r660, r_peak) = report("right", &right);

    if l_rms < 0.01 || r_rms < 0.01 {
        return Err("the recording is silent: is the device muted or another one selected?".into());
    }
    if (l_peak - 440.0).abs() > 2.0 || (r_peak - 660.0).abs() > 2.0 {
        return Err(format!("wrong pitch: {l_peak} Hz left, {r_peak} Hz right"));
    }
    if l440 < 100.0 * l660 || r660 < 100.0 * r440 {
        return Err("the tones leak into the other side".into());
    }
    println!("ok: 440 Hz on the left, 660 Hz on the right, at the right pitch");
    Ok(())
}
