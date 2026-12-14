// Prevent console window in addition to Slint window in Windows release builds when, e.g., starting the app via file manager. Ignored on other platforms.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
pub mod renderer;

pub mod utils;

use chrono::DateTime;
use slint::{
    Image, ToSharedString,
    wgpu_30::{WGPUConfiguration, WGPUSettings, wgpu},
};
use tokio::{sync::Mutex};

#[cfg(target_arch = "wasm32")]
use tokio_util::compat::FuturesAsyncReadCompatExt;

// use web_fs::File for WASM builds, tokio::fs::File for desktop.
#[cfg(target_arch = "wasm32")]
use web_fs::File as File;

#[cfg(not(target_arch = "wasm32"))]
use tokio::fs::File as File;


use std::{future::Future, path::PathBuf, sync::Arc};

use utils::async_executor::{spawn_ui_future, on_ui, sleep};

pub mod visualisations;

pub mod app;
use app::state::AppState;

pub mod cache;

use io::{
    aedat4_decoder::{Aedat4, FileDataTable},
    codec::{DecoderFactory, VideoMetadata},
};

use crate::{
    app::{
        playback,
        render::{
            ImageUpdate, RenderTarget, Renderer, VisualisationMode,
        },
    },
    visualisations::time_surface::DecayMode,
};

use playback::{Playback, PlaybackEvent};

use renderer::Renderer as GPURenderer;

slint::include_modules!();

pub fn main() {
    // Bootstrap wgpu for GPU accelarated 2D/3D rendering

    let mut wgpu_settings = WGPUSettings::default();
    wgpu_settings.device_required_features = wgpu::Features::IMMEDIATES;
    wgpu_settings.device_required_limits.max_immediate_size = 16;

    slint::BackendSelector::new()
        .require_wgpu_30(WGPUConfiguration::Automatic(wgpu_settings))
        .select()
        .expect("Unable to create backend with WGPU based renderer");
    let (render_tx, mut render_rx) = tokio::sync::mpsc::channel::<ImageUpdate>(16);

    let editor_window = AppWindow::new().expect("failed to create app window");
    let state = AppState::new(render_tx);

    #[cfg(not(target_arch = "wasm32"))]
    let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("could not create Tokio runtime"),
    );


    #[cfg(not(target_arch = "wasm32"))]
    wire(&editor_window, state, runtime, render_rx);

    #[cfg(target_arch = "wasm32")]
    wire(&editor_window, state, render_rx);

    let editor_weak = editor_window.as_weak();
    let mut renderer = None;

    editor_window
        .window()
        // Setup rendering pipeline for test shader
        .set_rendering_notifier(move |state, graphics_api| match state {
            slint::RenderingState::RenderingSetup => {
                if let slint::GraphicsAPI::WGPU30 { device, queue, .. } = graphics_api {
                    renderer = Some(GPURenderer::new(device, queue));
                    // Set UI elements in debug menu
                    if let Some(editor_window) = editor_weak.upgrade() {
                        editor_window.set_render_backend("renderer-femtovg-wgpu".into());
                        editor_window.set_device(device.adapter_info().name.into());
                        editor_window.set_device_capabilities(device.features().to_shared_string());
                    }
                }
            }
            slint::RenderingState::BeforeRendering => {
                if let Some(renderer) = &mut renderer {
                    let texture = renderer.render();
                    if let Ok(image) = slint::Image::try_from(texture)
                        && let Some(editor_window) = editor_weak.upgrade()
                    {
                        editor_window.set_texture(image);
                    }
                }
            }
            slint::RenderingState::AfterRendering => {}
            slint::RenderingState::RenderingTeardown => {
                drop(renderer.take());
            }
            _ => {
                eprintln!("unknown rendering state");
            }
        })
        .expect("Failed to setup wgpu renderer");

    editor_window.window().request_redraw();

    editor_window.run().expect("window failed to init");
}

