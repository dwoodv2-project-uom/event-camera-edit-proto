/// Contains methdods which handles async stuff, e.g. futures, sleeps, threead spawning
/// tokio on native, slint's native methods on WASM.

use slint::ComponentHandle;

/// Spawns a future on the UI thread.
/// This is a macro as we can exclude arguments if we are running in WASM, i.e. if we pass runtime into the function in WASM, it will be compiled out.
macro_rules! spawn_ui_future {
    ($runtime:expr, $future:expr) => {{
        #[cfg(not(target_arch = "wasm32"))]
        {
            drop($runtime.spawn($future));
        }

        #[cfg(target_arch = "wasm32")]
        {
            slint::spawn_local($future)
                .expect("failed to spawn Slint local task");
        }
    }};
}

pub(crate) use spawn_ui_future; // ? why can we use pub for macros this annoying !!!!!!!!!!!!


#[cfg(not(target_arch = "wasm32"))]
pub fn on_ui<T, F>(ui_weak: slint::Weak<T>, callback: F)
where
    T: ComponentHandle + 'static,
    F: FnOnce(T) + Send + 'static,
{
    let _ = ui_weak.upgrade_in_event_loop(callback);
}

#[cfg(target_arch = "wasm32")]
pub fn on_ui<T, F>(ui_weak: slint::Weak<T>, callback: F)
where
    T: ComponentHandle + 'static,
    F: FnOnce(T) + 'static,
{
    if let Some(ui) = ui_weak.upgrade() {
        callback(ui);
    }
}

// Do not use tokio sleep for WASM builds.
#[cfg(not(target_arch = "wasm32"))]
pub async fn sleep(duration: std::time::Duration) {
    tokio::time::sleep(duration).await;
}

#[cfg(target_arch = "wasm32")]
pub async fn sleep(duration: std::time::Duration) {
    let (tx, rx) = tokio::sync::oneshot::channel();

    slint::Timer::single_shot(duration, move || {
        let _ = tx.send(());
    });

    let _ = rx.await;
}
