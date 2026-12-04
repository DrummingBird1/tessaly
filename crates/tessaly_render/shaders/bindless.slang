// Bindless resources shared by every Tessaly shader.
//
// The device binds one descriptor set with three unbounded arrays. Shaders
// receive indices into them through push constants; see
// `tessaly_rhi::Device::texture_index` and friends.

// Direct3D 12 binds the same arrays as unbounded descriptor tables, one
// register space each; push constants are root constants at b0.
[[vk::binding(0, 0)]] Texture2D g_textures[] : register(t0, space1);
[[vk::binding(1, 0)]] SamplerState g_samplers[] : register(s0, space2);
[[vk::binding(2, 0)]] ByteAddressBuffer g_buffers[] : register(t0, space3);
// The same storage buffers, writable. Use with buffers the pass declares as
// `Access::ShaderWrite`.
[[vk::binding(2, 0)]] RWByteAddressBuffer g_rw_buffers[] : register(u0, space4);

/// Samples a bindless texture with a bindless sampler.
float4 sample_texture(uint texture, uint sampler, float2 uv)
{
    return g_textures[NonUniformResourceIndex(texture)]
        .Sample(g_samplers[NonUniformResourceIndex(sampler)], uv);
}
