//! Descriptions of resources and pipelines.

use bitflags::bitflags;

use crate::format::Format;

bitflags! {
    /// How a buffer may be used.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct BufferUsage: u32 {
        /// Vertex buffer.
        const VERTEX = 1 << 0;
        /// Index buffer.
        const INDEX = 1 << 1;
        /// Uniform buffer.
        const UNIFORM = 1 << 2;
        /// Storage buffer, reachable from shaders through its bindless index.
        const STORAGE = 1 << 3;
        /// Source of copies.
        const TRANSFER_SRC = 1 << 4;
        /// Destination of copies.
        const TRANSFER_DST = 1 << 5;
    }
}

bitflags! {
    /// How a texture may be used.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct TextureUsage: u32 {
        /// Sampled in shaders, reachable through its bindless index.
        const SAMPLED = 1 << 0;
        /// Read and written by shaders as a storage image.
        const STORAGE = 1 << 1;
        /// Color attachment of a render pass.
        const COLOR_ATTACHMENT = 1 << 2;
        /// Depth attachment of a render pass.
        const DEPTH_ATTACHMENT = 1 << 3;
        /// Source of copies.
        const TRANSFER_SRC = 1 << 4;
        /// Destination of copies.
        const TRANSFER_DST = 1 << 5;
    }
}

/// Where a resource's memory lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemoryLocation {
    /// Fast GPU memory that the CPU cannot access directly.
    GpuOnly,
    /// Memory the CPU writes and the GPU reads, such as per-frame constants.
    CpuToGpu,
    /// Memory the GPU writes and the CPU reads back.
    GpuToCpu,
}

/// Description of a buffer, made with [`BufferDesc::new`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct BufferDesc {
    /// Size in bytes. Must not be zero.
    pub size: u64,
    /// Allowed uses.
    pub usage: BufferUsage,
    /// Where the memory lives.
    pub memory: MemoryLocation,
}

impl BufferDesc {
    /// A buffer of `size` bytes for `usage` in `memory`.
    pub const fn new(size: u64, usage: BufferUsage, memory: MemoryLocation) -> Self {
        Self {
            size,
            usage,
            memory,
        }
    }
}

/// Description of a 2D texture, made with [`TextureDesc::new_2d`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct TextureDesc {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Number of mip levels, at least 1.
    pub mip_levels: u32,
    /// Pixel format.
    pub format: Format,
    /// Allowed uses.
    pub usage: TextureUsage,
}

impl TextureDesc {
    /// A texture with one mip level.
    pub fn new_2d(width: u32, height: u32, format: Format, usage: TextureUsage) -> Self {
        Self {
            width,
            height,
            mip_levels: 1,
            format,
            usage,
        }
    }

    /// The same texture with `mip_levels` levels.
    #[must_use]
    pub fn with_mip_levels(mut self, mip_levels: u32) -> Self {
        self.mip_levels = mip_levels;
        self
    }
}

/// Texture filtering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Filter {
    /// Nearest texel.
    Nearest,
    /// Linear interpolation.
    Linear,
}

/// What happens to texture coordinates outside `[0, 1]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AddressMode {
    /// Tile the texture.
    Repeat,
    /// Tile the texture, mirroring every other tile.
    MirroredRepeat,
    /// Use the edge texel.
    ClampToEdge,
}

/// Description of a sampler: one of the constants, or made with
/// [`SamplerDesc::new`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct SamplerDesc {
    /// Filter when the texture is magnified.
    pub mag_filter: Filter,
    /// Filter when the texture is minified.
    pub min_filter: Filter,
    /// Filter between mip levels.
    pub mip_filter: Filter,
    /// Addressing in every direction.
    pub address_mode: AddressMode,
}

impl SamplerDesc {
    /// A sampler that filters with `filter` everywhere, between mip levels
    /// too, and addresses with `address_mode`.
    pub const fn new(filter: Filter, address_mode: AddressMode) -> Self {
        Self {
            mag_filter: filter,
            min_filter: filter,
            mip_filter: filter,
            address_mode,
        }
    }

    /// Trilinear filtering with repeating coordinates.
    pub const LINEAR_REPEAT: Self = Self {
        mag_filter: Filter::Linear,
        min_filter: Filter::Linear,
        mip_filter: Filter::Linear,
        address_mode: AddressMode::Repeat,
    };

    /// Nearest-texel filtering with clamped coordinates.
    pub const NEAREST_CLAMP: Self = Self {
        mag_filter: Filter::Nearest,
        min_filter: Filter::Nearest,
        mip_filter: Filter::Nearest,
        address_mode: AddressMode::ClampToEdge,
    };
}

