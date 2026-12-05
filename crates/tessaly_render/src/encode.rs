//! Texture compression on the GPU.
//!
//! [`TextureEncoder`] compresses RGBA8 textures into the block formats of
//! [`TextureFormat`] (BC1, BC3, BC4, BC5 and ASTC 4x4), one compute thread
//! per 4x4 block, and reads the blocks
//! back for cooking. [`cooked_format`] chooses the format for a texture from
//! how materials use it.

use tessaly_assets::{SceneData, TextureData, TextureFormat};
use tessaly_rhi::{
    Access, BufferBarrier, BufferDesc, BufferUsage, ComputePipelineDesc, Device, DeviceInfo, Error,
    Format, MemoryLocation, Pipeline, Result, ShaderCode, ShaderModule, TextureDesc, TextureUsage,
};

const BC_ENCODE: ShaderModule<'static> = crate::include_shader!(
    "shaders",
    "bc_encode",
    ["cs_bc1", "cs_bc3", "cs_bc4", "cs_bc5"]
);
const ASTC_ENCODE: ShaderModule<'static> =
    crate::include_shader!("shaders", "astc_encode", ["cs_astc"]);

/// The platform a scene is cooked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CookTarget {
    /// Uncompressed RGBA8, for any GPU.
    Uncompressed,
    /// BC formats, for desktop GPUs.
    Desktop,
    /// ASTC formats, for mobile GPUs.
    Mobile,
}

impl CookTarget {
    /// The compressed formats a GPU can sample: BC where it is supported
    /// (desktop GPUs), otherwise ASTC (mobile GPUs), otherwise none.
    pub fn native(info: &DeviceInfo) -> Self {
        if info.supports_bc {
            Self::Desktop
        } else if info.supports_astc {
            Self::Mobile
        } else {
            Self::Uncompressed
        }
    }
}

/// How materials use a texture, which decides its compressed format.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextureUses {
    /// Base color of some material.
    pub base_color: bool,
    /// Base color of a material that is alpha-masked or blended.
    pub base_color_alpha: bool,
    /// Metallic and roughness (green and blue channels).
    pub metallic_roughness: bool,
    /// Normal map.
    pub normal: bool,
    /// Occlusion (red channel).
    pub occlusion: bool,
    /// Emissive color.
    pub emissive: bool,
}

/// How each texture of `scene` is used by its materials.
pub fn texture_uses(scene: &SceneData) -> Vec<TextureUses> {
    let mut uses = vec![TextureUses::default(); scene.textures.len()];
    for m in &scene.materials {
        let mut mark = |texture: Option<u32>, f: &dyn Fn(&mut TextureUses)| {
            if let Some(u) = texture.and_then(|t| uses.get_mut(t as usize)) {
                f(u);
            }
        };
        let alpha = !matches!(m.alpha_mode, tessaly_assets::AlphaMode::Opaque);
        mark(m.base_color_texture, &|u| {
            u.base_color = true;
            u.base_color_alpha |= alpha;
        });
        mark(m.metallic_roughness_texture, &|u| {
            u.metallic_roughness = true
        });
        mark(m.normal_texture, &|u| u.normal = true);
        mark(m.occlusion_texture, &|u| u.occlusion = true);
        mark(m.emissive_texture, &|u| u.emissive = true);
    }
    uses
}

/// The cooked format of a texture with the given uses and current format.
///
/// On desktop: normal maps become BC5, occlusion-only textures BC4, base
/// colors with alpha BC3, and everything else BC1. Textures used in ways that
/// need different formats (such as a normal map that is also a base color)
/// stay uncompressed.
pub fn cooked_format(
    uses: TextureUses,
    format: TextureFormat,
    target: CookTarget,
) -> TextureFormat {
    let srgb = format.is_srgb();
    let color = uses.base_color || uses.emissive;
    let data = uses.metallic_roughness || uses.occlusion;
    let conflicting = uses.normal && (color || data);
    if conflicting || format.is_compressed() {
        return format;
    }
    match target {
        CookTarget::Uncompressed => format,
        CookTarget::Desktop => {
            if uses.normal {
                TextureFormat::Bc5Unorm
            } else if uses.occlusion && !uses.metallic_roughness && !color {
                TextureFormat::Bc4Unorm
            } else if uses.base_color_alpha {
                if srgb {
                    TextureFormat::Bc3Srgb
                } else {
                    TextureFormat::Bc3Unorm
                }
            } else if srgb {
                TextureFormat::Bc1Srgb
            } else {
                TextureFormat::Bc1Unorm
            }
        }
        CookTarget::Mobile => {
            if srgb {
                TextureFormat::Astc4x4Srgb
            } else {
                TextureFormat::Astc4x4Unorm
            }
        }
    }
}

