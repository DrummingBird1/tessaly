// Tests compute: `cs_main` writes one color per cell of a 16 by 16 grid into
// a storage buffer, and a fullscreen pass draws the grid from that buffer.

#include "vertex_id.slang"

#include "bindless.slang"

static const uint GRID = 16;

struct Push
{
    uint buffer;
    float time;
};
[[vk::push_constant]] ConstantBuffer<Push> pc;

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= GRID || id.y >= GRID)
        return;
    float2 cell = (float2(id.xy) + 0.5) / GRID;
    float checker = ((id.x ^ id.y) & 1) == 0 ? 1.0 : 0.6;
    float4 color = float4(cell.x * checker, cell.y * checker, (0.5 + 0.5 * sin(pc.time)) * checker, 1.0);
    g_rw_buffers[NonUniformResourceIndex(pc.buffer)].Store<float4>((id.y * GRID + id.x) * 16, color);
}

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
    uint2 cell = min(uint2(input.uv * GRID), GRID - 1);
    return g_buffers[NonUniformResourceIndex(pc.buffer)].Load<float4>((cell.y * GRID + cell.x) * 16);
}
