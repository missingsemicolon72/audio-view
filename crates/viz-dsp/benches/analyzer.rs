//! Cost of the analysis hot path (§14): one hop of 512 samples through the STFT.
//! At the default 94 frames per second, CPU share of one core = time per hop x 94.
//!
//!   cargo bench -p viz-dsp

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use viz_dsp::{Analyzer, DspConfig};

fn one_hop(c: &mut Criterion) {
    let config = DspConfig::default();
    let hop = config.hop_size;
    let sample_rate = config.sample_rate_hz;
    let mut analyzer = Analyzer::new(config).expect("default config is valid");
    let signal: Vec<f32> = (0..hop * 64)
        .map(|i| 0.3 * (std::f32::consts::TAU * 440.0 * i as f32 / sample_rate).sin())
        .collect();
    // Fill the window first, so every measured call produces exactly one frame.
    analyzer.push(&signal, |a| {
        black_box(a);
    });
    let mut offset = 0;
    c.bench_function("analyzer push one hop (512 samples, 1 frame)", |b| {
        b.iter(|| {
            let block = &signal[offset..offset + hop];
            offset = (offset + hop) % (signal.len() - hop);
            analyzer.push(black_box(block), |a| {
                black_box(a);
            });
        });
    });
}

criterion_group!(benches, one_hop);
criterion_main!(benches);
