// An indexed mesh with a bindless texture and simple diffuse lighting.

#include "bindless.slang"

struct Push
{
    float4x4 mvp;
    float4 light_dir; // direction towards the light, in object space
    uint texture;
    uint sampler;
};
[[vk::push_constant]] ConstantBuffer<Push> pc;

struct VsIn
{
    float3 position : POSITION;
    float3 normal : NORMAL;
    float2 uv : TEXCOORD0;
};

struct VsOut
{
    float4 position : SV_Position;
    float3 normal : NORMAL;
    float2 uv : TEXCOORD0;
};

[shader("vertex")]
VsOut vs_main(VsIn input)
{
    VsOut output;
    output.position = mul(pc.mvp, float4(input.position, 1.0));
    output.normal = input.normal;
    output.uv = input.uv;
    return output;
}

[shader("fragment")]
float4 fs_main(VsOut input) : SV_Target
{
    float3 base = sample_texture(pc.texture, pc.sampler, input.uv).rgb;
    float diffuse = saturate(dot(normalize(input.normal), normalize(pc.light_dir.xyz)));
    return float4(base * (0.15 + 0.85 * diffuse), 1.0);
}
