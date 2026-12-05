//! Conversions from RHI descriptions to Metal values.

use objc2_metal::*;
use tessaly_rhi::{
    AddressMode, BlendMode, CompareOp, CullMode, Error as RhiError, Filter, Format, FrontFace,
    PrimitiveTopology, Result, VertexFormat, VertexStepMode,
};

pub(crate) fn pixel_format(format: Format) -> Result<MTLPixelFormat> {
    Ok(match format {
        Format::R8Unorm => MTLPixelFormat::R8Unorm,
        Format::Rg8Unorm => MTLPixelFormat::RG8Unorm,
        Format::Rgba8Unorm => MTLPixelFormat::RGBA8Unorm,
        Format::Rgba8Srgb => MTLPixelFormat::RGBA8Unorm_sRGB,
        Format::Bgra8Unorm => MTLPixelFormat::BGRA8Unorm,
        Format::Bgra8Srgb => MTLPixelFormat::BGRA8Unorm_sRGB,
        Format::R16Float => MTLPixelFormat::R16Float,
        Format::Rgba16Float => MTLPixelFormat::RGBA16Float,
        Format::R32Float => MTLPixelFormat::R32Float,
        Format::Rg32Float => MTLPixelFormat::RG32Float,
        Format::Rgba32Float => MTLPixelFormat::RGBA32Float,
        Format::R32Uint => MTLPixelFormat::R32Uint,
        Format::D32Float => MTLPixelFormat::Depth32Float,
        Format::Bc1Unorm => MTLPixelFormat::BC1_RGBA,
        Format::Bc1Srgb => MTLPixelFormat::BC1_RGBA_sRGB,
        Format::Bc3Unorm => MTLPixelFormat::BC3_RGBA,
        Format::Bc3Srgb => MTLPixelFormat::BC3_RGBA_sRGB,
        Format::Bc4Unorm => MTLPixelFormat::BC4_RUnorm,
        Format::Bc5Unorm => MTLPixelFormat::BC5_RGUnorm,
        Format::Astc4x4Unorm => MTLPixelFormat::ASTC_4x4_LDR,
        Format::Astc4x4Srgb => MTLPixelFormat::ASTC_4x4_sRGB,
        other => {
            return Err(RhiError::InvalidUsage(format!(
                "{other:?} is not supported on Metal"
            )));
        }
    })
}

pub(crate) fn vertex_format(format: VertexFormat) -> MTLVertexFormat {
    match format {
        VertexFormat::Float32 => MTLVertexFormat::Float,
        VertexFormat::Float32x2 => MTLVertexFormat::Float2,
        VertexFormat::Float32x3 => MTLVertexFormat::Float3,
        VertexFormat::Float32x4 => MTLVertexFormat::Float4,
        VertexFormat::Unorm8x4 => MTLVertexFormat::UChar4Normalized,
        VertexFormat::Uint32 => MTLVertexFormat::UInt,
        // Non-exhaustive for users of the RHI, not for this crate.
        #[allow(unreachable_patterns)]
        other => unimplemented!("{other:?} on Metal"),
    }
}

pub(crate) fn step_function(mode: VertexStepMode) -> MTLVertexStepFunction {
    match mode {
        VertexStepMode::Vertex => MTLVertexStepFunction::PerVertex,
        VertexStepMode::Instance => MTLVertexStepFunction::PerInstance,
    }
}

pub(crate) fn primitive(topology: PrimitiveTopology) -> MTLPrimitiveType {
    match topology {
        PrimitiveTopology::TriangleList => MTLPrimitiveType::Triangle,
        PrimitiveTopology::TriangleStrip => MTLPrimitiveType::TriangleStrip,
        PrimitiveTopology::LineList => MTLPrimitiveType::Line,
        PrimitiveTopology::PointList => MTLPrimitiveType::Point,
        // Non-exhaustive for users of the RHI, not for this crate.
        #[allow(unreachable_patterns)]
        other => unimplemented!("{other:?} on Metal"),
    }
}

