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
    return g_buffers[frame.cluster_info.x].Load<Light>(frame.cluster_info.y + index * 64);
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

// The frame and material data are the same for every pixel of a draw. On
// Direct3D 12 they are read as constant buffers when they fit: reading them
// from a raw buffer view made NVIDIA's driver load them for every pixel,
// which made Sponza's scene pass about 12% slower than on Vulkan.
FrameData frame_data()
{
#if defined(TESSALY_TARGET_DXIL)
    if (in_uniform_window(pc.frame_offset, 512))
    {
        uint buffer = pc.frame_buffer;
        uint offset = pc.frame_offset;
        FrameData frame;
        [ForceUnroll]
        for (uint i = 0; i < 4; i++)
            frame.view_projection[i] = uniform_row(buffer, offset + i * 16);
        frame.camera_position = uniform_row(buffer, offset + 64);
        frame.sun_direction = uniform_row(buffer, offset + 80);
        frame.sun_radiance = uniform_row(buffer, offset + 96);
        frame.sky_color = uniform_row(buffer, offset + 112);
        frame.ground_color = uniform_row(buffer, offset + 128);
        frame.camera_forward = uniform_row(buffer, offset + 144);
        frame.cascade_splits = uniform_row(buffer, offset + 160);
        frame.cascade_texels = uniform_row(buffer, offset + 176);
        frame.shadow_params = uniform_row(buffer, offset + 192);
        [ForceUnroll]
        for (uint i = 0; i < CASCADES * 4; i++)
            frame.cascades[i] = uniform_row(buffer, offset + 208 + i * 16);
        frame.cluster_params = uniform_row(buffer, offset + 464);
        frame.cluster_screen = uniform_row(buffer, offset + 480);
        frame.cluster_info = asuint(uniform_row(buffer, offset + 496));
        return frame;
    }
#endif
    return g_buffers[pc.frame_buffer].Load<FrameData>(pc.frame_offset);
}

Material material()
{
    uint offset = pc.material_index * 80;
#if defined(TESSALY_TARGET_DXIL)
    if (in_uniform_window(offset, 80))
    {
        uint buffer = pc.material_buffer;
        Material m;
        m.base_color = uniform_row(buffer, offset);
        m.emissive_normal_scale = uniform_row(buffer, offset + 16);
        m.params = uniform_row(buffer, offset + 32);
        m.textures0 = asuint(uniform_row(buffer, offset + 48));
        m.textures1 = asuint(uniform_row(buffer, offset + 64));
        return m;
    }
#endif
    return g_buffers[pc.material_buffer].Load<Material>(offset);
}

float4 transform(float4 columns[4], float4 v)
{
    return columns[0] * v.x + columns[1] * v.y + columns[2] * v.z + columns[3] * v.w;
}

// Transforms `v` to the clip space of shadow cascade `cascade`. The matrix
// is read from the frame data here, not from `FrameData::cascades`: indexing
// that array made every pixel load all four matrices, 64 values, and on
// Direct3D 12 those loads cost more than on Vulkan. It is read through
// `g_buffers` on every backend, as the cascade differs between pixels: on
// Direct3D 12, reading the constant buffer view at such an address lost the
// device on WARP.
float4 cascade_transform(uint cascade, float4 v)
{
    ByteAddressBuffer frame = g_buffers[pc.frame_buffer];
    uint offset = pc.frame_offset + 208 + cascade * 64;
    return frame.Load<float4>(offset) * v.x + frame.Load<float4>(offset + 16) * v.y
        + frame.Load<float4>(offset + 32) * v.z + frame.Load<float4>(offset + 48) * v.w;
}

float4 sample_or(uint texture, float2 uv, float4 fallback)
{
    if (texture == NO_TEXTURE)
        return fallback;
    return sample_texture(texture, pc.sampler, uv);
}
