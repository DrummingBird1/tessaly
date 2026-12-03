//! KTX2 texture containers.
//!
//! Cooked textures are stored as KTX 2.0 files (see the Khronos KTX 2.0
//! specification): one 2D image with a full mip chain, no supercompression,
//! and a Basic Data Format Descriptor that describes the format. The reader
//! accepts the subset that the writer produces and validates every offset
//! and size, so corrupt data is an error, not a panic.

use crate::data::{TextureData, TextureFormat};
use crate::error::{AssetError, Result};

/// The 12-byte file identifier: `«KTX 20»\r\n\x1A\n`.
pub const IDENTIFIER: [u8; 12] = [
    0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
];

const HEADER_SIZE: usize = 12 + 9 * 4;
const INDEX_SIZE: usize = 4 * 4 + 2 * 8;
const LEVEL_INDEX_ENTRY: usize = 3 * 8;

// Data Format Descriptor values (Khronos Data Format specification).
const MODEL_RGBSDA: u8 = 1;
const MODEL_BC1A: u8 = 128;
const MODEL_BC3: u8 = 130;
const MODEL_BC4: u8 = 131;
const MODEL_BC5: u8 = 132;
const MODEL_ASTC: u8 = 162;
const PRIMARIES_BT709: u8 = 1;
const TRANSFER_LINEAR: u8 = 1;
const TRANSFER_SRGB: u8 = 2;
/// Sample qualifier: the channel is linear even in an sRGB format.
const QUALIFIER_LINEAR: u8 = 0x10;

/// Serializes `texture` as a KTX2 file.
pub fn write_ktx2(texture: &TextureData) -> Vec<u8> {
    let format = texture.format;
    let level_count = texture.mips.len();
    let dfd = data_format_descriptor(format);

    let dfd_offset = HEADER_SIZE + INDEX_SIZE + level_count * LEVEL_INDEX_ENTRY;
    let mut data_start = dfd_offset + dfd.len();
    // Levels are aligned to the least common multiple of the block size and
    // 4, which is the block size for every supported format.
    let alignment = format.bytes_per_block().max(4) as usize;
    let mut level_offsets = vec![0usize; level_count];
    // Smallest level first.
    for level in (0..level_count).rev() {
        data_start = data_start.next_multiple_of(alignment);
        level_offsets[level] = data_start;
        data_start += texture.mips[level].len();
    }

    let mut out = Vec::with_capacity(data_start);
    out.extend_from_slice(&IDENTIFIER);
    let type_size = 1u32;
    for v in [
        format.vk_format(),
        type_size,
        texture.width,
        texture.height,
        0, // pixelDepth: a 2D texture
        0, // layerCount: not an array
        1, // faceCount
        level_count as u32,
        0, // supercompressionScheme: none
    ] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    // Index: DFD, no key/value data, no supercompression global data.
    for v in [dfd_offset as u32, dfd.len() as u32, 0, 0] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&0u64.to_le_bytes());
    out.extend_from_slice(&0u64.to_le_bytes());
    for (offset, mip) in level_offsets.iter().zip(&texture.mips) {
        for v in [*offset as u64, mip.len() as u64, mip.len() as u64] {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    out.extend_from_slice(&dfd);
    for level in (0..level_count).rev() {
        out.resize(level_offsets[level], 0);
        out.extend_from_slice(&texture.mips[level]);
    }
    out
}

/// Reads a KTX2 file written by [`write_ktx2`] into a texture named `name`.
pub fn read_ktx2(bytes: &[u8], name: String) -> Result<TextureData> {
    if bytes.len() < HEADER_SIZE + INDEX_SIZE || bytes[..12] != IDENTIFIER {
        return Err(invalid("not a KTX2 file"));
    }
    let u32_at = |offset: usize| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
    let u64_at = |offset: usize| u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap());

    let vk_format = u32_at(12);
    let format = TextureFormat::from_vk_format(vk_format)
        .ok_or_else(|| invalid(format!("unsupported VkFormat {vk_format}")))?;
    let (width, height, depth, layers, faces, level_count, supercompression) = (
        u32_at(20),
        u32_at(24),
        u32_at(28),
        u32_at(32),
        u32_at(36),
        u32_at(40),
        u32_at(44),
    );
    if depth != 0 || layers != 0 || faces != 1 {
        return Err(invalid("only single 2D textures are supported"));
    }
    if supercompression != 0 {
        return Err(invalid("supercompressed KTX2 files are not supported"));
    }
    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        return Err(invalid(format!("texture size {width}x{height}")));
    }
    let expected_levels = width.max(height).ilog2() + 1;
    if level_count != expected_levels {
        return Err(invalid(format!(
            "{level_count} mip levels, expected {expected_levels}"
        )));
    }

    let level_index = HEADER_SIZE + INDEX_SIZE;
    if bytes.len() < level_index + level_count as usize * LEVEL_INDEX_ENTRY {
        return Err(invalid("truncated level index"));
    }
    let mut mips = Vec::with_capacity(level_count as usize);
    for level in 0..level_count {
        let entry = level_index + level as usize * LEVEL_INDEX_ENTRY;
        let (offset, length) = (u64_at(entry), u64_at(entry + 8));
        let expected = format.level_size((width >> level).max(1), (height >> level).max(1));
        if length != expected as u64 {
            return Err(invalid(format!(
                "level {level} has {length} bytes, expected {expected}"
            )));
        }
        let end = offset
            .checked_add(length)
            .filter(|&end| end <= bytes.len() as u64)
            .ok_or_else(|| invalid(format!("level {level} lies outside the file")))?;
        mips.push(bytes[offset as usize..end as usize].to_vec());
    }
    Ok(TextureData {
        name,
        width,
        height,
        format,
        mips,
    })
}

