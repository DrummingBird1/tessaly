use tessaly_math::Vec3;

use crate::{
    AlphaMode, AssetError, FORMAT_VERSION, SceneData, TextureFormat, import_gltf,
    import_gltf_slice, read_scene, write_scene,
};

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn png_2x2() -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 2, 2);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&[
                255, 0, 0, 255, 0, 255, 0, 255, //
                0, 0, 255, 255, 255, 255, 255, 255,
            ])
            .unwrap();
    }
    bytes
}

/// A quad mesh with two primitives (one with a textured material, one with
/// the default material), used by a child node and by a second root node.
fn test_gltf() -> String {
    let mut buffer = Vec::new();
    for p in [
        [0.0f32, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
    ] {
        buffer.extend(p.iter().flat_map(|f| f.to_le_bytes()));
    }
    for uv in [[0.0f32, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]] {
        buffer.extend(uv.iter().flat_map(|f| f.to_le_bytes()));
    }
    for i in [0u16, 1, 2, 0, 2, 3] {
        buffer.extend(i.to_le_bytes());
    }
    assert_eq!(buffer.len(), 92);
    format!(
        r#"{{
  "asset": {{ "version": "2.0" }},
  "buffers": [{{ "byteLength": 92, "uri": "data:application/octet-stream;base64,{buffer}" }}],
  "bufferViews": [
    {{ "buffer": 0, "byteOffset": 0, "byteLength": 48, "target": 34962 }},
    {{ "buffer": 0, "byteOffset": 48, "byteLength": 32, "target": 34962 }},
    {{ "buffer": 0, "byteOffset": 80, "byteLength": 12, "target": 34963 }}
  ],
  "accessors": [
    {{ "bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3", "min": [0, 0, 0], "max": [1, 1, 0] }},
    {{ "bufferView": 1, "componentType": 5126, "count": 4, "type": "VEC2" }},
    {{ "bufferView": 2, "componentType": 5123, "count": 6, "type": "SCALAR" }}
  ],
  "images": [{{ "uri": "data:image/png;base64,{image}", "name": "checker" }}],
  "textures": [{{ "source": 0 }}],
  "materials": [{{
    "name": "painted",
    "pbrMetallicRoughness": {{
      "baseColorFactor": [1, 0.5, 0.5, 1],
      "baseColorTexture": {{ "index": 0 }},
      "metallicFactor": 0,
      "roughnessFactor": 0.5
    }},
    "normalTexture": {{ "index": 0, "scale": 0.8 }},
    "emissiveFactor": [0.1, 0.2, 0.3],
    "alphaMode": "MASK",
    "alphaCutoff": 0.3,
    "doubleSided": true
  }}],
  "meshes": [{{
    "name": "quad",
    "primitives": [
      {{ "attributes": {{ "POSITION": 0, "TEXCOORD_0": 1 }}, "indices": 2, "material": 0 }},
      {{ "attributes": {{ "POSITION": 0, "TEXCOORD_0": 1 }}, "indices": 2 }}
    ]
  }}],
  "nodes": [
    {{ "name": "root", "translation": [0, 2, 0], "children": [1] }},
    {{ "name": "child", "mesh": 0, "rotation": [0, 0, 0.70710678, 0.70710678], "scale": [2, 2, 2] }},
    {{ "name": "second", "mesh": 0, "translation": [5, 0, 0] }}
  ],
  "scenes": [{{ "nodes": [0, 2] }}],
  "scene": 0
}}"#,
        buffer = base64(&buffer),
        image = base64(&png_2x2()),
    )
}

