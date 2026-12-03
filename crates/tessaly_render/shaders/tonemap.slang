// Tone mapping of the HDR scene color into the output target, with the
// Khronos PBR Neutral operator. The output target is expected to be sRGB, so
// the hardware applies the sRGB encoding.

#include "bindless.slang"

struct Push
{
    uint hdr_texture;
    uint sampler;
    float exposure;
};
[[vk::push_constant]] ConstantBuffer<Push> pc;

struct VsOut
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

// One triangle that covers the screen. `SV_VulkanVertexID` is the raw vertex
// index, so no draw-parameters capability is needed.
[shader("vertex")]
VsOut vs_main(uint id : SV_VulkanVertexID)
{
    float2 uv = float2((id << 1) & 2, id & 2);
    VsOut output;
    output.position = float4(uv * 2.0 - 1.0, 0.0, 1.0);
    // The viewport is flipped (y up in clip space), so v = 0 is the top.
    output.uv = float2(uv.x, 1.0 - uv.y);
    return output;
}

float3 pbr_neutral(float3 color)
{
    const float start_compression = 0.8 - 0.04;
    const float desaturation = 0.15;

    float x = min(color.r, min(color.g, color.b));
    float offset = x < 0.08 ? x - 6.25 * x * x : 0.04;
    color -= offset;

    float peak = max(color.r, max(color.g, color.b));
    if (peak < start_compression)
        return color;

    const float d = 1.0 - start_compression;
    float new_peak = 1.0 - d * d / (peak + d - start_compression);
    color *= new_peak / peak;

    float g = 1.0 - 1.0 / (desaturation * (peak - new_peak) + 1.0);
    return lerp(color, new_peak * float3(1.0, 1.0, 1.0), g);
}

[shader("fragment")]
float4 fs_main(VsOut input) : SV_Target
{
    float3 hdr = sample_texture(pc.hdr_texture, pc.sampler, input.uv).rgb;
    return float4(pbr_neutral(hdr * pc.exposure), 1.0);
}