/// Wires all callbacks for the UI.
fn wire(
    ui: &AppWindow,
    state: Arc<Mutex<AppState>>,
    #[cfg(not(target_arch = "wasm32"))]
    runtime: Arc<tokio::runtime::Runtime>,
    mut render_rx: tokio::sync::mpsc::Receiver<ImageUpdate>,
) {
    let ui_weak = ui.as_weak();
    // File opening logic
    {
        let state_for_open_file = Arc::clone(&state);
        #[cfg(not(target_arch = "wasm32"))]
        let runtime_for_open_file = Arc::clone(&runtime);
        ui.on_open_file(move || {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            if ui.get_file_loading() {
                return;
            }
            ui.set_file_loading(true);
            ui.set_file_error("".into());

            let state = Arc::clone(&state_for_open_file);
            let ui_weak = ui.as_weak();
            #[cfg(not(target_arch = "wasm32"))]
            let runtime = Arc::clone(&runtime_for_open_file);
            let timeline_width = ui.get_timeline_width().max(1.0) as u32;
            let timeline_height = ui.get_timeline_height().max(1.0) as u32;

            spawn_ui_future!(runtime.as_ref(), async move {
                match pick_and_open_file(Arc::clone(&state)).await {
                    Ok(Some((path, metadata, file_data_table))) => {
                        let sensor = metadata
                            .as_ref()
                            .and_then(|metadata| {
                                metadata.output_modules.iter().find_map(|module| {
                                    module.output_info.source.as_deref()
                                })
                            })
                            .unwrap_or("Unknown")
                            .to_owned();
                        let events = file_data_table.total_events.to_string();
                        let duration = file_data_table.ts_end - file_data_table.ts_start;
                        let timestamp = file_data_table.ts_start;
                        let iso_formatted = DateTime::from_timestamp_micros(timestamp)
                            .unwrap()
                            .to_rfc3339();

                        on_ui(ui_weak, move |ui| {
                            ui.set_file_loading(false);
                            ui.set_filename(path.into());
                            ui.set_sensor(sensor.into());
                            ui.set_events(events.into());
                            ui.set_duration(format!("{} s", duration as f64 * 1e-6).into());
                            ui.set_current_timestamp(timestamp as i32);
                            ui.set_current_timestamp_formatted((&iso_formatted).into());
                            ui.set_offset_s(0.0);
                        });

                        let app_state = state.lock().await;
                        let visualisation_state = Arc::clone(&app_state.visualisation_state);
                        let visualisation_state = visualisation_state.lock().await;
                        visualisation_state
                            .render(
                                VisualisationMode::Timeline,
                                0,
                                timeline_width,
                                timeline_height,
                                &app_state,
                            )
                            .await;
                    }
                    Ok(None) => on_ui(ui_weak, |ui| ui.set_file_loading(false)),
                    Err(error) => on_ui(ui_weak, move |ui| {
                        ui.set_file_loading(false);
                        ui.set_file_error(error.into());
                    }),
                }
            });
        });
    }
    // Skip forward event
    {
        let state = Arc::clone(&state);
        #[cfg(not(target_arch = "wasm32"))]
        let runtime = Arc::clone(&runtime);
        let ui_weak = ui.as_weak();
        ui.on_skip_forward(move || {
            let state = Arc::clone(&state);
            let ui_weak = ui_weak.clone();
            spawn_ui_future!(runtime.as_ref(), async move {
                let mut app_state = state.lock().await;
                app_state
                    .handle_playback_event(PlaybackEvent::SkipForwardEvent)
                    .await;
                let new_ts = app_state.playback_state.lock().await.current_timestamp;
                let start_ts = app_state.playback_state.lock().await.start_timestamp;
                let offset = new_ts - start_ts as u64;
                update_timestamp(ui_weak, new_ts, offset);
            });
        });
    }
    // Skip backward event
    {
        let state_for_skip_backward = Arc::clone(&state);
        #[cfg(not(target_arch = "wasm32"))]
        let runtime = Arc::clone(&runtime);
        let ui_weak = ui.as_weak();
        ui.on_skip_backward(move || {
            let state = Arc::clone(&state_for_skip_backward);
            let ui_weak = ui_weak.clone();
            spawn_ui_future!(runtime.as_ref(), async move {
                let mut app_state = state.lock().await;
                app_state
                    .handle_playback_event(PlaybackEvent::SkipBackwardEvent)
                    .await;
                let new_ts = app_state.playback_state.lock().await.current_timestamp;
                let start_ts = app_state.playback_state.lock().await.start_timestamp;
                let offset = new_ts - start_ts as u64;
                update_timestamp(ui_weak, new_ts, offset);
            });
        });
    }
    // Pause/play event
    {
        let state = Arc::clone(&state);
        #[cfg(not(target_arch = "wasm32"))]
        let runtime = Arc::clone(&runtime);
        ui.on_pause_play(move |is_paused| {
            let state = Arc::clone(&state);
            spawn_ui_future!(runtime.as_ref(), async move {
                let mut app_state = state.lock().await;
                if is_paused {
                    app_state
                        .handle_playback_event(PlaybackEvent::PressPauseEvent)
                        .await;
                } else {
                    app_state
                        .handle_playback_event(PlaybackEvent::PressPlayEvent)
                        .await;
                }
            });
        });
    }
    // Skip to start/end event
    {
        let state = Arc::clone(&state);
        #[cfg(not(target_arch = "wasm32"))]
        let runtime = Arc::clone(&runtime);
        let ui_weak = ui.as_weak();
        ui.on_skip_start_end(move |is_start| {
            let state = Arc::clone(&state);
            #[cfg(not(target_arch = "wasm32"))]
            let runtime = Arc::clone(&runtime);
            let ui_weak = ui_weak.clone();
            spawn_ui_future!(runtime.as_ref(), async move {
                let mut app_state = state.lock().await;
                let start_ts = app_state.playback_state.lock().await.start_timestamp;
                let end_ts = app_state.playback_state.lock().await.end_timestamp;

                if is_start {
                    app_state
                        .handle_playback_event(PlaybackEvent::SeekEvent {
                            timestamp: start_ts,
                        })
                        .await;
                } else {
                    app_state
                        .handle_playback_event(PlaybackEvent::SeekEvent { timestamp: end_ts })
                        .await;
                }
                let new_ts = if is_start { start_ts } else { end_ts };
                let offset = new_ts - start_ts;
                update_timestamp(ui_weak, new_ts, offset);
            });
        });
    }
    {}
    // Tick event which advances playback every 1/FPS * playback speed secondss
    {
        // Run two threads in paralell, one which ticks and one which updates the UI.
        let (timestamp_tx, mut timestamp_rx) = tokio::sync::watch::channel((0u64, 0u64));

        // Forward timestamps to the Slint event loop
        let ui_weak = ui.as_weak();
        let state = Arc::clone(&state);

        spawn_ui_future!(runtime.as_ref(), async move {
            while timestamp_rx.changed().await.is_ok() {
                let (new_ts, offset) = *timestamp_rx.borrow_and_update();
                let ui_weak = ui_weak.clone();
                update_timestamp(ui_weak, new_ts, offset);
            }
        });

        // Start tick thread, this idles when the playback state is not Play
        spawn_ui_future!(runtime.as_ref(), async move {
            let state = Arc::clone(&state);
            Playback::tick(state.clone(), timestamp_tx.clone()).await;
        });
    }
    // Update decay mode for time surface
    {
        let state = Arc::clone(&state);
        #[cfg(not(target_arch = "wasm32"))]
        let runtime = Arc::clone(&runtime);
        ui.on_decay_mode_changed(move |new_decay_mode| {
            println!("slint callback for decay mode change: {}", new_decay_mode);
            let state = Arc::clone(&state);
            #[cfg(not(target_arch = "wasm32"))]
            let runtime = Arc::clone(&runtime);
            spawn_ui_future!(runtime.as_ref(), async move {
                let visualisation = {
                    let app_state = state.lock().await;
                    Arc::clone(&app_state.visualisation_state)
                };
                match new_decay_mode.as_str() {
                    "Linear" => {
                        visualisation
                            .lock()
                            .await
                            .set_time_surface_decay_mode(DecayMode::Linear);
                    }
                    "Exponential" => {
                        visualisation
                            .lock()
                            .await
                            .set_time_surface_decay_mode(DecayMode::Exponential);
                    }
                    _ => {
                        eprintln!("unknown decay mode: {}", new_decay_mode);
                    }
                }
            });
        });
    }
    // Update decay constant for time surface
    {
        let state = Arc::clone(&state);
        #[cfg(not(target_arch = "wasm32"))]
        let runtime = Arc::clone(&runtime);
        ui.on_decay_constant_changed(move |decay_ms| {
            println!("slint callback for decay constant: {}", decay_ms);
            let state = Arc::clone(&state);
            #[cfg(not(target_arch = "wasm32"))]
            let runtime = Arc::clone(&runtime);
            spawn_ui_future!(runtime.as_ref(), async move {
                let visualisation = {
                    let app_state = state.lock().await;
                    Arc::clone(&app_state.visualisation_state)
                };
                visualisation
                    .lock()
                    .await
                    .set_time_surface_decay_constant(decay_ms as f64 * 1e3);
            });
        });
    }
   // Thread which handles timeline resizing, calling the timeline render backend to redraw the timeline.
    {
        let state = Arc::clone(&state);
        let (size_tx, mut size_rx) = tokio::sync::watch::channel((0u32, 0u32));

        ui.on_timeline_resized(move |width, height| {
            let _ = size_tx.send((width.round() as u32, height.round() as u32));
        });

        spawn_ui_future!(runtime.as_ref(), async move {
            while size_rx.changed().await.is_ok() {
                sleep(std::time::Duration::from_millis(50)).await; // debounce resizes to prevent rapid rendering
                let (width, height) = *size_rx.borrow_and_update();
                if width < 50 || height < 50 {
                    continue;
                }
                let app_state = state.lock().await;
                if app_state.file_state.is_none() {
                    continue;
                }
                let visualisation = Arc::clone(&app_state.visualisation_state);
                visualisation
                    .lock()
                    .await
                    .render(VisualisationMode::Timeline, 0, width, height, &app_state)
                    .await;
            }
        });
    }
    // Consumer for render queue which updates the UI
    // TODO: throttle this a bit so that rendering does not need to occur instantly.
    {
        let ui_weak = ui.as_weak();
        spawn_ui_future!(runtime.as_ref(), async move {

            #[cfg(not(target_arch = "wasm32"))]
            let mut last_update = std::time::Instant::now();

            while let Some(image_update) = render_rx.recv().await {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let elapsed = last_update.elapsed();
                    println!(
                        "time between renders: {:?}, fps: {}",
                        elapsed,
                        1.0 / elapsed.as_secs_f64()
                    );
                    last_update = std::time::Instant::now();
                }

                match image_update.target {
                    RenderTarget::PreviewWindow(0) => {
                        let ui_weak = ui_weak.clone();
                        slint::invoke_from_event_loop(move || {
                            if let Some(ui) = ui_weak.upgrade() {
                                let texture = image_update.texture.unwrap();
                                ui.set_preview_texture(slint::Image::from_rgb8(texture));
                            }
                        });
                    }
                    RenderTarget::PreviewWindow(1) => {
                        let ui_weak = ui_weak.clone();
                        slint::invoke_from_event_loop(move || {
                            if let Some(ui) = ui_weak.upgrade() {
                                let texture = image_update.texture.unwrap();
                                ui.set_preview_texture_1(slint::Image::from_rgb8(texture));
                            }
                        });
                    }
                    RenderTarget::PreviewWindow(index) => {
                        eprintln!("no preview window configured for render target {index}");
                    }
                    RenderTarget::Timeline => {
                        let ui_weak = ui_weak.clone();
                        slint::invoke_from_event_loop(move || {
                            if let Some(ui) = ui_weak.upgrade() {
                                println!("rendering timeline");
                                let svg = image_update.svg.unwrap();
                                let image =
                                    slint::Image::load_from_svg_data(svg.as_bytes()).unwrap();
                                ui.set_timeline_svg(image);
                            }
                        });
                    }
                };
            }
        });
    }
}