/// One shader source file compiled for every backend.
///
/// Each backend reads its own format: Vulkan the SPIR-V module, Direct3D 12
/// the DXIL of the entry point, Metal the MSL source. A format the module
/// was not compiled to is empty, and a backend that needs it reports an
/// error when a pipeline is created. `tessaly_render::include_shader!`
/// builds modules from the files `tessaly-shaderc` writes.
#[derive(Clone, Copy, Debug, Default)]
pub struct ShaderModule<'a> {
    /// SPIR-V with every entry point of the source.
    pub spirv: &'a [u8],
    /// DXIL, one blob per entry point, as `(entry point, code)`.
    pub dxil: &'a [(&'a str, &'a [u8])],
    /// Metal Shading Language source with every entry point.
    pub msl: &'a str,
}

impl<'a> ShaderModule<'a> {
    /// A module with SPIR-V only, which only the Vulkan backend can use.
    pub const fn spirv(spirv: &'a [u8]) -> Self {
        Self {
            spirv,
            dxil: &[],
            msl: "",
        }
    }

    /// The DXIL of one entry point, if the module has it.
    pub fn dxil(&self, entry_point: &str) -> Option<&'a [u8]> {
        self.dxil
            .iter()
            .find(|(name, _)| *name == entry_point)
            .map(|(_, code)| *code)
    }
}

/// Compiled shader code for one entry point.
#[derive(Clone, Copy, Debug)]
pub struct ShaderCode<'a> {
    /// The compiled module.
    pub module: ShaderModule<'a>,
    /// Name of the entry point.
    pub entry_point: &'a str,
}

impl<'a> ShaderCode<'a> {
    /// The entry point `entry_point` of `module`.
    pub const fn new(module: ShaderModule<'a>, entry_point: &'a str) -> Self {
        Self {
            module,
            entry_point,
        }
    }
}

/// Description of a compute pipeline. Like graphics pipelines, it uses the
/// device's bindless resources and push constants.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct ComputePipelineDesc<'a> {
    /// Debug name.
    pub label: &'a str,
    /// The compute shader.
    pub shader: ShaderCode<'a>,
}

impl<'a> ComputePipelineDesc<'a> {
    /// A pipeline named `label` that runs `shader`.
    pub const fn new(label: &'a str, shader: ShaderCode<'a>) -> Self {
        Self { label, shader }
    }
}

/// Format of one vertex attribute.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum VertexFormat {
    /// One `f32`.
    Float32,
    /// Two `f32`.
    Float32x2,
    /// Three `f32`.
    Float32x3,
    /// Four `f32`.
    Float32x4,
    /// Four `u8`, normalized to `[0, 1]`.
    Unorm8x4,
    /// One `u32`.
    Uint32,
}

impl VertexFormat {
    /// Size in bytes.
    pub fn size(self) -> u32 {
        match self {
            Self::Float32 | Self::Unorm8x4 | Self::Uint32 => 4,
            Self::Float32x2 => 8,
            Self::Float32x3 => 12,
            Self::Float32x4 => 16,
        }
    }
}

/// One attribute of a vertex buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VertexAttribute {
    /// Shader input location.
    pub location: u32,
    /// Format of the data.
    pub format: VertexFormat,
    /// Offset from the start of the vertex in bytes.
    pub offset: u32,
}

/// Whether a vertex buffer advances per vertex or per instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VertexStepMode {
    /// Advance per vertex.
    Vertex,
    /// Advance per instance.
    Instance,
}

/// Layout of one vertex buffer binding.
#[derive(Clone, Copy, Debug)]
pub struct VertexBufferLayout<'a> {
    /// Distance between consecutive elements in bytes.
    pub stride: u32,
    /// How the buffer advances.
    pub step_mode: VertexStepMode,
    /// The attributes read from this buffer.
    pub attributes: &'a [VertexAttribute],
}

/// How primitives are assembled from vertices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PrimitiveTopology {
    /// Every three vertices form a triangle.
    TriangleList,
    /// Each vertex after the second forms a triangle with the previous two.
    TriangleStrip,
    /// Every two vertices form a line.
    LineList,
    /// Every vertex is a point.
    PointList,
}

/// Which faces are culled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CullMode {
    /// No culling.
    None,
    /// Cull front faces.
    Front,
    /// Cull back faces.
    Back,
}

/// Winding order of front faces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FrontFace {
    /// Counter-clockwise triangles face the viewer.
    CounterClockwise,
    /// Clockwise triangles face the viewer.
    Clockwise,
}