/// One sample of a descriptor: bit offset, bit length, channel id with
/// qualifiers, and upper value.
type Sample = (u16, u8, u8, u32);

/// The DFD of `format`: its total size followed by one Basic Data Format
/// Descriptor block.
fn data_format_descriptor(format: TextureFormat) -> Vec<u8> {
    use TextureFormat as F;
    let (model, block, samples): (u8, u8, Vec<Sample>) = match format {
        F::Rgba8Srgb | F::Rgba8Unorm => {
            let alpha = if format.is_srgb() {
                15 | QUALIFIER_LINEAR
            } else {
                15
            };
            (
                MODEL_RGBSDA,
                1,
                vec![
                    (0, 8, 0, 255),
                    (8, 8, 1, 255),
                    (16, 8, 2, 255),
                    (24, 8, alpha, 255),
                ],
            )
        }
        // BC1 with alpha: one sample, channel "alpha present".
        F::Bc1Srgb | F::Bc1Unorm => (MODEL_BC1A, 4, vec![(0, 64, 1, u32::MAX)]),
        F::Bc3Srgb | F::Bc3Unorm => {
            let alpha = if format.is_srgb() {
                15 | QUALIFIER_LINEAR
            } else {
                15
            };
            (
                MODEL_BC3,
                4,
                vec![(0, 64, alpha, u32::MAX), (64, 64, 0, u32::MAX)],
            )
        }
        F::Bc4Unorm => (MODEL_BC4, 4, vec![(0, 64, 0, u32::MAX)]),
        F::Bc5Unorm => (
            MODEL_BC5,
            4,
            vec![(0, 64, 0, u32::MAX), (64, 64, 1, u32::MAX)],
        ),
        F::Astc4x4Srgb | F::Astc4x4Unorm => (MODEL_ASTC, 4, vec![(0, 128, 0, u32::MAX)]),
    };
    let transfer = if format.is_srgb() {
        TRANSFER_SRGB
    } else {
        TRANSFER_LINEAR
    };
    let block_size = 24 + 16 * samples.len();
    let mut out = Vec::with_capacity(4 + block_size);
    out.extend_from_slice(&((4 + block_size) as u32).to_le_bytes());
    // Vendor 0 (Khronos), descriptor type 0 (basic).
    out.extend_from_slice(&0u32.to_le_bytes());
    // Version 2, block size.
    out.extend_from_slice(&(2 | (block_size as u32) << 16).to_le_bytes());
    out.extend_from_slice(&[model, PRIMARIES_BT709, transfer, 0]);
    // Texel block dimensions minus one.
    out.extend_from_slice(&[block - 1, block - 1, 0, 0]);
    // Bytes per plane: one plane holding a whole block.
    out.push(format.bytes_per_block() as u8);
    out.extend_from_slice(&[0; 7]);
    for (offset, length, channel, upper) in samples {
        out.extend_from_slice(&offset.to_le_bytes());
        out.push(length - 1);
        out.push(channel);
        out.extend_from_slice(&[0; 4]); // sample position
        out.extend_from_slice(&0u32.to_le_bytes()); // lower
        out.extend_from_slice(&upper.to_le_bytes());
    }
    out
}

