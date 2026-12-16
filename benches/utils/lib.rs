use std::{hint::black_box, path::PathBuf};
use std::sync::Arc;

use event_camera_editor_ui::{
    AppState,
    app::render::{ImageUpdate, RenderTarget, Renderer, VisualisationMode},
};
use io::aedat4_decoder::Aedat4;
use io::codec::DecoderFactory;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

/// Setup app state for benchmarking the app's performance
pub async fn setup_state(file: PathBuf) -> (Arc<Mutex<AppState>>, tokio::sync::mpsc::Receiver<ImageUpdate>) {
    let (render_tx, render_rx) = tokio::sync::mpsc::channel::<ImageUpdate>(16);
    let state = AppState::new(render_tx);
    let file = tokio::fs::File::open(&file)
        .await
        .map_err(|err| format!("could not open file: {} - {err}", file.display())).unwrap();

    let decoder = Aedat4
        .open(file)
        .await
        .map_err(|_err| "could not decode file".to_string()).unwrap();

    state.lock().await.set_file_state(*decoder).await;

    (state, render_rx)
}

/// Setup app state for benchmarking the app's performance
pub async fn setup_state_without_checkpoints(file: PathBuf) -> (Arc<Mutex<AppState>>, tokio::sync::mpsc::Receiver<ImageUpdate>) {
    let (render_tx, render_rx) = tokio::sync::mpsc::channel::<ImageUpdate>(16);
    let state = AppState::new(render_tx);
    let file = tokio::fs::File::open(&file)
        .await
        .map_err(|err| format!("could not open file: {} - {err}", file.display())).unwrap();

    let decoder = Aedat4
        .open(file)
        .await
        .map_err(|_err| "could not decode file".to_string()).unwrap();

    state.lock().await.set_file_state_without_checkpoints(*decoder).await;

    (state, render_rx)
}

pub async fn get_dimensions(state: &Arc<Mutex<AppState>>) -> (u32, u32) {
    let state = state.lock().await;
    let decoder = state.get_decoder().await.expect("no decoder available");
    let decoder = decoder.lock().await;
    let output_info = &decoder.metadata.as_ref().expect("no decoder metadata")
        .output_modules[0]
        .output_info;

    (
        output_info.size_x.unwrap_or(0),
        output_info.size_y.unwrap_or(0),
    )
}

/// Renders the visualisation until the preview window is updated with the desired visualisation.
pub async fn render_until_preview(
    state: &Arc<Mutex<AppState>>,
    render_rx: &mut tokio::sync::mpsc::Receiver<ImageUpdate>,
    mode: VisualisationMode,
    timestamp: u64,
    width: u32,
    height: u32,
    target_index: u32,
) -> Duration {
    let started;
    {
        let state = state.lock().await;
        let visualisation = state.visualisation_state.lock().await;

        started = Instant::now();
        black_box(visualisation.render(mode, timestamp, width, height, &state)).await; // do not let the compiler pre-emptively optimise render fn
    }

    loop {
        let update = render_rx.recv().await.expect("render channel closed");
        // should match first time unless anything is queued for some reason
        if matches!(
            &update.target,
            RenderTarget::PreviewWindow(index) if *index == target_index
        ) {
            return started.elapsed();
        }
    }
}
