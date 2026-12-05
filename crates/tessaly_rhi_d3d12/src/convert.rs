//! Conversions from RHI types to Direct3D 12 types.

use tessaly_rhi::{
    Access, AddressMode, BlendMode, CompareOp, CullMode, Filter, Format, PrimitiveTopology,
    SamplerDesc, VertexFormat,
};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

/// The format a texture is created with. Depth textures are typeless, so
/// they can be both a depth target and sampled.
pub(crate) fn resource_format(format: Format) -> Option<DXGI_FORMAT> {
    Some(match format {
        Format::D32Float => DXGI_FORMAT_R32_TYPELESS,
        other => view_format(other)?,
    })
}

/// The format of shader-resource and render-target views.
pub(crate) fn view_format(format: Format) -> Option<DXGI_FORMAT> {
    Some(match format {
        Format::R8Unorm => DXGI_FORMAT_R8_UNORM,
        Format::Rg8Unorm => DXGI_FORMAT_R8G8_UNORM,
        Format::Rgba8Unorm => DXGI_FORMAT_R8G8B8A8_UNORM,
        Format::Rgba8Srgb => DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
        Format::Bgra8Unorm => DXGI_FORMAT_B8G8R8A8_UNORM,
        Format::Bgra8Srgb => DXGI_FORMAT_B8G8R8A8_UNORM_SRGB,
        Format::R16Float => DXGI_FORMAT_R16_FLOAT,
        Format::Rgba16Float => DXGI_FORMAT_R16G16B16A16_FLOAT,
        Format::R32Float | Format::D32Float => DXGI_FORMAT_R32_FLOAT,
        Format::Rg32Float => DXGI_FORMAT_R32G32_FLOAT,
        Format::Rgba32Float => DXGI_FORMAT_R32G32B32A32_FLOAT,
        Format::R32Uint => DXGI_FORMAT_R32_UINT,
        Format::Bc1Unorm => DXGI_FORMAT_BC1_UNORM,
        Format::Bc1Srgb => DXGI_FORMAT_BC1_UNORM_SRGB,
        Format::Bc3Unorm => DXGI_FORMAT_BC3_UNORM,
        Format::Bc3Srgb => DXGI_FORMAT_BC3_UNORM_SRGB,
        Format::Bc4Unorm => DXGI_FORMAT_BC4_UNORM,
        Format::Bc5Unorm => DXGI_FORMAT_BC5_UNORM,
        _ => return None,
    })
}

/// The format of depth-stencil views and of pipelines' depth targets.
pub(crate) fn depth_format(format: Format) -> DXGI_FORMAT {
    match format {
        Format::D32Float => DXGI_FORMAT_D32_FLOAT,
        other => view_format(other).unwrap_or(DXGI_FORMAT_UNKNOWN),
    }
}

/// The resource state of an access. `Undefined` has none: the resource
/// stays in whatever state it is in.
pub(crate) fn state(access: Access, is_texture: bool) -> Option<D3D12_RESOURCE_STATES> {
    Some(match access {
        Access::Undefined => return None,
        Access::ColorAttachment => D3D12_RESOURCE_STATE_RENDER_TARGET,
        Access::DepthAttachment => D3D12_RESOURCE_STATE_DEPTH_WRITE,
        Access::DepthRead => D3D12_RESOURCE_STATE_DEPTH_READ,
        Access::ShaderRead if is_texture => D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE,
        Access::ShaderRead => {
            D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE
                | D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER
        }
        Access::ShaderWrite => D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        Access::TransferSrc => D3D12_RESOURCE_STATE_COPY_SOURCE,
        Access::TransferDst => D3D12_RESOURCE_STATE_COPY_DEST,
        Access::VertexBuffer => D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER,
        Access::IndexBuffer => D3D12_RESOURCE_STATE_INDEX_BUFFER,
        Access::Present => D3D12_RESOURCE_STATE_PRESENT,
        _ => D3D12_RESOURCE_STATE_COMMON,
    })
}