/// Compresses every texture of `scene` for `target`, in the format
/// [`cooked_format`] chooses from how its materials use it. Textures that
/// keep their format are left as they are.
///
/// Waits for the GPU, so call it from tools, not from a frame loop.
pub fn encode_scene<D: Device>(
    device: &mut D,
    scene: &mut SceneData,
    target: CookTarget,
) -> Result<()> {
    if target == CookTarget::Uncompressed {
        return Ok(());
    }
    let uses = texture_uses(scene);
    let encoder = TextureEncoder::new(device)?;
    let result = scene
        .textures
        .iter_mut()
        .zip(uses)
        .try_for_each(|(texture, uses)| {
            let format = cooked_format(uses, texture.format, target);
            if format != texture.format {
                *texture = encoder.encode(device, texture, format)?;
            }
            Ok(())
        });
    encoder.destroy(device);
    result
}

/// Compresses textures on the GPU.
pub struct TextureEncoder {
    bc1: Pipeline,
    bc3: Pipeline,
    bc4: Pipeline,
    bc5: Pipeline,
    astc: Pipeline,
}

impl std::fmt::Debug for TextureEncoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextureEncoder").finish_non_exhaustive()
    }
}

impl TextureEncoder {
    /// Creates the encoder's compute pipelines.
    pub fn new<D: Device>(device: &mut D) -> Result<Self> {
        let mut created = Vec::new();
        let mut create = |module, entry_point| -> Result<Pipeline> {
            let pipeline = device.create_compute_pipeline(&ComputePipelineDesc::new(
                entry_point,
                ShaderCode::new(module, entry_point),
            ))?;
            created.push(pipeline);
            Ok(pipeline)
        };
        let result = (|| {
            Ok(Self {
                bc1: create(BC_ENCODE, "cs_bc1")?,
                bc3: create(BC_ENCODE, "cs_bc3")?,
                bc4: create(BC_ENCODE, "cs_bc4")?,
                bc5: create(BC_ENCODE, "cs_bc5")?,
                astc: create(ASTC_ENCODE, "cs_astc")?,
            })
        })();
        if result.is_err() {
            for pipeline in created {
                device.destroy_pipeline(pipeline);
            }
        }
        result
    }

