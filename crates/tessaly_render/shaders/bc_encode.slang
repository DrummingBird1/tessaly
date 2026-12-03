// Block compression on the GPU: one thread encodes one 4x4 block of an RGBA8
// texture into BC1, BC3, BC4 or BC5. See `tessaly_render::encode`.
//
// BC1 colors are chosen along the principal axis of the block's colors and
// refined once by least squares; BC4 channels span the block's range. Values
// are compressed as stored, so sRGB textures are compressed in sRGB space.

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

uint pack_565(float3 c)
{
    uint3 q = uint3(round(saturate(c / 255.0) * float3(31.0, 63.0, 31.0)));
    return (q.r << 11) | (q.g << 5) | q.b;
}

float3 unpack_565(uint c)
{
    uint3 q = uint3((c >> 11) & 31, (c >> 5) & 63, c & 31);
    return float3((q.r << 3) | (q.r >> 2), (q.g << 2) | (q.g >> 4), (q.b << 3) | (q.b >> 2));
}

// Indices for the four-color palette of `c0`, `c1` (as stored), and the
// total squared error.
uint bc1_indices(float3 colors[16], uint c0, uint c1, out float error)
{
    float3 palette[4];
    palette[0] = unpack_565(c0);
    palette[1] = unpack_565(c1);
    palette[2] = (2.0 * palette[0] + palette[1]) / 3.0;
    palette[3] = (palette[0] + 2.0 * palette[1]) / 3.0;
    uint indices = 0;
    error = 0.0;
    for (uint i = 0; i < 16; i++)
    {
        uint best = 0;
        float best_distance = 1e30;
        for (uint j = 0; j < 4; j++)
        {
            float3 d = colors[i] - palette[j];
            float distance = dot(d, d);
            if (distance < best_distance)
            {
                best_distance = distance;
                best = j;
            }
        }
        indices |= best << (2 * i);
        error += best_distance;
    }
    return indices;
}

// Stores endpoints in four-color order (c0 > c1) and returns the block.
uint2 bc1_block(float3 colors[16], float3 e0, float3 e1, out float error)
{
    uint c0 = pack_565(e0);
    uint c1 = pack_565(e1);
    if (c0 == c1)
    {
        // A single color: index 0 everywhere.
        float3 d = float3(0.0, 0.0, 0.0);
        error = 0.0;
        float3 p = unpack_565(c0);
        for (uint i = 0; i < 16; i++)
        {
            d = colors[i] - p;
            error += dot(d, d);
        }
        return uint2(c0 | (c1 << 16), 0);
    }
    if (c0 < c1)
    {
        uint t = c0;
        c0 = c1;
        c1 = t;
    }
    uint indices = bc1_indices(colors, c0, c1, error);
    return uint2(c0 | (c1 << 16), indices);
}