pub(crate) fn vertex_format(format: VertexFormat) -> DXGI_FORMAT {
    match format {
        VertexFormat::Float32 => DXGI_FORMAT_R32_FLOAT,
        VertexFormat::Float32x2 => DXGI_FORMAT_R32G32_FLOAT,
        VertexFormat::Float32x3 => DXGI_FORMAT_R32G32B32_FLOAT,
        VertexFormat::Float32x4 => DXGI_FORMAT_R32G32B32A32_FLOAT,
        VertexFormat::Unorm8x4 => DXGI_FORMAT_R8G8B8A8_UNORM,
        VertexFormat::Uint32 => DXGI_FORMAT_R32_UINT,
        // Non-exhaustive for users of the RHI, not for this crate.
        #[allow(unreachable_patterns)]
        other => unimplemented!("{other:?} on Direct3D 12"),
    }
}

pub(crate) fn topology_type(topology: PrimitiveTopology) -> D3D12_PRIMITIVE_TOPOLOGY_TYPE {
    match topology {
        PrimitiveTopology::TriangleList | PrimitiveTopology::TriangleStrip => {
            D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE
        }
        PrimitiveTopology::LineList => D3D12_PRIMITIVE_TOPOLOGY_TYPE_LINE,
        PrimitiveTopology::PointList => D3D12_PRIMITIVE_TOPOLOGY_TYPE_POINT,
        // Non-exhaustive for users of the RHI, not for this crate.
        #[allow(unreachable_patterns)]
        other => unimplemented!("{other:?} on Direct3D 12"),
    }
}

pub(crate) fn topology(topology: PrimitiveTopology) -> D3D_PRIMITIVE_TOPOLOGY {
    match topology {
        PrimitiveTopology::TriangleList => D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
        PrimitiveTopology::TriangleStrip => D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
        PrimitiveTopology::LineList => D3D_PRIMITIVE_TOPOLOGY_LINELIST,
        PrimitiveTopology::PointList => D3D_PRIMITIVE_TOPOLOGY_POINTLIST,
        // Non-exhaustive for users of the RHI, not for this crate.
        #[allow(unreachable_patterns)]
        other => unimplemented!("{other:?} on Direct3D 12"),
    }
}

pub(crate) fn cull_mode(mode: CullMode) -> D3D12_CULL_MODE {
    match mode {
        CullMode::None => D3D12_CULL_MODE_NONE,
        CullMode::Front => D3D12_CULL_MODE_FRONT,
        CullMode::Back => D3D12_CULL_MODE_BACK,
    }
}

pub(crate) fn compare_op(op: CompareOp) -> D3D12_COMPARISON_FUNC {
    match op {
        CompareOp::Never => D3D12_COMPARISON_FUNC_NEVER,
        CompareOp::Less => D3D12_COMPARISON_FUNC_LESS,
        CompareOp::Equal => D3D12_COMPARISON_FUNC_EQUAL,
        CompareOp::LessOrEqual => D3D12_COMPARISON_FUNC_LESS_EQUAL,
        CompareOp::Greater => D3D12_COMPARISON_FUNC_GREATER,
        CompareOp::NotEqual => D3D12_COMPARISON_FUNC_NOT_EQUAL,
        CompareOp::GreaterOrEqual => D3D12_COMPARISON_FUNC_GREATER_EQUAL,
        CompareOp::Always => D3D12_COMPARISON_FUNC_ALWAYS,
    }
}

