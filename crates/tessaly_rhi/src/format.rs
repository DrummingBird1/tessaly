//! Texture formats.

/// Pixel format of a texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Format {
    /// One 8-bit normalized channel.
    R8Unorm,
    /// Two 8-bit normalized channels.
    Rg8Unorm,
    /// Four 8-bit normalized channels.
    Rgba8Unorm,
    /// Four 8-bit channels; color channels are sRGB-encoded.
    Rgba8Srgb,
    /// Four 8-bit normalized channels in BGRA order.
    Bgra8Unorm,
    /// Four 8-bit channels in BGRA order; color channels are sRGB-encoded.
    Bgra8Srgb,
    /// One 16-bit float channel.
    R16Float,
    /// Four 16-bit float channels.
    Rgba16Float,
    /// One 32-bit float channel.
    R32Float,
    /// Two 32-bit float channels.
    Rg32Float,
    /// Four 32-bit float channels.
    Rgba32Float,
    /// One 32-bit unsigned integer channel.
    R32Uint,
    /// 32-bit float depth.
    D32Float,
}

impl Format {
    /// Size of one pixel in bytes.
    pub fn bytes_per_pixel(self) -> u32 {
        match self {
            Self::R8Unorm => 1,
            Self::Rg8Unorm | Self::R16Float => 2,
            Self::Rgba8Unorm
            | Self::Rgba8Srgb
            | Self::Bgra8Unorm
            | Self::Bgra8Srgb
            | Self::R32Float
            | Self::R32Uint
            | Self::D32Float => 4,
            Self::Rgba16Float | Self::Rg32Float => 8,
            Self::Rgba32Float => 16,
        }
    }

    /// Whether the format holds depth.
    pub fn is_depth(self) -> bool {
        matches!(self, Self::D32Float)
    }

    /// Whether the color channels are sRGB-encoded.
    pub fn is_srgb(self) -> bool {
        matches!(self, Self::Rgba8Srgb | Self::Bgra8Srgb)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_kinds() {
        assert_eq!(Format::Rgba8Unorm.bytes_per_pixel(), 4);
        assert_eq!(Format::Rgba32Float.bytes_per_pixel(), 16);
        assert!(Format::D32Float.is_depth());
        assert!(!Format::Rgba8Srgb.is_depth());
        assert!(Format::Bgra8Srgb.is_srgb());
        assert!(!Format::Bgra8Unorm.is_srgb());
    }
}
