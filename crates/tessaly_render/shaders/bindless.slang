// Bindless resources shared by every Tessaly shader.
//
// The device binds one descriptor set with three unbounded arrays. Shaders
// receive indices into them through push constants; see
// `tessaly_rhi::Device::texture_index` and friends.

[[vk::binding(0, 0)]] Texture2D g_textures[];
[[vk::binding(1, 0)]] SamplerState g_samplers[];
[[vk::binding(2, 0)]] ByteAddressBuffer g_buffers[];
// The same storage buffers, writable. Use with buffers the pass declares as
// `Access::ShaderWrite`.
[[vk::binding(2, 0)]] RWByteAddressBuffer g_rw_buffers[];

/// Samples a bindless texture with a bindless sampler.
float4 sample_texture(uint texture, uint sampler, float2 uv)
{
    return g_textures[NonUniformResourceIndex(texture)]
        .Sample(g_samplers[NonUniformResourceIndex(sampler)], uv);
}
