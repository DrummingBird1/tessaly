//! The Direct3D 12 debug layer and its messages.

use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Graphics::Direct3D12::*;

static DEBUG_ERRORS: AtomicU32 = AtomicU32::new(0);

/// Number of errors the Direct3D 12 debug layer reported in this process.
///
/// Examples and tests use this to fail when the engine misuses Direct3D 12,
/// as they use `validation_error_count` with Vulkan.
pub fn debug_error_count() -> u32 {
    DEBUG_ERRORS.load(Ordering::Relaxed)
}

/// Turns the debug layer on, if it is installed (the Windows optional
/// feature "Graphics Tools"). Must run before the device is created.
pub(crate) fn enable_debug_layer() -> bool {
    let mut debug: Option<ID3D12Debug> = None;
    // SAFETY: `debug` is a valid out pointer for the interface.
    match unsafe { D3D12GetDebugInterface(&mut debug) } {
        Ok(()) => {
            if let Some(debug) = debug {
                // SAFETY: Enabling the debug layer before creating a device
                // is its documented use.
                unsafe { debug.EnableDebugLayer() };
                return true;
            }
            false
        }
        Err(err) => {
            log::warn!("the Direct3D 12 debug layer is not installed: {err}");
            false
        }
    }
}

/// Hides the warnings about clears whose values differ from the ones given
/// when the texture was created: the RHI does not know clear values then.
pub(crate) fn filter_messages(queue: &ID3D12InfoQueue) {
    let mut ids = [
        D3D12_MESSAGE_ID_CLEARRENDERTARGETVIEW_MISMATCHINGCLEARVALUE,
        D3D12_MESSAGE_ID_CLEARDEPTHSTENCILVIEW_MISMATCHINGCLEARVALUE,
    ];
    let filter = D3D12_INFO_QUEUE_FILTER {
        DenyList: D3D12_INFO_QUEUE_FILTER_DESC {
            NumIDs: ids.len() as u32,
            pIDList: ids.as_mut_ptr(),
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: The filter and its ID list live until the call returns; the
    // queue copies them.
    if let Err(err) = unsafe { queue.PushStorageFilter(&filter) } {
        log::warn!("could not filter Direct3D 12 debug messages: {err}");
    }
}

/// Logs and counts the messages the debug layer stored since the last call,
/// then clears them.
pub(crate) fn drain_messages(queue: &ID3D12InfoQueue) {
    // SAFETY: The info queue belongs to a live device; message buffers are
    // sized from the length the queue reports.
    unsafe {
        let count = queue.GetNumStoredMessages();
        for i in 0..count {
            let mut length = 0usize;
            if queue.GetMessage(i, None, &mut length).is_err() || length == 0 {
                continue;
            }
            // u64 storage keeps the message struct aligned.
            let mut storage = vec![0u64; length.div_ceil(8)];
            let message = storage.as_mut_ptr().cast::<D3D12_MESSAGE>();
            if queue.GetMessage(i, Some(message), &mut length).is_err() {
                continue;
            }
            let message = &*message;
            let text = if message.pDescription.is_null() {
                String::new()
            } else {
                std::ffi::CStr::from_ptr(message.pDescription.cast())
                    .to_string_lossy()
                    .into_owned()
            };
            match message.Severity {
                D3D12_MESSAGE_SEVERITY_CORRUPTION | D3D12_MESSAGE_SEVERITY_ERROR => {
                    DEBUG_ERRORS.fetch_add(1, Ordering::Relaxed);
                    log::error!("[d3d12] {text}");
                }
                D3D12_MESSAGE_SEVERITY_WARNING => log::warn!("[d3d12] {text}"),
                _ => log::debug!("[d3d12] {text}"),
            }
        }
        queue.ClearStoredMessages();
    }
}
