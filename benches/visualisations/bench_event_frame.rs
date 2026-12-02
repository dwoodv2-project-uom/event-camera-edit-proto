#[path = "../utils/lib.rs"]
mod utils;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use event_camera_editor_ui::app::render::VisualisationMode;
use std::{env, path::PathBuf, time::Duration};
use tokio::runtime::Builder;

/// Benchmarks event frame rendering at several timestamps from one recording.
/// Setup and checkpoint generation happen before Criterion starts timing.
fn bench_event_frame_with_playback(c: &mut Criterion) {
    let input = env::var_os("BENCH_FILE")
        .map(PathBuf::from)
        .expect("set BENCH_FILE to an AEDAT4 recording");

    let timestamp_samples = env::var_os("TIMESTAMP_SAMPLES")
        .map(|n| {
            n.into_string().unwrap_or_default().parse::<usize>().unwrap_or({
                eprintln!("TIMESTAMP_SAMPLES not set, defaulting to 10");
                10
            })
        }).unwrap_or({
            eprintln!("TIMESTAMP_SAMPLES not set, defaulting to 10");
            10
        });

    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("failed to create Tokio runtime");
    let (state, mut render_rx) = runtime.block_on(utils::setup_state(input));
    let (width, height) = runtime.block_on(utils::get_dimensions(&state));

    let (ts_start, ts_end) = runtime.block_on(async {
        let state = state.lock().await;
        let playback = state.playback_state.lock().await;
        let checkpoints = state.checkpoints.read().unwrap();
        println!("has {} checkpoints at timestamps {:?}", checkpoints.keys().len(), checkpoints.keys());
        (playback.start_timestamp, playback.end_timestamp)
    });

    assert!(ts_end > ts_start, "ts end and ts start are not valid");
    assert!(ts_start != ts_end, "file is zero length");

    let timestamps: Vec<u64> = vec![0; timestamp_samples];
    let step = (ts_end - ts_start) / timestamp_samples as u64;
    assert!(step > 0, "we do not have enough time range to generate {timestamp_samples} timestamps");

    // mid points between checkpoints
    let timestamps: Vec<u64> = timestamps.iter().enumerate().map(|(i, _)| ts_start + (step * i as u64 + step / 2) as u64).collect();

    // Ignore frames emitted while setup opens the recording.
    while render_rx.try_recv().is_ok() {}

    let mut group = c.benchmark_group("event_frame");

    for timestamp in timestamps.iter() {
        group.bench_with_input(
            BenchmarkId::from_parameter(timestamp),
            timestamp,
            |b, &timestamp| {
                b.iter_custom(|iters| {
                    let mut elapsed = Duration::ZERO;
                    for _ in 0..iters {
                        elapsed += runtime.block_on(utils::render_until_preview(
                            &state,
                            &mut render_rx,
                            VisualisationMode::EventFrame,
                            timestamp,
                            width,
                            height,
                            1,
                        ));
                    }
                    elapsed
                });
            },
        );
    }
    group.finish();
}

/// Benchmarks event frame rendering at several timestamps from one recording.
/// Setup and checkpoint generation happen before Criterion starts timing.
fn bench_event_frame_with_playback_without_checkpoints(c: &mut Criterion) {
    let input = env::var_os("BENCH_FILE")
        .map(PathBuf::from)
        .expect("set BENCH_FILE to an AEDAT4 recording");

    let timestamp_samples = env::var_os("TIMESTAMP_SAMPLES")
        .map(|n| {
            n.into_string().unwrap_or_default().parse::<usize>().unwrap_or({
                eprintln!("TIMESTAMP_SAMPLES not set, defaulting to 10");
                10
            })
        }).unwrap_or({
            eprintln!("TIMESTAMP_SAMPLES not set, defaulting to 10");
            10
        });

    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("failed to create Tokio runtime");

    let (state, mut render_rx) = runtime.block_on(utils::setup_state_without_checkpoints(input));
    let (width, height) = runtime.block_on(utils::get_dimensions(&state));

    let (ts_start, ts_end) = runtime.block_on(async {
        let state = state.lock().await;
        let playback = state.playback_state.lock().await;
        let checkpoints = state.checkpoints.read().unwrap();
        println!("has {} checkpoints at timestamps {:?}", checkpoints.keys().len(), checkpoints.keys());
        (playback.start_timestamp, playback.end_timestamp)
    });

    assert!(ts_end > ts_start, "ts end and ts start are not valid");
    assert!(ts_start != ts_end, "file is zero length");

    let timestamps: Vec<u64> = vec![0; timestamp_samples];
    let step = (ts_end - ts_start) / timestamp_samples as u64;
    assert!(step > 0, "we do not have enough time range to generate {timestamp_samples} timestamps");

    // mid points between checkpoints
    let timestamps: Vec<u64> = timestamps.iter().enumerate().map(|(i, _)| ts_start + (step * i as u64 + step / 2) as u64).collect();

    // Ignore frames emitted while setup opens the recording.
    while render_rx.try_recv().is_ok() {}

    let mut group = c.benchmark_group("event_frame_no_checkpoints");

    for timestamp in timestamps.iter() {
        group.bench_with_input(
            BenchmarkId::from_parameter(timestamp),
            timestamp,
            |b, &timestamp| {
                b.iter_custom(|iters| {
                    let mut elapsed = Duration::ZERO;
                    for _ in 0..iters {
                        elapsed += runtime.block_on(utils::render_until_preview(
                            &state,
                            &mut render_rx,
                            VisualisationMode::EventFrame,
                            timestamp,
                            width,
                            height,
                            1,
                        ));
                    }
                    elapsed
                });
            },
        );
    }
    group.finish();
}

criterion_group!(benches, bench_event_frame_with_playback, bench_event_frame_with_playback_without_checkpoints);
criterion_main!(benches);
