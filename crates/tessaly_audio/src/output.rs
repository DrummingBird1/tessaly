//! The audio thread's side: commands in, mixed samples out, finished
//! voices back.

use std::sync::mpsc;
use std::thread::JoinHandle;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::mixer::{Mixer, VoiceId, VoiceParams};
use crate::sound::Sound;

/// A request to the mixer.
pub(crate) enum Command {
    Play(VoiceId, Sound, VoiceParams),
    Set(VoiceId, [f32; 2], f32),
    Stop(VoiceId),
}

/// The mixer with its ends of the two rings. Runs on the audio thread, or
/// on the game thread without a device.
pub(crate) struct Backend {
    mixer: Mixer,
    commands: Consumer<Command>,
    finished: Producer<(VoiceId, Sound)>,
}

/// The game thread's ends of the rings.
pub(crate) struct Frontend {
    pub commands: Producer<Command>,
    pub finished: Consumer<(VoiceId, Sound)>,
}

/// Commands that fit between two audio buffers.
const COMMAND_CAPACITY: usize = 1024;

pub(crate) fn channel(sample_rate: u32, max_voices: usize) -> (Frontend, Backend) {
    let (commands_in, commands_out) = RingBuffer::new(COMMAND_CAPACITY);
    // Room for every voice and every rejected play, so it never overflows
    // while the game collects it each frame.
    let (finished_in, finished_out) = RingBuffer::new(max_voices + COMMAND_CAPACITY);
    (
        Frontend {
            commands: commands_in,
            finished: finished_out,
        },
        Backend {
            mixer: Mixer::new(sample_rate, max_voices),
            commands: commands_out,
            finished: finished_in,
        },
    )
}

impl Backend {
    /// Applies the waiting commands and mixes `out`, interleaved stereo.
    pub fn process(&mut self, out: &mut [f32]) {
        while let Ok(command) = self.commands.pop() {
            match command {
                Command::Play(id, sound, params) => {
                    if let Err(sound) = self.mixer.play(id, sound, params) {
                        // No free voice: report it finished at once.
                        let _ = self.finished.push((id, sound));
                    }
                }
                Command::Set(id, gains, pitch) => self.mixer.set(id, gains, pitch),
                Command::Stop(id) => self.mixer.stop(id),
            }
        }
        self.mixer.render(out);
        for done in self.mixer.drain_finished() {
            // The ring has room for every voice; see `channel`.
            let _ = self.finished.push(done);
        }
    }
}

/// The thread that owns the output stream, which cannot move between
/// threads on every platform. Dropping this stops it.
pub(crate) struct Device {
    stop: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Device {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Frames mixed at a time on the audio thread.
const CHUNK_FRAMES: usize = 1024;

/// Opens the default output device. Returns its sample rate and a function
/// that starts playing a backend made for that rate.
pub(crate) fn open(max_voices: usize) -> Result<(Frontend, Device, u32), String> {
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(Frontend, u32), String>>();
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    let thread = std::thread::Builder::new()
        .name("tessaly-audio".to_owned())
        .spawn(move || {
            let stream = match start_stream(max_voices) {
                Ok((stream, frontend, rate)) => {
                    let _ = ready_tx.send(Ok((frontend, rate)));
                    stream
                }
                Err(err) => {
                    let _ = ready_tx.send(Err(err));
                    return;
                }
            };
            // Blocks until the `Device` is dropped.
            let _ = stop_rx.recv();
            drop(stream);
        })
        .map_err(|e| format!("cannot start the audio thread: {e}"))?;
    let device = Device {
        stop: Some(stop_tx),
        thread: Some(thread),
    };
    match ready_rx.recv() {
        Ok(Ok((frontend, rate))) => Ok((frontend, device, rate)),
        Ok(Err(err)) => Err(err),
        Err(_) => Err("the audio thread stopped".to_owned()),
    }
}

fn start_stream(max_voices: usize) -> Result<(cpal::Stream, Frontend, u32), String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or("no audio output device")?;
    let supported = device
        .default_output_config()
        .map_err(|e| format!("no output configuration: {e}"))?;
    let config: cpal::StreamConfig = supported.config();
    let channels = usize::from(config.channels);
    let rate = config.sample_rate;
    let (frontend, mut backend) = channel(rate, max_voices);
    let mut scratch = vec![0.0_f32; CHUNK_FRAMES * 2];
    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                for block in data.chunks_mut(CHUNK_FRAMES * channels) {
                    let frames = block.len() / channels;
                    let stereo = &mut scratch[..frames * 2];
                    backend.process(stereo);
                    for (frame, mixed) in block
                        .chunks_exact_mut(channels)
                        .zip(stereo.as_chunks::<2>().0)
                    {
                        match frame {
                            [mono] => *mono = (mixed[0] + mixed[1]) * 0.5,
                            [left, right, rest @ ..] => {
                                *left = mixed[0];
                                *right = mixed[1];
                                rest.fill(0.0);
                            }
                            [] => {}
                        }
                    }
                }
            },
            |err| log::error!("audio output: {err}"),
            None,
        )
        .map_err(|e| format!("cannot open the audio stream: {e}"))?;
    stream
        .play()
        .map_err(|e| format!("cannot start the audio stream: {e}"))?;
    Ok((stream, frontend, rate))
}