    /// Compresses every mip level of an RGBA8 `texture` into `format`.
    /// Returns the texture unchanged if `format` is its current format.
    ///
    /// Waits for the GPU, so call it from tools, not from a frame loop.
    pub fn encode<D: Device>(
        &self,
        device: &mut D,
        texture: &TextureData,
        format: TextureFormat,
    ) -> Result<TextureData> {
        if format == texture.format {
            return Ok(texture.clone());
        }
        if texture.format.is_compressed() {
            return Err(Error::InvalidUsage(format!(
                "texture `{}` is already compressed",
                texture.name
            )));
        }
        let pipeline = match format {
            TextureFormat::Bc1Srgb | TextureFormat::Bc1Unorm => self.bc1,
            TextureFormat::Bc3Srgb | TextureFormat::Bc3Unorm => self.bc3,
            TextureFormat::Bc4Unorm => self.bc4,
            TextureFormat::Bc5Unorm => self.bc5,
            TextureFormat::Astc4x4Srgb | TextureFormat::Astc4x4Unorm => self.astc,
            TextureFormat::Rgba8Srgb | TextureFormat::Rgba8Unorm => {
                return Err(Error::InvalidUsage(format!(
                    "texture `{}`: cannot convert between RGBA8 formats",
                    texture.name
                )));
            }
            #[allow(unreachable_patterns)]
            other => {
                return Err(Error::InvalidUsage(format!(
                    "texture `{}`: no encoder for {other:?}",
                    texture.name
                )));
            }
        };

        // Read the source as unorm, so values are compressed as stored.
        let levels = texture.mips.len() as u32;
        let source = device.create_texture(
            &TextureDesc::new_2d(
                texture.width,
                texture.height,
                Format::Rgba8Unorm,
                TextureUsage::SAMPLED | TextureUsage::TRANSFER_DST,
            )
            .with_mip_levels(levels),
            "encoder source",
        )?;
        let mut offsets = Vec::with_capacity(texture.mips.len());
        let mut total = 0u64;
        for level in 0..levels {
            offsets.push(total);
            total += format.level_size(
                (texture.width >> level).max(1),
                (texture.height >> level).max(1),
            ) as u64;
        }
        let output = match device.create_buffer(
            &BufferDesc::new(
                total,
                BufferUsage::STORAGE | BufferUsage::TRANSFER_SRC,
                MemoryLocation::GpuOnly,
            ),
            "encoder output",
        ) {
            Ok(output) => output,
            Err(err) => {
                device.destroy_texture(source);
                return Err(err);
            }
        };

        let result = (|| {
            device.upload_texture(source, &texture.mips.concat(), Access::ShaderRead)?;
            let (source_index, output_index) =
                (device.texture_index(source), device.buffer_index(output));
            let block_bytes = u64::from(format.bytes_per_block());
            device.run_now(&mut |cmd| {
                cmd.barriers(
                    &[],
                    &[BufferBarrier {
                        buffer: output,
                        before: Access::Undefined,
                        after: Access::ShaderWrite,
                    }],
                );
                cmd.bind_pipeline(pipeline);
                for (level, &offset) in (0u32..).zip(&offsets) {
                    let width = (texture.width >> level).max(1);
                    let height = (texture.height >> level).max(1);
                    let blocks_x = width.div_ceil(4);
                    let blocks_y = height.div_ceil(4);
                    // The shader indexes blocks from the start of the buffer,
                    // so each level writes through its own offset in blocks.
                    let first_block = (offset / block_bytes) as u32;
                    let push: Vec<u8> = [
                        source_index,
                        output_index,
                        width,
                        height,
                        blocks_x,
                        level,
                        first_block,
                        0,
                    ]
                    .iter()
                    .flat_map(|v| v.to_le_bytes())
                    .collect();
                    cmd.push_constants(&push);
                    cmd.dispatch(blocks_x.div_ceil(8), blocks_y.div_ceil(8), 1);
                }
            })?;
            device.read_buffer(output, 0, total, Access::ShaderWrite)
        })();
        device.destroy_buffer(output);
        device.destroy_texture(source);
        let blocks = result?;

        let mips = offsets
            .iter()
            .zip(offsets.iter().skip(1).copied().chain([total]))
            .map(|(&start, end)| blocks[start as usize..end as usize].to_vec())
            .collect();
        Ok(TextureData {
            name: texture.name.clone(),
            width: texture.width,
            height: texture.height,
            format,
            mips,
        })
    }

    /// Destroys the encoder's pipelines.
    pub fn destroy<D: Device>(self, device: &mut D) {
        for pipeline in [self.bc1, self.bc3, self.bc4, self.bc5, self.astc] {
            device.destroy_pipeline(pipeline);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uses(f: impl FnOnce(&mut TextureUses)) -> TextureUses {
        let mut u = TextureUses::default();
        f(&mut u);
        u
    }

    #[test]
    fn desktop_formats_follow_the_use() {
        let desktop = |u, format| cooked_format(u, format, CookTarget::Desktop);
        let srgb = TextureFormat::Rgba8Srgb;
        let linear = TextureFormat::Rgba8Unorm;
        assert_eq!(
            desktop(uses(|u| u.base_color = true), srgb),
            TextureFormat::Bc1Srgb
        );
        assert_eq!(
            desktop(
                uses(|u| {
                    u.base_color = true;
                    u.base_color_alpha = true;
                }),
                srgb
            ),
            TextureFormat::Bc3Srgb
        );
        assert_eq!(
            desktop(uses(|u| u.normal = true), linear),
            TextureFormat::Bc5Unorm
        );
        assert_eq!(
            desktop(uses(|u| u.occlusion = true), linear),
            TextureFormat::Bc4Unorm
        );
        assert_eq!(
            desktop(
                uses(|u| {
                    u.occlusion = true;
                    u.metallic_roughness = true;
                }),
                linear
            ),
            TextureFormat::Bc1Unorm
        );
        // A normal map that is also a base color keeps its format.
        assert_eq!(
            desktop(
                uses(|u| {
                    u.normal = true;
                    u.base_color = true;
                }),
                srgb
            ),
            srgb
        );
    }

    #[test]
    fn mobile_and_uncompressed_targets() {
        let u = uses(|u| u.normal = true);
        assert_eq!(
            cooked_format(u, TextureFormat::Rgba8Unorm, CookTarget::Mobile),
            TextureFormat::Astc4x4Unorm
        );
        assert_eq!(
            cooked_format(u, TextureFormat::Rgba8Unorm, CookTarget::Uncompressed),
            TextureFormat::Rgba8Unorm
        );
    }
}