/// Writes the test glTF to a temporary file and imports it.
fn import_test_scene(name: &str) -> SceneData {
    let dir = std::env::temp_dir().join(format!("tessaly-assets-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.gltf"));
    std::fs::write(&path, test_gltf()).unwrap();
    let scene = import_gltf(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    scene
}

#[test]
fn imports_meshes_materials_textures_and_nodes() {
    let scene = import_test_scene("import");

    assert_eq!(scene.meshes.len(), 1, "the mesh is shared by two nodes");
    let mesh = &scene.meshes[0];
    assert_eq!(mesh.name, "quad");
    assert_eq!(mesh.vertices.len(), 8);
    assert_eq!(mesh.indices.len(), 12);
    assert_eq!(mesh.submeshes.len(), 2);
    assert_eq!(&mesh.indices[6..], &[4, 5, 6, 4, 6, 7]);
    assert_eq!(mesh.bounds.min, Vec3::ZERO);
    assert_eq!(mesh.bounds.max, Vec3::new(1.0, 1.0, 0.0));
    for v in &mesh.vertices {
        // Generated: the quad faces +Z, and u grows along +X.
        assert!(Vec3::from(v.normal).abs_diff_eq(Vec3::Z, 1e-6));
        assert!(Vec3::from_slice(&v.tangent[..3]).abs_diff_eq(Vec3::X, 1e-6));
    }

    assert_eq!(scene.materials.len(), 2, "the textured one and the default");
    let painted = &scene.materials[mesh.submeshes[0].material as usize];
    assert_eq!(painted.name, "painted");
    assert_eq!(painted.base_color, [1.0, 0.5, 0.5, 1.0]);
    assert_eq!((painted.metallic, painted.roughness), (0.0, 0.5));
    assert_eq!(painted.emissive, [0.1, 0.2, 0.3]);
    assert_eq!(painted.normal_scale, 0.8);
    assert_eq!(painted.alpha_mode, AlphaMode::Mask(0.3));
    assert!(painted.double_sided);
    let default = &scene.materials[mesh.submeshes[1].material as usize];
    assert_eq!(default.base_color, [1.0; 4]);
    assert_eq!(default.alpha_mode, AlphaMode::Opaque);

    // The image is used as sRGB color and as linear normals: two textures.
    assert_eq!(scene.textures.len(), 2);
    let color = &scene.textures[painted.base_color_texture.unwrap() as usize];
    let normals = &scene.textures[painted.normal_texture.unwrap() as usize];
    assert_eq!(color.format, TextureFormat::Rgba8Srgb);
    assert_eq!(normals.format, TextureFormat::Rgba8Unorm);
    assert_eq!((color.width, color.height, color.mips.len()), (2, 2, 2));
    assert_eq!(&color.mips[0][..4], &[255, 0, 0, 255]);
    assert_eq!(color.name, "checker");

    let names: Vec<&str> = scene.nodes.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, ["root", "child", "second"]);
    assert_eq!(scene.nodes[1].parent, Some(0));
    assert_eq!(scene.nodes[2].parent, None);

    // child: scale 2, rotate 90° about Z, then the root's +2 in y.
    // second: +5 in x.
    let bounds = scene.bounds();
    assert!(bounds.min.abs_diff_eq(Vec3::new(-2.0, 0.0, 0.0), 1e-5));
    assert!(bounds.max.abs_diff_eq(Vec3::new(6.0, 4.0, 0.0), 1e-5));
}

#[test]
fn cooked_round_trip() {
    let scene = import_test_scene("round_trip");
    let bytes = write_scene(&scene);
    assert_eq!(&bytes[..4], b"TSCN");
    assert_eq!(read_scene(&bytes).unwrap(), scene);
}

#[test]
fn rejects_corrupt_cooked_data() {
    let scene = import_test_scene("corrupt");
    let bytes = write_scene(&scene);

    // Every truncation is an error, never a panic.
    for len in 0..bytes.len() {
        assert!(
            matches!(read_scene(&bytes[..len]), Err(AssetError::InvalidCooked(_))),
            "a prefix of {len} bytes was accepted"
        );
    }

    let mut wrong_version = bytes.clone();
    wrong_version[4..8].copy_from_slice(&(FORMAT_VERSION + 1).to_le_bytes());
    let err = read_scene(&wrong_version).unwrap_err().to_string();
    assert!(err.contains("format version"), "{err}");

    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(read_scene(&trailing).is_err());

    // Flipping any single byte must not panic (it may still parse, for
    // example inside a float).
    for i in 0..bytes.len() {
        let mut corrupt = bytes.clone();
        corrupt[i] ^= 0xff;
        let _ = read_scene(&corrupt);
    }
}

#[test]
fn rejects_bad_gltf() {
    assert!(matches!(
        import_gltf_slice(b"not json"),
        Err(AssetError::Gltf(_))
    ));
}
