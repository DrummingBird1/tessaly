use ash::vk;

/// Errors returned by the Vulkan backend.
#[derive(Debug, thiserror::Error)]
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
}

/// Result type of the Vulkan backend.
pub type Result<T, E = Error> = std::result::Result<T, E>;
