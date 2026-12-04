// Draws a bindless texture over the whole target, unchanged.

#include "vertex_id.slang"

#include "bindless.slang"

struct Push
{
    uint texture;
    uint sampler;
};
[[vk::push_constant]] ConstantBuffer<Push> pc;

struct VsOut
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

[shader("vertex")]
VsOut vs_main(uint id : VERTEX_ID)
{
    float2 uv = float2((id << 1) & 2, id & 2);
    VsOut output;
    output.position = float4(uv * 2.0 - 1.0, 0.0, 1.0);
    output.uv = float2(uv.x, 1.0 - uv.y);
    return output;
}

[shader("fragment")]
float4 fs_main(VsOut input) : SV_Target
{
    return sample_texture(pc.texture, pc.sampler, input.uv);
}