pub(crate) fn topology_class(topology: PrimitiveTopology) -> MTLPrimitiveTopologyClass {
    match topology {
        PrimitiveTopology::TriangleList | PrimitiveTopology::TriangleStrip => {
            MTLPrimitiveTopologyClass::Triangle
        }
        PrimitiveTopology::LineList => MTLPrimitiveTopologyClass::Line,
        PrimitiveTopology::PointList => MTLPrimitiveTopologyClass::Point,
        // Non-exhaustive for users of the RHI, not for this crate.
        #[allow(unreachable_patterns)]
        other => unimplemented!("{other:?} on Metal"),
    }
}

pub(crate) fn cull_mode(mode: CullMode) -> MTLCullMode {
    match mode {
        CullMode::None => MTLCullMode::None,
        CullMode::Front => MTLCullMode::Front,
        CullMode::Back => MTLCullMode::Back,
    }
}

pub(crate) fn winding(face: FrontFace) -> MTLWinding {
    match face {
        FrontFace::CounterClockwise => MTLWinding::CounterClockwise,
        FrontFace::Clockwise => MTLWinding::Clockwise,
    }
}

pub(crate) fn compare(op: CompareOp) -> MTLCompareFunction {
    match op {
        CompareOp::Never => MTLCompareFunction::Never,
        CompareOp::Less => MTLCompareFunction::Less,
        CompareOp::Equal => MTLCompareFunction::Equal,
        CompareOp::LessOrEqual => MTLCompareFunction::LessEqual,
        CompareOp::Greater => MTLCompareFunction::Greater,
        CompareOp::NotEqual => MTLCompareFunction::NotEqual,
        CompareOp::GreaterOrEqual => MTLCompareFunction::GreaterEqual,
        CompareOp::Always => MTLCompareFunction::Always,
    }
}

/// Color and alpha blend factors (source, destination), as the other
/// backends use them.
pub(crate) fn blend_factors(mode: BlendMode) -> [MTLBlendFactor; 4] {
    let (src, dst) = match mode {
        BlendMode::Alpha => (
            MTLBlendFactor::SourceAlpha,
            MTLBlendFactor::OneMinusSourceAlpha,
        ),
        BlendMode::PremultipliedAlpha => (MTLBlendFactor::One, MTLBlendFactor::OneMinusSourceAlpha),
        BlendMode::Additive => (MTLBlendFactor::One, MTLBlendFactor::One),
        // Non-exhaustive for users of the RHI, not for this crate.
        #[allow(unreachable_patterns)]
        other => unimplemented!("{other:?} on Metal"),
    };
    let dst_alpha = if mode == BlendMode::Additive {
        MTLBlendFactor::One
    } else {
        MTLBlendFactor::OneMinusSourceAlpha
    };
    [src, dst, MTLBlendFactor::One, dst_alpha]
}

pub(crate) fn min_mag_filter(filter: Filter) -> MTLSamplerMinMagFilter {
    match filter {
        Filter::Nearest => MTLSamplerMinMagFilter::Nearest,
        Filter::Linear => MTLSamplerMinMagFilter::Linear,
    }
}

pub(crate) fn mip_filter(filter: Filter) -> MTLSamplerMipFilter {
    match filter {
        Filter::Nearest => MTLSamplerMipFilter::Nearest,
        Filter::Linear => MTLSamplerMipFilter::Linear,
    }
}

pub(crate) fn address_mode(mode: AddressMode) -> MTLSamplerAddressMode {
    match mode {
        AddressMode::Repeat => MTLSamplerAddressMode::Repeat,
        AddressMode::MirroredRepeat => MTLSamplerAddressMode::MirrorRepeat,
        AddressMode::ClampToEdge => MTLSamplerAddressMode::ClampToEdge,
        // Non-exhaustive for users of the RHI, not for this crate.
        #[allow(unreachable_patterns)]
        other => unimplemented!("{other:?} on Metal"),
    }
}
