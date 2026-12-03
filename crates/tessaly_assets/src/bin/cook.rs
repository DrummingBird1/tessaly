//! Cooks a glTF file into Tessaly's runtime scene format.
//!
//! ```text
//! cargo run -p tessaly_assets --bin tessaly-cook -- scene.gltf scene.tscene
//! ```

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, output] = args.as_slice() else {
        eprintln!("usage: tessaly-cook <input.gltf|input.glb> <output.tscene>");
        return ExitCode::from(2);
    };
    let scene = match tessaly_assets::import_gltf(input) {
        Ok(scene) => scene,
        Err(err) => {
            eprintln!("{input}: {err}");
            return ExitCode::FAILURE;
        }
    };
    let bytes = tessaly_assets::write_scene(&scene);
    if let Err(err) = std::fs::write(output, &bytes) {
        eprintln!("{output}: {err}");
        return ExitCode::FAILURE;
    }
    let vertices: usize = scene.meshes.iter().map(|m| m.vertices.len()).sum();
    let triangles: usize = scene.meshes.iter().map(|m| m.indices.len() / 3).sum();
    println!(
        "{output}: {} nodes, {} meshes ({vertices} vertices, {triangles} triangles), {} materials, {} textures, {} bytes",
        scene.nodes.len(),
        scene.meshes.len(),
        scene.materials.len(),
        scene.textures.len(),
        bytes.len()
    );
    ExitCode::SUCCESS
}
