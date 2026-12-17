# tessaly-cook

The asset cooker of [Tessaly](https://github.com/solvaris-studio/tessaly),
an open-source game and application engine written in Rust. It turns a
glTF scene into a cooked `.tscene` file that the engine loads quickly,
compressing the textures on the GPU for the target platform:

```sh
tessaly-cook scene.gltf scene.tscene                   # desktop GPUs: BC formats
tessaly-cook scene.gltf scene.tscene --target mobile   # phones: ASTC 4x4
tessaly-cook scene.gltf scene.tscene --target none     # uncompressed, no GPU needed
```

Chapter 4 of the guide,
https://solvaris-studio.github.io/tessaly/guide/04-scenes-and-assets.html,
explains cooking.

Compressing textures needs a GPU with a Vulkan 1.3 driver (on macOS,
MoltenVK); `--target none` needs no GPU. On Windows it needs the Microsoft
Visual C++ Redistributable, which most PCs have already.

Tessaly is licensed under either of the MIT license (`LICENSE-MIT`) or the
Apache License 2.0 (`LICENSE-APACHE`), at your option.
`THIRD-PARTY-LICENSES.html` lists the licenses of the libraries built into
the program.
