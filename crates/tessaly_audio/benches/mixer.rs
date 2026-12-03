//! How long mixing takes: 64 voices into one 1024-frame buffer.

use criterion::{Criterion, criterion_group, criterion_main};
use tessaly_audio::{Mixer, Sound, VoiceId, VoiceParams};

fn mix(c: &mut Criterion) {
    let samples: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.05).sin()).collect();
    let sound = Sound::from_samples(44_100, 1, samples);
    let mut mixer = Mixer::new(48_000, 64);
    for i in 0..64 {
        let params = VoiceParams {
            pitch: 0.5 + i as f32 / 64.0,
            looping: true,
            ..VoiceParams::default()
        };
        mixer.play(VoiceId(i), sound.clone(), params).unwrap();
    }
    let mut out = vec![0.0; 2 * 1024];
    c.bench_function("mix 64 voices, 1024 frames", |b| {
        b.iter(|| mixer.render(std::hint::black_box(&mut out)));
    });
}

criterion_group!(benches, mix);
criterion_main!(benches);