async fn pick_and_open_file(
    state: Arc<Mutex<AppState>>,
) -> Result<Option<(String, Option<VideoMetadata>, FileDataTable)>, String> {
    let Some(fh) = rfd::AsyncFileDialog::new()
        .add_filter(".aedat4", &["aedat4"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };

    #[cfg(not(target_arch = "wasm32"))]
    let file_path = fh.path().clone().to_string_lossy().into_owned();

    #[cfg(not(target_arch = "wasm32"))]
    let source = Box::new(File::open(file_path.clone()).await.map_err(|_e| "err")?);

    #[cfg(target_arch = "wasm32")]
    let file_path = fh.file_name();

    #[cfg(target_arch = "wasm32")]
    let file_path = fh.file_name();

    // TODO: DO NOT LOAD ENTIRE FILE INTO MEMORY IN WASM BUILDS.
    // FIND OUT HOW TO READ FILE CHUNKS IN WASM BUILDS.
    // WE NEED TO MAKE A CUSTOM READER WHICH IMPLEMENTS AsyncRead AND AsyncSeek.
    #[cfg(target_arch = "wasm32")]
    let source: io::codec::ByteSource = {
        let bytes = fh.read().await;
        Box::new(futures::io::Cursor::new(bytes).compat())
    };

    let decoder = Aedat4.open(source).await.map_err(|_err| format!("could not create decoder"))?;

    let metadata = decoder.metadata.clone();

    let file_data_table = decoder.file_data_table.clone();

    state.lock().await.set_file_state(*decoder).await;

    Ok(Some((file_path.clone(), metadata, file_data_table)))
}

fn update_timestamp(ui_weak: slint::Weak<AppWindow>, timestamp: u64, offset: u64) {
    slint::invoke_from_event_loop(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let iso_formatted = DateTime::from_timestamp_micros(timestamp as i64)
                .unwrap()
                .to_rfc3339();

            ui.set_current_timestamp(timestamp as i32);
            ui.set_current_timestamp_formatted((&iso_formatted).into());
            ui.set_offset_s(offset as f32 / 1e6);
        }
    });
}
