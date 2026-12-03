//! Asset pipeline (ADR 0012): import source assets, cook them into the
//! runtime format, and load cooked data.
//!
//! - [`import_gltf`] reads a glTF 2.0 file into a [`SceneData`]: meshes with
//!   normals and tangents (generated when the file has none), PBR materials,
//!   textures with full mip chains, and the node hierarchy.
//! - [`write_scene`] and [`read_scene`] convert a [`SceneData`] to and from
//!   the cooked binary format; `tessaly-cook` does both steps from the
//!   command line.
//!
//! Textures are stored as uncompressed RGBA8 for now. KTX2 containers with
//! BCn (desktop) and ASTC (mobile) compression follow in a later M2 step.

mod cooked;
mod data;
mod error;
mod gltf_import;
mod process;

pub use cooked::{FORMAT_VERSION, read_scene, write_scene};
pub use data::{
    AlphaMode, MaterialData, MeshData, NodeData, SceneData, Submesh, TextureData, TextureFormat,
    Vertex,
};
pub use error::{AssetError, Result};
pub use gltf_import::{import_gltf, import_gltf_slice};
pub use process::{generate_mips, generate_normals, generate_tangents};

#[cfg(test)]
mod tests;
