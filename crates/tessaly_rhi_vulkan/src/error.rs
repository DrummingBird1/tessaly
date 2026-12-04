use ash::vk;

/// Errors returned by the Vulkan backend.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The Vulkan loader library could not be found or loaded.
    #[error("failed to load the Vulkan loader: {0}")]
    Loading(#[from] ash::LoadingError),
    /// A Vulkan call returned an error code.
    #[error("Vulkan call failed: {0}")]
    Vulkan(#[from] vk::Result),
    /// The window did not provide a usable display or window handle.
    #[error("window handle unavailable: {0}")]
    WindowHandle(#[from] raw_window_handle::HandleError),
    /// No GPU met the engine's minimum requirements.
    #[error("no suitable GPU: {0}")]
    NoSuitableDevice(String),
    /// A window operation was requested on a context without a window.
    #[error("the context has no window surface")]
    Headless,
    /// GPU memory could not be allocated.
    #[error("GPU memory allocation failed: {0}")]
    Allocation(#[from] gpu_allocator::AllocationError),
}

impl From<Error> for tessaly_rhi::Error {
    fn from(err: Error) -> Self {
        match err {
            Error::Vulkan(vk::Result::ERROR_DEVICE_LOST) => Self::DeviceLost,
            Error::Vulkan(
                vk::Result::ERROR_OUT_OF_DEVICE_MEMORY | vk::Result::ERROR_OUT_OF_HOST_MEMORY,
            ) => Self::OutOfMemory(err.to_string()),
            Error::Allocation(_) => Self::OutOfMemory(err.to_string()),
            other => Self::Backend(other.to_string()),
        }
    }
}

/// Result type of the Vulkan backend.
pub type Result<T, E = Error> = std::result::Result<T, E>;
