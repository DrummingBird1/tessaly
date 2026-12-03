// Data shared by the scene shaders (`pbr.slang`, `shadow.slang`,
// `light_culling.slang`). Matches `tessaly_render::scene` and
// `tessaly_render::lights`, which write it.

#include "bindless.slang"

static const uint NO_TEXTURE = 0xffffffff;
static const uint CASCADES = 4;

// The light cluster grid (`tessaly_render::lights`).
static const uint CLUSTERS_X = 16;
static const uint CLUSTERS_Y = 9;
static const uint CLUSTERS_Z = 24;
static const uint CLUSTER_COUNT = CLUSTERS_X * CLUSTERS_Y * CLUSTERS_Z;
static const uint MAX_LIGHTS_PER_CLUSTER = 63;
// Bytes per cluster: a count and MAX_LIGHTS_PER_CLUSTER indices.
static const uint CLUSTER_STRIDE = (1 + MAX_LIGHTS_PER_CLUSTER) * 4;

// A point or spot light (`Light::write_gpu` in lights.rs).
struct Light
{
    float4 position_range;       // world position, range
    float4 radiance;             // color times intensity
    float4 direction_scale;      // world direction the light shines in, spot scale
    float4 view_position_offset; // view position (z away from the camera), spot offset
};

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
    float4 cluster_params; // x, y: projection scale; z: depth slices per log unit; w: near plane
    float4 cluster_screen; // x, y: target size in pixels
    uint4 cluster_info;    // x: light buffer, y: byte offset of the lights, z: light count, w: cluster buffer
};

// The cluster containing a pixel at `view_depth` from the camera.
uint cluster_index(FrameData frame, float2 pixel, float view_depth)
{
    uint2 tile = min(uint2(pixel / frame.cluster_screen.xy * float2(CLUSTERS_X, CLUSTERS_Y)),
                     uint2(CLUSTERS_X - 1, CLUSTERS_Y - 1));
    float slice = floor(log(max(view_depth, 1e-6) / frame.cluster_params.w) * frame.cluster_params.z);
    uint z = uint(clamp(slice, 0.0, float(CLUSTERS_Z - 1)));
    return (z * CLUSTERS_Y + tile.y) * CLUSTERS_X + tile.x;
}

Light load_light(FrameData frame, uint index)
{
    return g_buffers[NonUniformResourceIndex(frame.cluster_info.x)].Load<Light>(frame.cluster_info.y + index * 64);
}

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
