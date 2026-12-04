// Renders shadow casters into one cascade of the sun's shadow atlas. The
// cascade is chosen by `pc.extra0`. Only alpha-masked materials need the
// fragment shader, which discards transparent texels.

#include "scene_common.slang"

// Only the position and texture coordinates of the scene's vertex layout.
struct VsIn
{
    [[vk::location(0)]] float3 position : POSITION;
    // Location 3, as in `pbr.slang`. The semantic tells Direct3D 12 which
    // location this is, since it is not the input's position in the struct.
    [[vk::location(3)]] float2 uv : LOCATION3;
};

struct VsOut
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

[shader("vertex")]
VsOut vs_main(VsIn input)
{
    FrameData frame = frame_data();
    float4 world = mul(pc.model, float4(input.position, 1.0));
    VsOut output;
    output.position = cascade_transform(frame, pc.extra0, world);
    output.uv = input.uv;
    return output;
}

[shader("fragment")]
void fs_masked(VsOut input)
{
    Material m = material();
    float alpha = m.base_color.a * sample_or(m.textures0.x, input.uv, float4(1.0, 1.0, 1.0, 1.0)).a;
    if (alpha < m.params.w)
        discard;
}
