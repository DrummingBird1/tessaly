// Bindless resources shared by every Tessaly shader.
//
// The device binds one descriptor set with three unbounded arrays. Shaders
// receive indices into them through push constants; see
// `tessaly_rhi::Device::texture_index` and friends.

// Marks an index into a bindless array that may differ between the
// threads of a wave, such as one read per vertex or per pixel. Indices from
// push constants, and data loaded with them, are the same for every thread
// of a draw and must not be marked: the marker made NVIDIA's Direct3D 12
// driver handle each index of a wave separately, which cost a third of the
// scene pass's time on Sponza. Metal needs no marker: its argument buffers are
// indexed the same way either way.
#if defined(TESSALY_TARGET_METAL)
#define NONUNIFORM(i) (i)
#else
#define NONUNIFORM(i) NonUniformResourceIndex(i)
#endif

#if defined(TESSALY_TARGET_METAL)
// Metal has no unbounded arrays outside argument buffers, so the arrays are
// fields of one argument buffer, with the sizes the other backends use.
struct Bindless
{
    Texture2D textures[16384];
    SamplerState samplers[1024];
    ByteAddressBuffer buffers[16384];
    RWByteAddressBuffer rw_buffers[16384];
};
ParameterBlock<Bindless> g_bindless;
#define g_textures g_bindless.textures
#define g_samplers g_bindless.samplers
#define g_buffers g_bindless.buffers
#define g_rw_buffers g_bindless.rw_buffers
#else
// Direct3D 12 binds the same arrays as unbounded descriptor tables, one
// register space each; push constants are root constants at b0.
[[vk::binding(0, 0)]] Texture2D g_textures[] : register(t0, space1);
[[vk::binding(1, 0)]] SamplerState g_samplers[] : register(s0, space2);
[[vk::binding(2, 0)]] ByteAddressBuffer g_buffers[] : register(t0, space3);
// The same storage buffers, writable. Use with buffers the pass declares as
// `Access::ShaderWrite`.
[[vk::binding(2, 0)]] RWByteAddressBuffer g_rw_buffers[] : register(u0, space4);
#endif

/// Samples a bindless texture with a bindless sampler.
float4 sample_texture(uint texture, uint sampler, float2 uv)
{
    return g_textures[texture]
        .Sample(g_samplers[sampler], uv);
}
