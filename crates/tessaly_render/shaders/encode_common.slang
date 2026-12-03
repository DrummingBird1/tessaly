// Shared by the block encoders (`bc_encode.slang`, `astc_encode.slang`):
// the push constants and reading one 4x4 block of the source.

#include "bindless.slang"

struct Push
{
    uint source;   // RGBA8 texture, read without filtering
    uint output;   // storage buffer for the blocks, row by row
    uint width;    // size of the source in pixels
    uint height;
    uint blocks_x; // blocks per row
    uint mip;         // mip level of the source to read
    uint first_block; // index of the level's first block in the output
};
[[vk::push_constant]] ConstantBuffer<Push> pc;

// The 16 texels of the block at `block`, in 0..255, with edge texels
// repeated for blocks that hang over the edge.
void load_block(uint2 block, out float4 texels[16])
{
    Texture2D source = g_textures[NonUniformResourceIndex(pc.source)];
    for (uint i = 0; i < 16; i++)
    {
        uint2 p = min(block * 4 + uint2(i % 4, i / 4), uint2(pc.width - 1, pc.height - 1));
        texels[i] = source.Load(int3(int2(p), int(pc.mip))) * 255.0;
    }
}

uint block_index(uint3 id)
{
    return pc.first_block + id.y * pc.blocks_x + id.x;
}

bool outside(uint3 id)
{
    return id.x >= pc.blocks_x || id.y * 4 >= pc.height;
}
