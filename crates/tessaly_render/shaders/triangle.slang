// A colored triangle, rotated by a push constant.

struct Push
{
    float angle;  // rotation in radians
    float aspect; // width / height of the target
};
[[vk::push_constant]] ConstantBuffer<Push> pc;

struct VsIn
{
    float2 position : POSITION;
    float3 color : COLOR;
};

struct VsOut
{
    float4 position : SV_Position;
    float3 color : COLOR;
};

[shader("vertex")]
VsOut vs_main(VsIn input)
{
    float c = cos(pc.angle);
    float s = sin(pc.angle);
    float2 p = float2(c * input.position.x - s * input.position.y,
                      s * input.position.x + c * input.position.y);
    // Keep the triangle's shape, and fit it to the shorter side of the
    // target, so it stays whole in portrait orientation too.
    p *= min(1.0, pc.aspect);
    p.x /= pc.aspect;

    VsOut output;
    output.position = float4(p, 0.0, 1.0);
    output.color = input.color;
    return output;
}

[shader("fragment")]
float4 fs_main(VsOut input) : SV_Target
{
    return float4(input.color, 1.0);
}
