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
    /// BC1: RGB with 1-bit alpha in 4x4 blocks of 8 bytes.
    Bc1Unorm,
    /// BC1 with sRGB-encoded color.
    Bc1Srgb,
    /// BC3: RGBA in 4x4 blocks of 16 bytes.
    Bc3Unorm,
    /// BC3 with sRGB-encoded color.
    Bc3Srgb,
    /// BC4: one channel in 4x4 blocks of 8 bytes.
    Bc4Unorm,
    /// BC5: two channels in 4x4 blocks of 16 bytes, for normal maps.
    Bc5Unorm,
    /// ASTC LDR in 4x4 blocks of 16 bytes.
    Astc4x4Unorm,
    /// ASTC LDR 4x4 with sRGB-encoded color.
    Astc4x4Srgb,
}

impl Format {
    /// Size of one pixel in bytes.
    ///
    /// # Panics
    ///
    /// For block-compressed formats, whose pixels have no size of their own;
    /// use [`bytes_per_block`](Self::bytes_per_block) or
    /// [`level_size`](Self::level_size).
    pub fn bytes_per_pixel(self) -> u32 {
        match self {
            Self::Bc1Unorm
            | Self::Bc1Srgb
            | Self::Bc3Unorm
            | Self::Bc3Srgb
            | Self::Bc4Unorm
            | Self::Bc5Unorm
            | Self::Astc4x4Unorm
            | Self::Astc4x4Srgb => {
                panic!("{self:?} is block-compressed and has no size per pixel")
            }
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

    /// Whether pixels are stored in compressed blocks.
    pub fn is_compressed(self) -> bool {
        self.block_extent() != (1, 1)
    }

    /// Width and height of a compressed block in pixels; `(1, 1)` for
    /// uncompressed formats.
    pub fn block_extent(self) -> (u32, u32) {
        match self {
            Self::Bc1Unorm
            | Self::Bc1Srgb
            | Self::Bc3Unorm
            | Self::Bc3Srgb
            | Self::Bc4Unorm
            | Self::Bc5Unorm
            | Self::Astc4x4Unorm
            | Self::Astc4x4Srgb => (4, 4),
            _ => (1, 1),
        }
    }

    /// Size of a compressed block, or of one pixel for uncompressed formats,
    /// in bytes.
    pub fn bytes_per_block(self) -> u32 {
        match self {
            Self::Bc1Unorm | Self::Bc1Srgb | Self::Bc4Unorm => 8,
            Self::Bc3Unorm
            | Self::Bc3Srgb
            | Self::Bc5Unorm
            | Self::Astc4x4Unorm
            | Self::Astc4x4Srgb => 16,
            _ => self.bytes_per_pixel(),
        }
    }

    /// Size in bytes of an image of `width` by `height` pixels, such as one
    /// mip level. Partial blocks at the edges count as whole blocks.
    pub fn level_size(self, width: u32, height: u32) -> u64 {
        let (block_width, block_height) = self.block_extent();
        u64::from(width.div_ceil(block_width))
            * u64::from(height.div_ceil(block_height))
            * u64::from(self.bytes_per_block())
    }

    /// Whether the format holds depth.
    pub fn is_depth(self) -> bool {
        matches!(self, Self::D32Float)
    }

    /// Whether the color channels are sRGB-encoded.
    pub fn is_srgb(self) -> bool {
        matches!(
            self,
            Self::Rgba8Srgb | Self::Bgra8Srgb | Self::Bc1Srgb | Self::Bc3Srgb | Self::Astc4x4Srgb
        )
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

    #[test]
    fn compressed_sizes_round_up_to_whole_blocks() {
        assert!(Format::Bc1Srgb.is_compressed());
        assert!(!Format::Rgba8Srgb.is_compressed());
        assert_eq!(Format::Bc1Unorm.level_size(4, 4), 8);
        assert_eq!(Format::Bc1Unorm.level_size(5, 4), 16);
        assert_eq!(Format::Bc5Unorm.level_size(1, 1), 16);
        assert_eq!(Format::Astc4x4Srgb.level_size(8, 8), 64);
        assert_eq!(Format::Rgba8Unorm.level_size(3, 2), 24);
        assert!(Format::Bc3Srgb.is_srgb());
    }
}