fn invalid(message: impl Into<String>) -> AssetError {
    AssetError::InvalidCooked(format!("KTX2: {}", message.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texture(format: TextureFormat, width: u32, height: u32) -> TextureData {
        let levels = width.max(height).ilog2() + 1;
        let mips = (0..levels)
            .map(|level| {
                let size = format.level_size((width >> level).max(1), (height >> level).max(1));
                (0..size).map(|i| (i * 7 + level as usize) as u8).collect()
            })
            .collect();
        TextureData {
            name: "t".to_owned(),
            width,
            height,
            format,
            mips,
        }
    }

    #[test]
    fn every_format_round_trips() {
        for format in TextureFormat::ALL {
            let original = texture(format, 37, 12);
            let bytes = write_ktx2(&original);
            let read = read_ktx2(&bytes, "t".to_owned()).unwrap();
            assert_eq!(read, original, "{format:?}");
        }
    }

    #[test]
    fn levels_are_stored_smallest_first_and_aligned() {
        let original = texture(TextureFormat::Bc3Srgb, 16, 16);
        let bytes = write_ktx2(&original);
        let offset = |level: usize| {
            let entry = HEADER_SIZE + INDEX_SIZE + level * LEVEL_INDEX_ENTRY;
            u64::from_le_bytes(bytes[entry..entry + 8].try_into().unwrap())
        };
        for level in 0..original.mips.len() {
            assert_eq!(offset(level) % 16, 0, "level {level} alignment");
            if level > 0 {
                assert!(offset(level) < offset(level - 1));
            }
        }
    }

    #[test]
    fn descriptor_matches_the_format() {
        let dfd = data_format_descriptor(TextureFormat::Bc5Unorm);
        assert_eq!(
            u32::from_le_bytes(dfd[..4].try_into().unwrap()) as usize,
            dfd.len()
        );
        assert_eq!(dfd[12], MODEL_BC5);
        assert_eq!(dfd[14], TRANSFER_LINEAR);
        assert_eq!(&dfd[16..18], &[3, 3]);
        assert_eq!(dfd[20], 16);
        let srgb = data_format_descriptor(TextureFormat::Rgba8Srgb);
        assert_eq!(srgb[14], TRANSFER_SRGB);
        // The alpha sample (the fourth) is linear.
        assert_eq!(srgb[28 + 3 * 16 + 3], 15 | QUALIFIER_LINEAR);
    }

    /// An independent KTX2 implementation (the `ktx2` crate) parses the
    /// files and generates the same descriptors.
    #[test]
    fn files_match_an_independent_reader() {
        for format in TextureFormat::ALL {
            let original = texture(format, 20, 9);
            let bytes = write_ktx2(&original);
            let reader = ktx2::Reader::new(&bytes[..]).unwrap();
            let header = reader.header();
            assert_eq!(header.format.map(|f| f.value()), Some(format.vk_format()));
            assert_eq!(header.type_size, 1);
            assert_eq!((header.pixel_width, header.pixel_height), (20, 9));
            assert_eq!(header.level_count as usize, original.mips.len());
            assert!(header.supercompression_scheme.is_none());
            for (level, mip) in reader.levels().zip(&original.mips) {
                assert_eq!(level.data, &mip[..], "{format:?}");
            }

            let vk = ktx2::Format::new(format.vk_format()).unwrap();
            let (expected, _) = ktx2::dfd::Basic::from_format(vk).unwrap();
            let dfd = data_format_descriptor(format);
            assert_eq!(&dfd[12..], &expected.to_vec()[..], "{format:?} descriptor");
        }
    }

    #[test]
    fn corrupt_files_are_rejected() {
        let bytes = write_ktx2(&texture(TextureFormat::Bc1Srgb, 8, 8));
        for len in [0, 11, 40, 80, bytes.len() - 1] {
            assert!(
                read_ktx2(&bytes[..len], String::new()).is_err(),
                "length {len}"
            );
        }
        let mut wrong_format = bytes.clone();
        wrong_format[12..16].copy_from_slice(&9999u32.to_le_bytes());
        assert!(read_ktx2(&wrong_format, String::new()).is_err());
        let mut far_level = bytes;
        let entry = HEADER_SIZE + INDEX_SIZE;
        far_level[entry..entry + 8].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(read_ktx2(&far_level, String::new()).is_err());
    }
}