uint2 encode_bc1(float3 colors[16])
{
    float3 mean = float3(0.0, 0.0, 0.0);
    for (uint i = 0; i < 16; i++)
        mean += colors[i];
    mean /= 16.0;
    float3 low = colors[0];
    float3 high = colors[0];
    float3x3 covariance = float3x3(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for (uint i = 0; i < 16; i++)
    {
        float3 d = colors[i] - mean;
        covariance += float3x3(d * d.x, d * d.y, d * d.z);
        low = min(low, colors[i]);
        high = max(high, colors[i]);
    }

    // Principal axis by power iteration, starting from the bounding box.
    float3 axis = high - low;
    if (dot(axis, axis) < 1e-6)
        axis = float3(1.0, 1.0, 1.0);
    for (uint k = 0; k < 8; k++)
    {
        axis = mul(covariance, axis);
        float length2 = dot(axis, axis);
        if (length2 < 1e-12)
        {
            axis = high - low;
            break;
        }
        axis *= rsqrt(length2);
    }
    if (dot(axis, axis) < 1e-12)
        axis = float3(1.0, 1.0, 1.0);
    axis = normalize(axis);

    float t_min = 1e30;
    float t_max = -1e30;
    for (uint i = 0; i < 16; i++)
    {
        float t = dot(colors[i] - mean, axis);
        t_min = min(t_min, t);
        t_max = max(t_max, t);
    }
    float3 e0 = clamp(mean + axis * t_max, 0.0, 255.0);
    float3 e1 = clamp(mean + axis * t_min, 0.0, 255.0);
    float error;
    uint2 block = bc1_block(colors, e0, e1, error);
    if (block.x >> 16 == (block.x & 0xffff))
        return block;

    // Refine the endpoints by least squares for the chosen indices.
    float3 p0 = unpack_565(block.x & 0xffff);
    float aa = 0.0, bb = 0.0, ab = 0.0;
    float3 ax = float3(0.0, 0.0, 0.0);
    float3 bx = float3(0.0, 0.0, 0.0);
    for (uint i = 0; i < 16; i++)
    {
        uint index = (block.y >> (2 * i)) & 3;
        // Weight of endpoint 0 for each index: 1, 0, 2/3, 1/3.
        float a = index == 0 ? 1.0 : index == 1 ? 0.0 : index == 2 ? 2.0 / 3.0 : 1.0 / 3.0;
        float b = 1.0 - a;
        aa += a * a;
        bb += b * b;
        ab += a * b;
        ax += a * colors[i];
        bx += b * colors[i];
    }
    float det = aa * bb - ab * ab;
    if (abs(det) > 1e-6)
    {
        float3 r0 = clamp((ax * bb - bx * ab) / det, 0.0, 255.0);
        float3 r1 = clamp((bx * aa - ax * ab) / det, 0.0, 255.0);
        float refined_error;
        uint2 refined = bc1_block(colors, r0, r1, refined_error);
        if (refined_error < error)
            return refined;
    }
    return block;
}

// A BC4 block for 16 values in 0..255.
uint2 encode_bc4(float values[16])
{
    float low = values[0];
    float high = values[0];
    for (uint i = 1; i < 16; i++)
    {
        low = min(low, values[i]);
        high = max(high, values[i]);
    }
    uint r0 = uint(round(high));
    uint r1 = uint(round(low));
    if (r0 == r1)
        return uint2(r0 | (r1 << 8), 0);

    // r0 > r1: eight values, r0 and r1 and six steps between them.
    float palette[8];
    palette[0] = float(r0);
    palette[1] = float(r1);
    for (uint j = 2; j < 8; j++)
        palette[j] = (float(8 - j) * float(r0) + float(j - 1) * float(r1)) / 7.0;

    uint lo = 0;
    uint hi = 0;
    for (uint i = 0; i < 16; i++)
    {
        uint best = 0;
        float best_distance = 1e30;
        for (uint j = 0; j < 8; j++)
        {
            float distance = abs(values[i] - palette[j]);
            if (distance < best_distance)
            {
                best_distance = distance;
                best = j;
            }
        }
        // 3-bit indices in 48 bits, little-endian.
        uint bit = 3 * i;
        if (bit < 32)
        {
            lo |= best << bit;
            if (bit > 29)
                hi |= best >> (32 - bit);
        }
        else
        {
            hi |= best << (bit - 32);
        }
    }
    return uint2(r0 | (r1 << 8) | (lo << 16), (lo >> 16) | (hi << 16));
}

uint block_index(uint3 id)
{
    return pc.first_block + id.y * pc.blocks_x + id.x;
}

bool outside(uint3 id)
{
    return id.x >= pc.blocks_x || id.y * 4 >= pc.height;
}

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_bc1(uint3 id : SV_DispatchThreadID)
{
    if (outside(id))
        return;
    float4 texels[16];
    load_block(id.xy, texels);
    float3 colors[16];
    for (uint i = 0; i < 16; i++)
        colors[i] = texels[i].rgb;
    g_rw_buffers[NonUniformResourceIndex(pc.output)].Store2(block_index(id) * 8, encode_bc1(colors));
}

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_bc3(uint3 id : SV_DispatchThreadID)
{
    if (outside(id))
        return;
    float4 texels[16];
    load_block(id.xy, texels);
    float3 colors[16];
    float alpha[16];
    for (uint i = 0; i < 16; i++)
    {
        colors[i] = texels[i].rgb;
        alpha[i] = texels[i].a;
    }
    uint4 block = uint4(encode_bc4(alpha), encode_bc1(colors));
    g_rw_buffers[NonUniformResourceIndex(pc.output)].Store4(block_index(id) * 16, block);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_bc4(uint3 id : SV_DispatchThreadID)
{
    if (outside(id))
        return;
    float4 texels[16];
    load_block(id.xy, texels);
    float red[16];
    for (uint i = 0; i < 16; i++)
        red[i] = texels[i].r;
    g_rw_buffers[NonUniformResourceIndex(pc.output)].Store2(block_index(id) * 8, encode_bc4(red));
}

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_bc5(uint3 id : SV_DispatchThreadID)
{
    if (outside(id))
        return;
    float4 texels[16];
    load_block(id.xy, texels);
    float red[16];
    float green[16];
    for (uint i = 0; i < 16; i++)
    {
        red[i] = texels[i].r;
        green[i] = texels[i].g;
    }
    uint4 block = uint4(encode_bc4(red), encode_bc4(green));
    g_rw_buffers[NonUniformResourceIndex(pc.output)].Store4(block_index(id) * 16, block);
}
