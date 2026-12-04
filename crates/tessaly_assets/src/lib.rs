//! Asset pipeline (ADR 0012): import source assets, cook them into the
//! runtime format, and load cooked data.
//!
//! - [`import_gltf`] reads a glTF 2.0 file into a [`SceneData`]: meshes with
//!   normals and tangents (generated when the file has none), PBR materials,
//!   textures with full mip chains, the node hierarchy and the animations
//!   of the nodes.
//! - [`write_scene`] and [`read_scene`] convert a [`SceneData`] to and from
//!   the cooked binary format. The `tessaly-cook` tool (the `tessaly_cook`
//!   app) does both steps from the command line and compresses textures on
//!   the GPU.
//!
//! Cooked textures are KTX2 files ([`write_ktx2`], [`read_ktx2`]) in
//! uncompressed RGBA8 or in the block-compressed formats of
//! [`TextureFormat`]: BC on desktop GPUs, ASTC on mobile ones.
//!
//! [`shapes`] builds simple meshes in code.
//!
//! ```
//! use tessaly_assets::{MaterialData, SceneData, read_scene, shapes, write_scene};
//!
//! // A scene with one sphere, built in code instead of imported.
//! let scene = SceneData {
//!     meshes: vec![shapes::sphere(16, 32, 0)],
//!     materials: vec![MaterialData::default()],
//!     ..SceneData::default()
//! };
//! // Cook it and load it back, as a game loads a `.tscene` file.
//! let cooked = write_scene(&scene);
//! assert_eq!(read_scene(&cooked)?, scene);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod cooked;
mod data;
mod error;
mod gltf_import;
mod ktx2;
mod process;
pub mod shapes;

pub use cooked::{FORMAT_VERSION, read_scene, write_scene};
pub use data::{
    AlphaMode, AnimatedProperty, AnimationData, ChannelData, Interpolation, MaterialData, MeshData,
    NodeData, SceneData, SkinData, SkinWeights, Submesh, TextureData, TextureFormat, Vertex,
};
#[allow(deprecated)]
pub use error::AssetError;
pub use error::{Error, Result};
pub use gltf_import::{import_gltf, import_gltf_slice};
pub use ktx2::{read_ktx2, write_ktx2};
pub use process::{generate_mips, generate_normals, generate_tangents};

#[cfg(test)]
mod tests;
