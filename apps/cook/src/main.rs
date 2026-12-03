//! Cooks a glTF file into Tessaly's runtime scene format.
//!
//! ```text
//! cargo run -p tessaly_cook -- scene.gltf scene.tscene [--target desktop|mobile|none]
//! ```
//!
//! With `--target desktop` (the default) textures are compressed to BC
//! formats, and with `--target mobile` to ASTC 4x4. Both compress on the GPU,
//! which needs a Vulkan 1.3 device (any desktop GPU can encode ASTC, even if
//! it cannot sample it). `--target none` keeps textures uncompressed and needs
//! no GPU.

use std::process::ExitCode;

use tessaly_render::encode::{CookTarget, encode_scene};
use tessaly_rhi_vulkan::{ContextDesc, VulkanDevice};

const USAGE: &str =
    "usage: tessaly-cook <input.gltf|input.glb> <output.tscene> [--target desktop|mobile|none]";

fn parse_args(args: &[String]) -> Option<(&str, &str, CookTarget)> {
    let mut target = CookTarget::Desktop;
    let mut paths = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--target" {
            target = match iter.next()?.as_str() {
                "desktop" => CookTarget::Desktop,
                "mobile" => CookTarget::Mobile,
                "none" => CookTarget::Uncompressed,
                _ => return None,
            };
        } else {
            paths.push(arg.as_str());
        }
    }
    match paths.as_slice() {
        [input, output] => Some((input, output, target)),
        _ => None,
    }
}

fn main() -> ExitCode {
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("warn,vulkan=error"),
    )
    .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((input, output, target)) = parse_args(&args) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let mut scene = match tessaly_assets::import_gltf(input) {
        Ok(scene) => scene,
        Err(err) => {
            eprintln!("{input}: {err}");
            return ExitCode::FAILURE;
        }
    };
    if target != CookTarget::Uncompressed {
        let desc = ContextDesc {
            app_name: "tessaly-cook".to_owned(),
            ..ContextDesc::default()
        };
        let mut device = match VulkanDevice::new_headless(&desc) {
            Ok(device) => device,
            Err(err) => {
                eprintln!("texture compression needs a Vulkan 1.3 GPU ({err}); use --target none");
                return ExitCode::FAILURE;
            }
        };
        if let Err(err) = encode_scene(&mut device, &mut scene, target) {
            eprintln!("{input}: compressing textures failed: {err}");
            return ExitCode::FAILURE;
        }
    }
    let bytes = tessaly_assets::write_scene(&scene);
    if let Err(err) = std::fs::write(output, &bytes) {
        eprintln!("{output}: {err}");
        return ExitCode::FAILURE;
    }
    let vertices: usize = scene.meshes.iter().map(|m| m.vertices.len()).sum();
    let triangles: usize = scene.meshes.iter().map(|m| m.indices.len() / 3).sum();
    let formats: std::collections::BTreeSet<String> = scene
        .textures
        .iter()
        .map(|t| format!("{:?}", t.format))
        .collect();
    println!(
        "{output}: {} nodes, {} meshes ({vertices} vertices, {triangles} triangles), {} materials, {} textures ({}), {} animations, {} bytes",
        scene.nodes.len(),
        scene.meshes.len(),
        scene.materials.len(),
        scene.textures.len(),
        formats.into_iter().collect::<Vec<_>>().join(", "),
        scene.animations.len(),
        bytes.len()
    );
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn parses_paths_and_target() {
        let a = args(&["in.gltf", "out.tscene"]);
        assert_eq!(
            parse_args(&a),
            Some(("in.gltf", "out.tscene", CookTarget::Desktop))
        );
        let a = args(&["--target", "none", "in.gltf", "out.tscene"]);
        assert_eq!(
            parse_args(&a),
            Some(("in.gltf", "out.tscene", CookTarget::Uncompressed))
        );
        let a = args(&["in.gltf", "out.tscene", "--target", "mobile"]);
        assert_eq!(
            parse_args(&a),
            Some(("in.gltf", "out.tscene", CookTarget::Mobile))
        );
        assert_eq!(parse_args(&args(&["in.gltf"])), None);
        assert_eq!(parse_args(&args(&["a", "b", "--target", "console"])), None);
    }
}
