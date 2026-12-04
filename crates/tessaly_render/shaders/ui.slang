// Draws in-game UI (`tessaly_ui`): triangles in screen pixels whose sRGB
// vertex colors are multiplied by the coverage in the glyph atlas. Solid
// shapes sample a fully covered texel.

#include "bindless.slang"

// Matches `UiPush` in ui.rs.
struct Push
{
    float2 screen_size; // pixels
    uint atlas;
    uint sampler;
    uint srgb_target;   // 1 when the target encodes linear colors to sRGB
    uint pad0;
    uint pad1;
    uint pad2;
};
[[vk::push_constant]] ConstantBuffer<Push> pc;

struct VsIn
{
    [[vk::location(0)]] float2 position : POSITION;
    [[vk::location(1)]] float2 uv : TEXCOORD0;
    [[vk::location(2)]] float4 color : COLOR0;
};

struct VsOut
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
    float4 color : COLOR0;
};

float3 linear_from_srgb(float3 c)
{
    return select(c <= 0.04045, c / 12.92, pow((c + 0.055) / 1.055, 2.4));
}

[shader("vertex")]
VsOut vs_main(VsIn input)
{
    VsOut output;
    float2 ndc = input.position / pc.screen_size * 2.0 - 1.0;
    output.position = float4(ndc.x, -ndc.y, 0.0, 1.0);
    output.uv = input.uv;
    output.color = input.color;
    return output;
}

[shader("fragment")]
float4 fs_main(VsOut input) : SV_Target
{
    float coverage = sample_texture(pc.atlas, pc.sampler, input.uv).r;
    float3 rgb = pc.srgb_target != 0 ? linear_from_srgb(input.color.rgb) : input.color.rgb;
    float alpha = input.color.a * coverage;
    // Premultiplied alpha.
    return float4(rgb * alpha, alpha);
}
