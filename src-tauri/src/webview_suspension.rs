use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use tauri::{async_runtime, WebviewWindow};
use webview2_com::{
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2Controller, ICoreWebView2_19, ICoreWebView2_3,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    },
    TrySuspendCompletedHandler,
};
use windows::core::{Interface, BOOL};

const HIDDEN_GRACE: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct WebviewSuspension {
    pending: Mutex<Option<PendingSuspend>>,
    visible_low: Arc<AtomicBool>,
}

struct PendingSuspend {
    cancelled: Arc<AtomicBool>,
    task: async_runtime::JoinHandle<()>,
}

impl WebviewSuspension {
    pub fn set_visible_pause(&self, window: &WebviewWindow, low: bool) {
        if self.visible_low.load(Ordering::Acquire) == low {
            return;
        }
        let visible_low = Arc::clone(&self.visible_low);
        if let Err(error) = window.with_webview(move |view| {
            let controller = view.controller();
            let result = if low {
                lower_visible_memory(&controller, &visible_low)
            } else {
                restore_normal_memory(&controller, &visible_low)
            };
            if let Err(error) = result {
                eprintln!("failed to change the paused WebView2 memory target: {error}");
            }
        }) {
            eprintln!("failed to access the paused WebView2: {error}");
        }
    }

    pub fn after_hide(&self, window: &WebviewWindow) {
        let mut pending = self.pending.lock().unwrap();
        if pending.is_some() {
            return;
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        let guard = Arc::clone(&cancelled);
        let visible_low = Arc::clone(&self.visible_low);
        let window = window.clone();
        let task = async_runtime::spawn(async move {
            tokio::time::sleep(HIDDEN_GRACE).await;
            if let Err(error) = window.with_webview(move |webview| {
                if !guard.load(Ordering::Acquire) {
                    let controller = webview.controller();
                    // TrySuspend manages its own memory target. Leave the visible policy first.
                    let result = restore_normal_memory(&controller, &visible_low)
                        .and_then(|()| suspend(&controller));
                    if let Err(error) = result {
                        eprintln!("failed to suspend hidden WebView2: {error}");
                    }
                }
            }) {
                eprintln!("failed to access hidden WebView2: {error}");
            }
        });
        *pending = Some(PendingSuspend { cancelled, task });
    }

    pub fn resume(&self, window: &WebviewWindow) {
        let Some(pending) = self.pending.lock().unwrap().take() else {
            return;
        };
        // The timer may already have queued a callback on the UI thread.
        pending.cancelled.store(true, Ordering::Release);
        pending.task.abort();
        let visible_low = Arc::clone(&self.visible_low);
        if let Err(error) = window.with_webview(move |webview| {
            let controller = webview.controller();
            unsafe {
                if let Ok(core) = controller
                    .CoreWebView2()
                    .and_then(|core| core.cast::<ICoreWebView2_3>())
                {
                    let _ = core.Resume();
                }
                if let Err(error) = controller.SetIsVisible(true) {
                    eprintln!("failed to restore WebView2 visibility: {error}");
                }
            }
            if let Err(error) = restore_normal_memory(&controller, &visible_low) {
                eprintln!("failed to restore the WebView2 memory target: {error}");
            }
        }) {
            eprintln!("failed to access WebView2 for resume: {error}");
        }
    }
}

fn lower_visible_memory(
    controller: &ICoreWebView2Controller,
    visible_low: &AtomicBool,
) -> windows::core::Result<()> {
    unsafe {
        let core = controller.CoreWebView2()?;
        let Ok(memory) = core.cast::<ICoreWebView2_19>() else {
            return Ok(());
        };
        let mut visible = BOOL::default();
        let mut suspended = BOOL::default();
        controller.IsVisible(&mut visible)?;
        core.cast::<ICoreWebView2_3>()?.IsSuspended(&mut suspended)?;
        if visible.as_bool() && !suspended.as_bool() {
            memory.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW)?;
            visible_low.store(true, Ordering::Release);
        }
    }
    Ok(())
}

fn restore_normal_memory(
    controller: &ICoreWebView2Controller,
    visible_low: &AtomicBool,
) -> windows::core::Result<()> {
    if visible_low.load(Ordering::Acquire) {
        unsafe {
            controller
                .CoreWebView2()?
                .cast::<ICoreWebView2_19>()?
                .SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL)?;
        }
        visible_low.store(false, Ordering::Release);
    }
    Ok(())
}

fn suspend(controller: &ICoreWebView2Controller) -> windows::core::Result<()> {
    unsafe {
        let core = controller.CoreWebView2()?.cast::<ICoreWebView2_3>()?;
        // Hiding the Tauri window does not change WebView2's controller visibility.
        controller.SetIsVisible(false)?;
        let completed = TrySuspendCompletedHandler::create(Box::new(|result, suspended| {
            if let Err(error) = result {
                eprintln!("failed to suspend hidden WebView2: {error}");
            } else if !suspended {
                eprintln!("WebView2 did not accept suspension");
            }
            Ok(())
        }));
        core.TrySuspend(&completed)
    }
}
