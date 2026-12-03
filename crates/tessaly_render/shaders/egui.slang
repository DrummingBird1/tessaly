// Draws egui meshes: textured, vertex-colored triangles in screen space.
//
// egui works in gamma space with premultiplied alpha. Colors are combined in
// gamma space, as egui expects, and converted to linear at the end when the
// target is an sRGB format (the hardware then encodes them again).

#include "bindless.slang"

struct Push
{
    // Size of the target in egui points.
    float2 screen_size;
    uint texture;
    uint sampler;
    // 1 when the target is an sRGB format and expects linear colors.
    uint srgb_target;
    // 1 when sampling the texture returns linear colors (an sRGB texture or
    // the output of a render), 0 for egui's own gamma-space textures.
    uint linear_texture;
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

float3 linear_from_gamma(float3 gamma)
{
    float3 low = gamma / 12.92;
    float3 high = pow((gamma + 0.055) / 1.055, 2.4);
    return select(gamma <= 0.04045, low, high);
}

float3 gamma_from_linear(float3 linear)
{
    float3 low = linear * 12.92;
    float3 high = 1.055 * pow(linear, 1.0 / 2.4) - 0.055;
    return select(linear <= 0.0031308, low, high);
}

[shader("vertex")]
VsOut vs_main(VsIn input)
{
    VsOut output;
    // Points from the top-left corner to clip space, which is y-up.
    float2 ndc = input.position / pc.screen_size * 2.0 - 1.0;
    output.position = float4(ndc.x, -ndc.y, 0.0, 1.0);
    output.uv = input.uv;
    output.color = input.color;
    return output;
}

[shader("fragment")]
float4 fs_main(VsOut input) : SV_Target
{
    float4 texel = sample_texture(pc.texture, pc.sampler, input.uv);
    if (pc.linear_texture != 0)
    {
        texel.rgb = gamma_from_linear(texel.rgb);
    }
    float4 color = input.color * texel;
    if (pc.srgb_target != 0)
    {
        color.rgb = linear_from_gamma(color.rgb);
    }
    return color;
}