/// The blend state of one color target, matching the Vulkan backend.
pub(crate) fn blend(mode: Option<BlendMode>) -> D3D12_RENDER_TARGET_BLEND_DESC {
    let mut desc = D3D12_RENDER_TARGET_BLEND_DESC {
        BlendEnable: false.into(),
        LogicOpEnable: false.into(),
        SrcBlend: D3D12_BLEND_ONE,
        DestBlend: D3D12_BLEND_ZERO,
        BlendOp: D3D12_BLEND_OP_ADD,
        SrcBlendAlpha: D3D12_BLEND_ONE,
        DestBlendAlpha: D3D12_BLEND_ZERO,
        BlendOpAlpha: D3D12_BLEND_OP_ADD,
        LogicOp: D3D12_LOGIC_OP_NOOP,
        RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
    };
    let Some(mode) = mode else {
        return desc;
    };
    let (src, dst) = match mode {
        BlendMode::Alpha => (D3D12_BLEND_SRC_ALPHA, D3D12_BLEND_INV_SRC_ALPHA),
        BlendMode::PremultipliedAlpha => (D3D12_BLEND_ONE, D3D12_BLEND_INV_SRC_ALPHA),
        BlendMode::Additive => (D3D12_BLEND_ONE, D3D12_BLEND_ONE),
        // Non-exhaustive for users of the RHI, not for this crate.
        #[allow(unreachable_patterns)]
        other => unimplemented!("{other:?} on Direct3D 12"),
    };
    desc.BlendEnable = true.into();
    desc.SrcBlend = src;
    desc.DestBlend = dst;
    desc.DestBlendAlpha = if mode == BlendMode::Additive {
        D3D12_BLEND_ONE
    } else {
        D3D12_BLEND_INV_SRC_ALPHA
    };
    desc
}

pub(crate) fn sampler(desc: &SamplerDesc) -> D3D12_SAMPLER_DESC {
    let linear = |filter| filter == Filter::Linear;
    let filter = match (
        linear(desc.min_filter),
        linear(desc.mag_filter),
        linear(desc.mip_filter),
    ) {
        (false, false, false) => D3D12_FILTER_MIN_MAG_MIP_POINT,
        (false, false, true) => D3D12_FILTER_MIN_MAG_POINT_MIP_LINEAR,
        (false, true, false) => D3D12_FILTER_MIN_POINT_MAG_LINEAR_MIP_POINT,
        (false, true, true) => D3D12_FILTER_MIN_POINT_MAG_MIP_LINEAR,
        (true, false, false) => D3D12_FILTER_MIN_LINEAR_MAG_MIP_POINT,
        (true, false, true) => D3D12_FILTER_MIN_LINEAR_MAG_POINT_MIP_LINEAR,
        (true, true, false) => D3D12_FILTER_MIN_MAG_LINEAR_MIP_POINT,
        (true, true, true) => D3D12_FILTER_MIN_MAG_MIP_LINEAR,
    };
    let address = match desc.address_mode {
        AddressMode::Repeat => D3D12_TEXTURE_ADDRESS_MODE_WRAP,
        AddressMode::MirroredRepeat => D3D12_TEXTURE_ADDRESS_MODE_MIRROR,
        AddressMode::ClampToEdge => D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        // Non-exhaustive for users of the RHI, not for this crate.
        #[allow(unreachable_patterns)]
        other => unimplemented!("{other:?} on Direct3D 12"),
    };
    D3D12_SAMPLER_DESC {
        Filter: filter,
        AddressU: address,
        AddressV: address,
        AddressW: address,
        MipLODBias: 0.0,
        MaxAnisotropy: 1,
        ComparisonFunc: D3D12_COMPARISON_FUNC_NEVER,
        BorderColor: [0.0; 4],
        MinLOD: 0.0,
        MaxLOD: f32::MAX,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_textures_are_typeless_and_sampled_as_floats() {
        assert_eq!(
            resource_format(Format::D32Float),
            Some(DXGI_FORMAT_R32_TYPELESS)
        );
        assert_eq!(view_format(Format::D32Float), Some(DXGI_FORMAT_R32_FLOAT));
        assert_eq!(depth_format(Format::D32Float), DXGI_FORMAT_D32_FLOAT);
        assert_eq!(resource_format(Format::Astc4x4Unorm), None);
    }

    #[test]
    fn undefined_keeps_the_current_state() {
        assert_eq!(state(Access::Undefined, true), None);
        assert_eq!(
            state(Access::ShaderWrite, false),
            Some(D3D12_RESOURCE_STATE_UNORDERED_ACCESS)
        );
    }
}
