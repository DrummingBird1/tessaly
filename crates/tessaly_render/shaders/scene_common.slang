// Data shared by the scene shaders (`pbr.slang`, `shadow.slang`). Matches
// `tessaly_render::scene`, which writes it.

#include "bindless.slang"

static const uint NO_TEXTURE = 0xffffffff;
static const uint CASCADES = 4;

// Per-frame data, stored in a ring buffer. Matrices are stored as four
// columns, so their layout in the buffer does not depend on the compiler's
// matrix layout rules.
struct FrameData
{
    float4 view_projection[4];
    float4 camera_position;
    float4 sun_direction;  // towards the sun, normalized
    float4 sun_radiance;   // linear RGB
    float4 sky_color;      // ambient light from above
    float4 ground_color;   // ambient light from below
    float4 camera_forward; // normalized view direction
    float4 cascade_splits; // far end of each cascade along camera_forward
    float4 cascade_texels; // world-space size of a shadow texel per cascade
    float4 shadow_params;  // x: 1 / atlas size, y: depth bias, z: normal bias in texels
    float4 cascades[CASCADES * 4]; // world to shadow clip space, per cascade
};

// One material (`GpuMaterial` in scene.rs).
struct Material
{
    float4 base_color;
    float4 emissive_normal_scale; // rgb: emissive, w: normal scale
    float4 params;                // metallic, roughness, occlusion strength, alpha cutoff (< 0: opaque)
    uint4 textures0;              // base color, metallic-roughness, normal, occlusion
    uint4 textures1;              // emissive, unused...
};

// Push constants of every scene draw.
struct Push
{
    float4x4 model;
    uint frame_buffer;
    uint frame_offset;
    uint material_buffer;
    uint material_index;
    uint sampler;
    uint extra0; // pbr: shadow atlas texture; shadow: cascade
    uint extra1; // pbr: shadow sampler
};
[[vk::push_constant]] ConstantBuffer<Push> pc;

FrameData frame_data()
{
    return g_buffers[NonUniformResourceIndex(pc.frame_buffer)].Load<FrameData>(pc.frame_offset);
}

Material material()
{
    return g_buffers[NonUniformResourceIndex(pc.material_buffer)].Load<Material>(pc.material_index * 80);
}

float4 transform(float4 columns[4], float4 v)
{
    return columns[0] * v.x + columns[1] * v.y + columns[2] * v.z + columns[3] * v.w;
}

float4 cascade_transform(FrameData frame, uint cascade, float4 v)
{
    uint c = cascade * 4;
    return frame.cascades[c] * v.x + frame.cascades[c + 1] * v.y + frame.cascades[c + 2] * v.z
        + frame.cascades[c + 3] * v.w;
}

float4 sample_or(uint texture, float2 uv, float4 fallback)
{
    if (texture == NO_TEXTURE)
        return fallback;
    return sample_texture(texture, pc.sampler, uv);
}
