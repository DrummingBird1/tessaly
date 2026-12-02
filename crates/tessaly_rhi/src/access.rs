//! Resource access states and barriers.

use crate::handle::{Buffer, Texture};

/// How a resource is used at a point in a frame.
///
/// Barriers move a resource from one access to the next. Backends map each
/// access to pipeline stages, memory access and (for textures) a layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Access {
    /// No previous use; the contents may be discarded.
    Undefined,
    /// Written (and possibly read) as a color attachment.
    ColorAttachment,
    /// Written (and possibly read) as a depth attachment.
    DepthAttachment,
    /// Read-only depth testing.
    DepthRead,
    /// Read by shaders: a sampled texture, or a uniform or storage buffer.
    ShaderRead,
    /// Read and written by shaders as a storage resource.
    ShaderWrite,
    /// Source of a copy.
    TransferSrc,
    /// Destination of a copy.
    TransferDst,
    /// Read as a vertex buffer.
    VertexBuffer,
    /// Read as an index buffer.
    IndexBuffer,
    /// Presented to a window.
    Present,
}

impl Access {
    /// Whether the GPU writes the resource in this access.
    pub fn is_write(self) -> bool {
        matches!(
            self,
            Self::ColorAttachment | Self::DepthAttachment | Self::ShaderWrite | Self::TransferDst
        )
    }

    /// Whether the access needs a barrier when it follows `previous`.
    ///
    /// A barrier is needed when the access changes, and between two writes,
    /// which must not overlap. Two identical reads need no barrier.
    pub fn needs_barrier_after(self, previous: Access) -> bool {
        previous != self || self.is_write()
    }
}

/// A transition of a texture from one access to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureBarrier {
    /// The texture.
    pub texture: Texture,
    /// The access before the barrier.
    pub before: Access,
    /// The access after the barrier.
    pub after: Access,
}

/// A transition of a buffer from one access to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferBarrier {
    /// The buffer.
    pub buffer: Buffer,
    /// The access before the barrier.
    pub before: Access,
    /// The access after the barrier.
    pub after: Access,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn barrier_rules() {
        assert!(!Access::ShaderRead.needs_barrier_after(Access::ShaderRead));
        assert!(Access::ShaderRead.needs_barrier_after(Access::ColorAttachment));
        assert!(Access::ColorAttachment.needs_barrier_after(Access::ColorAttachment));
        assert!(Access::Present.needs_barrier_after(Access::ColorAttachment));
    }
}
