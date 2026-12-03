// Physically based shading of cooked scenes: the glTF metallic-roughness
// model with a directional sun and hemisphere ambient light, written to an
// HDR target. Matches `tessaly_render::scene`.

#include "bindless.slang"

static const uint NO_TEXTURE = 0xffffffff;
static const float PI = 3.14159265;

// Per-frame data, stored in a ring buffer (`FrameData` in scene.rs).
struct FrameData
{
    // The view-projection matrix as four columns, so its layout in the
    // buffer does not depend on the compiler's matrix layout rules.
    float4 view_projection[4];
    float4 camera_position;
    float4 sun_direction; // towards the sun, normalized
    float4 sun_radiance;  // linear RGB
    float4 sky_color;     // ambient light from above
    float4 ground_color;  // ambient light from below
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

struct Push
{
    float4x4 model;
    uint frame_buffer;
    uint frame_offset;
    uint material_buffer;
    uint material_index;
    uint sampler;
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

struct VsIn
{
    float3 position : POSITION;
    float3 normal : NORMAL;
    float4 tangent : TANGENT;
    float2 uv : TEXCOORD0;
};

struct VsOut
{
    float4 position : SV_Position;
    float3 world_position : POSITION1;
    float3 normal : NORMAL;
    float4 tangent : TANGENT;
    float2 uv : TEXCOORD0;
};

[shader("vertex")]
VsOut vs_main(VsIn input)
{
    FrameData frame = frame_data();
    float4 world = mul(pc.model, float4(input.position, 1.0));
    // `pc.model[i]` is row i of the model matrix. The upper-left 3x3 part
    // transforms directions; its cofactor matrix (rows are cross products of
    // the rows) is det * inverse-transpose, which transforms normals
    // correctly under non-uniform scale.
    float3 r0 = pc.model[0].xyz;
    float3 r1 = pc.model[1].xyz;
    float3 r2 = pc.model[2].xyz;
    float3x3 linear_part = float3x3(r0, r1, r2);
    float3x3 cofactor = float3x3(cross(r1, r2), cross(r2, r0), cross(r0, r1));

    VsOut output;
    output.position = frame.view_projection[0] * world.x + frame.view_projection[1] * world.y
        + frame.view_projection[2] * world.z + frame.view_projection[3] * world.w;
    output.world_position = world.xyz;
    output.normal = mul(cofactor, input.normal);
    output.tangent = float4(mul(linear_part, input.tangent.xyz), input.tangent.w);
    output.uv = input.uv;
    return output;
}

float4 sample_or(uint texture, float2 uv, float4 fallback)
{
    if (texture == NO_TEXTURE)
        return fallback;
    return sample_texture(texture, pc.sampler, uv);
}

// GGX normal distribution.
float distribution_ggx(float n_dot_h, float alpha)
{
    float a2 = alpha * alpha;
    float d = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    return a2 / (PI * d * d);
}

// Height-correlated Smith visibility (includes the 1 / (4 n.l n.v) term).
float visibility_smith(float n_dot_l, float n_dot_v, float alpha)
{
    float a2 = alpha * alpha;
    float gv = n_dot_l * sqrt(n_dot_v * n_dot_v * (1.0 - a2) + a2);
    float gl = n_dot_v * sqrt(n_dot_l * n_dot_l * (1.0 - a2) + a2);
    return 0.5 / max(gv + gl, 1e-5);
}

float3 fresnel_schlick(float3 f0, float v_dot_h)
{
    return f0 + (1.0 - f0) * pow(1.0 - v_dot_h, 5.0);
}

// Analytic approximation of the split-sum environment BRDF (Karis).
float3 env_brdf_approx(float3 f0, float roughness, float n_dot_v)
{
    const float4 c0 = float4(-1.0, -0.0275, -0.572, 0.022);
    const float4 c1 = float4(1.0, 0.0425, 1.04, -0.04);
    float4 r = roughness * c0 + c1;
    float a004 = min(r.x * r.x, exp2(-9.28 * n_dot_v)) * r.x + r.y;
    float2 ab = float2(-1.04, 1.04) * a004 + r.zw;
    return f0 * ab.x + ab.y;
}

[shader("fragment")]
float4 fs_main(VsOut input, bool front_facing : SV_IsFrontFace) : SV_Target
{
    FrameData frame = frame_data();
    Material m = material();

    float4 base = m.base_color * sample_or(m.textures0.x, input.uv, float4(1.0, 1.0, 1.0, 1.0));
    if (m.params.w >= 0.0 && base.a < m.params.w)
        discard;

    float4 mr = sample_or(m.textures0.y, input.uv, float4(1.0, 1.0, 1.0, 1.0));
    float metallic = saturate(m.params.x * mr.b);
    float roughness = clamp(m.params.y * mr.g, 0.045, 1.0);
    float occlusion = lerp(1.0, sample_or(m.textures0.w, input.uv, float4(1.0, 1.0, 1.0, 1.0)).r, m.params.z);
    float3 emissive = m.emissive_normal_scale.rgb * sample_or(m.textures1.x, input.uv, float4(1.0, 1.0, 1.0, 1.0)).rgb;

    float3 n = normalize(input.normal);
    if (!front_facing)
        n = -n;
    if (m.textures0.z != NO_TEXTURE)
    {
        float3 t = normalize(input.tangent.xyz - n * dot(n, input.tangent.xyz));
        float3 b = cross(n, t) * input.tangent.w;
        float3 tn = sample_texture(m.textures0.z, pc.sampler, input.uv).xyz * 2.0 - 1.0;
        tn.xy *= m.emissive_normal_scale.w;
        n = normalize(t * tn.x + b * tn.y + n * tn.z);
    }

    float3 v = normalize(frame.camera_position.xyz - input.world_position);
    float3 l = frame.sun_direction.xyz;
    float3 h = normalize(v + l);
    float n_dot_v = max(dot(n, v), 1e-4);
    float n_dot_l = saturate(dot(n, l));
    float n_dot_h = saturate(dot(n, h));
    float v_dot_h = saturate(dot(v, h));

    float3 f0 = lerp(float3(0.04, 0.04, 0.04), base.rgb, metallic);
    float3 diffuse_color = base.rgb * (1.0 - metallic);
    float alpha = roughness * roughness;

    float3 f = fresnel_schlick(f0, v_dot_h);
    float3 specular = f * distribution_ggx(n_dot_h, alpha) * visibility_smith(n_dot_l, n_dot_v, alpha);
    float3 diffuse = (1.0 - f) * diffuse_color / PI;
    float3 color = (diffuse + specular) * frame.sun_radiance.rgb * n_dot_l;

    float3 ambient = lerp(frame.ground_color.rgb, frame.sky_color.rgb, n.y * 0.5 + 0.5);
    color += ambient * (diffuse_color + env_brdf_approx(f0, roughness, n_dot_v)) * occlusion;
    color += emissive;
    return float4(color, base.a);
}
