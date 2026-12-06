// Physically based shading of cooked scenes: the glTF metallic-roughness
// model with a shadowed sun, clustered point and spot lights, and hemisphere
// ambient light, written to an HDR target. Matches `tessaly_render::scene`.

#include "scene_common.slang"

static const float PI = 3.14159265;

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
    output.position = transform(frame.view_projection, world);
    output.world_position = world.xyz;
    output.normal = mul(cofactor, input.normal);
    output.tangent = float4(mul(linear_part, input.tangent.xyz), input.tangent.w);
    output.uv = input.uv;
    return output;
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

// Fraction of the sun's light that reaches `position`, from the cascaded
// shadow atlas: 3x3 bilinear percentage-closer filtering.
float sun_shadow(FrameData frame, float3 position, float3 normal)
{
    if (pc.extra0 == NO_TEXTURE)
        return 1.0;
    float view_depth = dot(position - frame.camera_position.xyz, frame.camera_forward.xyz);
    // Unrolled, so the vectors are indexed with constants: an index known
    // only at run time would copy them to local memory for every pixel.
    uint cascade = CASCADES;
    float texel_size = 0.0;
    [ForceUnroll]
    for (uint i = 0; i < CASCADES; i++)
    {
        if (view_depth < frame.cascade_splits[i])
        {
            cascade = i;
            texel_size = frame.cascade_texels[i];
            break;
        }
    }
    if (cascade == CASCADES)
        return 1.0;

    // Moving the point along its normal by a few texels keeps surfaces from
    // shadowing themselves.
    float3 offset = normal * (frame.shadow_params.z * texel_size);
    float4 clip = cascade_transform(cascade, float4(position + offset, 1.0));
    float3 ndc = clip.xyz / clip.w;
    if (ndc.z >= 1.0)
        return 1.0;
    float receiver = ndc.z - frame.shadow_params.y;

    // Clip space is y-up and the atlas is stored top row first. Each cascade
    // fills one quadrant; stay two texels inside it so filtering never reads
    // a neighbor.
    float inv_size = frame.shadow_params.x;
    float2 uv = float2(ndc.x, -ndc.y) * 0.25 + 0.25;
    uv = clamp(uv, 2.0 * inv_size, 0.5 - 2.0 * inv_size);
    uv += float2(cascade & 1, cascade >> 1) * 0.5;

    Texture2D atlas = g_textures[pc.extra0];
    SamplerState point = g_samplers[pc.extra1];
    float2 texel = uv / inv_size - 0.5;
    float2 base = floor(texel);
    float2 f = texel - base;
    float lit = 0.0;
    for (int y = -1; y <= 1; y++)
    {
        for (int x = -1; x <= 1; x++)
        {
            // The four texels around the tap: (0,1), (1,1), (1,0), (0,0).
            float4 depths = atlas.GatherRed(point, (base + float2(x, y) + 1.0) * inv_size);
            float4 pass = step(receiver, depths);
            lit += lerp(lerp(pass.w, pass.z, f.x), lerp(pass.x, pass.y, f.x), f.y);
        }
    }
    return lit / 9.0;
}

// Light reflected towards `v` from a light in direction `l` with unit
// radiance: the diffuse and specular lobes times n.l.
float3 brdf(float3 n, float3 v, float3 l, float n_dot_v, float3 f0, float3 diffuse_color, float alpha)
{
    float n_dot_l = saturate(dot(n, l));
    if (n_dot_l <= 0.0)
        return float3(0.0, 0.0, 0.0);
    float3 h = normalize(v + l);
    float n_dot_h = saturate(dot(n, h));
    float v_dot_h = saturate(dot(v, h));
    float3 f = fresnel_schlick(f0, v_dot_h);
    float3 specular = f * distribution_ggx(n_dot_h, alpha) * visibility_smith(n_dot_l, n_dot_v, alpha);
    float3 diffuse = (1.0 - f) * diffuse_color / PI;
    return (diffuse + specular) * n_dot_l;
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
    float3 geometric_normal = n;
    if (m.textures0.z != NO_TEXTURE)
    {
        float3 t = normalize(input.tangent.xyz - n * dot(n, input.tangent.xyz));
        float3 b = cross(n, t) * input.tangent.w;
        // Only x and y are read: z follows from them, so normal maps may be
        // stored with two channels (BC5).
        float3 tn;
        tn.xy = sample_texture(m.textures0.z, pc.sampler, input.uv).xy * 2.0 - 1.0;
        tn.z = sqrt(saturate(1.0 - dot(tn.xy, tn.xy)));
        tn.xy *= m.emissive_normal_scale.w;
        n = normalize(t * tn.x + b * tn.y + n * tn.z);
    }

    float3 v = normalize(frame.camera_position.xyz - input.world_position);
    float n_dot_v = max(dot(n, v), 1e-4);
    float3 f0 = lerp(float3(0.04, 0.04, 0.04), base.rgb, metallic);
    float3 diffuse_color = base.rgb * (1.0 - metallic);
    float alpha = roughness * roughness;

    // The sun.
    float3 sun = frame.sun_direction.xyz;
    float3 color = float3(0.0, 0.0, 0.0);
    if (dot(n, sun) > 0.0)
    {
        float shadow = sun_shadow(frame, input.world_position, geometric_normal);
        color = brdf(n, v, sun, n_dot_v, f0, diffuse_color, alpha) * frame.sun_radiance.rgb * shadow;
    }

    // Point and spot lights of this pixel's cluster. Without lights, the
    // renderer skips culling and the cluster buffer must not be read.
    uint count = 0;
    uint base_offset = 0;
    ByteAddressBuffer clusters = g_buffers[frame.cluster_info.w];
    if (frame.cluster_info.z > 0)
    {
        float view_depth = dot(input.world_position - frame.camera_position.xyz, frame.camera_forward.xyz);
        base_offset = cluster_index(frame, input.position.xy, view_depth) * CLUSTER_STRIDE;
        count = min(clusters.Load(base_offset), MAX_LIGHTS_PER_CLUSTER);
    }
    for (uint i = 0; i < count; i++)
    {
        Light light = load_light(frame, clusters.Load(base_offset + 4 + i * 4));
        float3 to_light = light.position_range.xyz - input.world_position;
        float distance2 = max(dot(to_light, to_light), 1e-4);
        float3 l = to_light * rsqrt(distance2);
        // Inverse-square falloff, smoothly windowed to zero at the range.
        float ratio = distance2 / (light.position_range.w * light.position_range.w);
        float window = saturate(1.0 - ratio * ratio);
        float spot = saturate(dot(-l, light.direction_scale.xyz) * light.direction_scale.w
                              + light.view_position_offset.w);
        float attenuation = window * window * spot * spot / distance2;
        if (attenuation > 0.0)
            color += brdf(n, v, l, n_dot_v, f0, diffuse_color, alpha) * light.radiance.rgb * attenuation;
    }

    float3 ambient = lerp(frame.ground_color.rgb, frame.sky_color.rgb, n.y * 0.5 + 0.5);
    color += ambient * (diffuse_color + env_brdf_approx(f0, roughness, n_dot_v)) * occlusion;
    color += emissive;
    return float4(color, base.a);
}
