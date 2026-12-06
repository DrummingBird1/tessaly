//! One error type for the whole engine.

/// An error from any part of the engine.
///
/// Every crate's own `Error` converts into it, so a game that does not need
/// to tell them apart can use `?` on all of them in one function.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// From [`assets`](crate::assets).
    Assets(crate::assets::Error),
    /// From [`audio`](crate::audio).
    Audio(crate::audio::Error),
    /// From [`core`](crate::core).
    Core(crate::core::Error),
    /// From [`ecs`](crate::ecs).
    Ecs(crate::ecs::Error),
    /// From [`physics`](crate::physics).
    Physics(crate::physics::Error),
    /// From [`platform`](crate::platform).
    Platform(crate::platform::Error),
    /// From [`rhi`](crate::rhi) and the GPU backends.
    Rhi(crate::rhi::Error),
    /// From `script`, with the `script` feature.
    #[cfg(feature = "script")]
    Script(crate::script::Error),
    /// From [`ui`](crate::ui).
    Ui(crate::ui::Error),
}

/// The result of functions that may fail with any engine [`Error`].
///
/// The error type defaults to [`Error`] but can be given, so that
/// `use tessaly::prelude::*` leaves `Result<T, E>` working as usual.
pub type Result<T, E = Error> = std::result::Result<T, E>;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Assets(e) => e.fmt(f),
            Self::Audio(e) => e.fmt(f),
            Self::Core(e) => e.fmt(f),
            Self::Ecs(e) => e.fmt(f),
            Self::Physics(e) => e.fmt(f),
            Self::Platform(e) => e.fmt(f),
            Self::Rhi(e) => e.fmt(f),
            #[cfg(feature = "script")]
            Self::Script(e) => e.fmt(f),
            Self::Ui(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Assets(e) => Some(e),
            Self::Audio(e) => Some(e),
            Self::Core(e) => Some(e),
            Self::Ecs(e) => Some(e),
            Self::Physics(e) => Some(e),
            Self::Platform(e) => Some(e),
            Self::Rhi(e) => Some(e),
            #[cfg(feature = "script")]
            Self::Script(e) => Some(e),
            Self::Ui(e) => Some(e),
        }
    }
}

macro_rules! from_crate_error {
    ($($(#[$attr:meta])* $variant:ident($ty:ty)),* $(,)?) => {
        $(
            $(#[$attr])*
            impl From<$ty> for Error {
                fn from(error: $ty) -> Self {
                    Self::$variant(error)
                }
            }
        )*
    };
}

from_crate_error! {
    Assets(crate::assets::Error),
    Audio(crate::audio::Error),
    Core(crate::core::Error),
    Ecs(crate::ecs::Error),
    Physics(crate::physics::Error),
    Platform(crate::platform::Error),
    Rhi(crate::rhi::Error),
    #[cfg(feature = "script")]
    Script(crate::script::Error),
    Ui(crate::ui::Error),
}

impl From<tessaly_rhi_vulkan::Error> for Error {
    fn from(error: tessaly_rhi_vulkan::Error) -> Self {
        Self::Rhi(error.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spawn_child() -> Result<()> {
        let mut world = crate::ecs::World::new();
        let child = world.spawn(());
        let gone = world.spawn(());
        world.despawn(gone);
        world.set_parent(child, gone)?;
        Ok(())
    }

    #[test]
    fn the_prelude_keeps_two_parameter_results() {
        use crate::prelude::*;
        let parsed: Result<u32, std::num::ParseIntError> = "7".parse();
        assert_eq!(parsed, Ok(7));
        let _ = Vec3::ZERO;
    }

    #[test]
    fn crate_errors_convert() {
        let error = spawn_child().unwrap_err();
        assert!(matches!(
            error,
            Error::Ecs(crate::ecs::Error::NoSuchEntity(_))
        ));
        assert!(std::error::Error::source(&error).is_some());
        assert!(error.to_string().contains("does not exist"));
    }
}