/// Comparison used by depth testing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CompareOp {
    /// Never passes.
    Never,
    /// Passes if the new value is less.
    Less,
    /// Passes if the values are equal.
    Equal,
    /// Passes if the new value is less or equal.
    LessOrEqual,
    /// Passes if the new value is greater.
    Greater,
    /// Passes if the values differ.
    NotEqual,
    /// Passes if the new value is greater or equal.
    GreaterOrEqual,
    /// Always passes.
    Always,
}

/// Color blending.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BlendMode {
    /// `src * src.a + dst * (1 - src.a)`.
    Alpha,
    /// `src + dst * (1 - src.a)`, for premultiplied alpha.
    PremultipliedAlpha,
    /// `src + dst`.
    Additive,
}

/// One color output of a pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct ColorTarget {
    /// Format of the attachment.
    pub format: Format,
    /// Blending, or `None` to overwrite.
    pub blend: Option<BlendMode>,
}

impl ColorTarget {
    /// An output to `format`, blended with `blend` or overwritten.
    pub const fn new(format: Format, blend: Option<BlendMode>) -> Self {
        Self { format, blend }
    }
}

/// Depth testing and writing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct DepthState {
    /// Format of the depth attachment.
    pub format: Format,
    /// Whether passing fragments write their depth.
    pub write: bool,
    /// The depth test.
    pub compare: CompareOp,
}

impl DepthState {
    /// A depth test of `compare` on a `format` attachment, writing the
    /// depth of passing fragments if `write`.
    pub const fn new(format: Format, write: bool, compare: CompareOp) -> Self {
        Self {
            format,
            write,
            compare,
        }
    }
}

/// Description of a graphics pipeline, made with
/// [`GraphicsPipelineDesc::new`] and then changed field by field.
///
/// Every pipeline shares the device's bindless layout and accepts up to
/// [`PUSH_CONSTANT_SIZE`](crate::PUSH_CONSTANT_SIZE) bytes of push constants.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct GraphicsPipelineDesc<'a> {
    /// Debug name.
    pub label: &'a str,
    /// The vertex shader.
    pub vertex: ShaderCode<'a>,
    /// The fragment shader, or `None` for depth-only pipelines.
    pub fragment: Option<ShaderCode<'a>>,
    /// Vertex buffer bindings, in binding-slot order.
    pub vertex_buffers: &'a [VertexBufferLayout<'a>],
    /// Primitive assembly.
    pub topology: PrimitiveTopology,
    /// Face culling.
    pub cull_mode: CullMode,
    /// Winding of front faces.
    pub front_face: FrontFace,
    /// Color outputs.
    pub color_targets: &'a [ColorTarget],
    /// Depth testing, or `None` without a depth attachment.
    pub depth: Option<DepthState>,
}

impl<'a> GraphicsPipelineDesc<'a> {
    /// A pipeline named `label` with only a vertex shader: a triangle list
    /// without vertex buffers, culling, color outputs or depth, front faces
    /// counter-clockwise.
    pub const fn new(label: &'a str, vertex: ShaderCode<'a>) -> Self {
        Self {
            label,
            vertex,
            fragment: None,
            vertex_buffers: &[],
            topology: PrimitiveTopology::TriangleList,
            cull_mode: CullMode::None,
            front_face: FrontFace::CounterClockwise,
            color_targets: &[],
            depth: None,
        }
    }

    /// The same pipeline with a fragment shader.
    #[must_use]
    pub const fn with_fragment(mut self, fragment: ShaderCode<'a>) -> Self {
        self.fragment = Some(fragment);
        self
    }

    /// The same pipeline reading these vertex buffers.
    #[must_use]
    pub const fn with_vertex_buffers(
        mut self,
        vertex_buffers: &'a [VertexBufferLayout<'a>],
    ) -> Self {
        self.vertex_buffers = vertex_buffers;
        self
    }

    /// The same pipeline assembling `topology`.
    #[must_use]
    pub const fn with_topology(mut self, topology: PrimitiveTopology) -> Self {
        self.topology = topology;
        self
    }

    /// The same pipeline culling `cull_mode`.
    #[must_use]
    pub const fn with_cull_mode(mut self, cull_mode: CullMode) -> Self {
        self.cull_mode = cull_mode;
        self
    }

    /// The same pipeline with front faces wound `front_face`.
    #[must_use]
    pub const fn with_front_face(mut self, front_face: FrontFace) -> Self {
        self.front_face = front_face;
        self
    }

    /// The same pipeline writing these color outputs.
    #[must_use]
    pub const fn with_color_targets(mut self, color_targets: &'a [ColorTarget]) -> Self {
        self.color_targets = color_targets;
        self
    }

    /// The same pipeline with a depth test.
    #[must_use]
    pub const fn with_depth(mut self, depth: DepthState) -> Self {
        self.depth = Some(depth);
        self
    }
}
