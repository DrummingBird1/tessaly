// ASTC 4x4 LDR compression on the GPU: one thread encodes one 4x4 block of an
// RGBA8 texture. See `tessaly_render::encode`.
//
// Every block uses one partition, one weight per texel and 8-bit endpoints,
// so no trit or quint packing is needed:
// - opaque blocks: RGB direct endpoints (CEM 8) with 3-bit weights;
// - blocks with alpha: RGBA direct endpoints (CEM 12) with 2-bit weights.
// Endpoints lie along the principal axis of the block's colors and are refined
// once by least squares. Values are compressed as stored, so sRGB textures
// are compressed in sRGB space.

#include "encode_common.slang"

// Block modes: a 4x4 weight grid, one plane, with 3-bit (8 levels) or 2-bit
// (4 levels) weights.
static const uint MODE_3BIT = 0x53;
static const uint MODE_2BIT = 0x42;
static const uint CEM_RGB = 8;
static const uint CEM_RGBA = 12;

// The weight in 0..64 that level `k` of a `bits`-bit weight decodes to.
float weight_value(uint k, uint bits)
{
    uint w = bits == 3 ? (k << 3) | k : (k << 4) | (k << 2) | k;
    return float(w > 32 ? w + 1 : w);
}

// Chooses the weight level of each texel for endpoints `e0` and `e1` and
// returns the total squared error.
float choose_weights(float4 texels[16], float4 e0, float4 e1, uint bits, out uint levels[16])
{
    uint count = 1u << bits;
    float error = 0.0;
    for (uint i = 0; i < 16; i++)
    {
        uint best = 0;
        float best_distance = 1e30;
        for (uint k = 0; k < count; k++)
        {
            float w = weight_value(k, bits) / 64.0;
            float4 d = texels[i] - lerp(e0, e1, w);
            float distance = dot(d, d);
            if (distance < best_distance)
            {
                best_distance = distance;
                best = k;
            }
        }
        levels[i] = best;
        error += best_distance;
    }
    return error;
}

void set_bit(inout uint words[4], uint bit, uint value)
{
    words[bit >> 5] |= (value & 1) << (bit & 31);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_astc(uint3 id : SV_DispatchThreadID)
{
    if (outside(id))
        return;
    float4 texels[16];
    load_block(id.xy, texels);

    bool has_alpha = false;
    float4 mean = float4(0.0, 0.0, 0.0, 0.0);
    for (uint i = 0; i < 16; i++)
    {
        has_alpha = has_alpha || texels[i].a < 254.5;
        mean += texels[i];
    }
    mean /= 16.0;
    if (!has_alpha)
    {
        for (uint i = 0; i < 16; i++)
            texels[i].a = 255.0;
        mean.a = 255.0;
    }
    uint bits = has_alpha ? 2 : 3;

    // Principal axis by power iteration, starting from the bounding box.
    float4 low = texels[0];
    float4 high = texels[0];
    float4x4 covariance = float4x4(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                                   0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for (uint i = 0; i < 16; i++)
    {
        float4 d = texels[i] - mean;
        covariance += float4x4(d * d.x, d * d.y, d * d.z, d * d.w);
        low = min(low, texels[i]);
        high = max(high, texels[i]);
    }
    float4 axis = high - low;
    if (dot(axis, axis) < 1e-6)
        axis = float4(1.0, 1.0, 1.0, 0.0);
    for (uint k = 0; k < 8; k++)
    {
        float4 next = mul(covariance, axis);
        float length2 = dot(next, next);
        if (length2 < 1e-12)
            break;
        axis = next * rsqrt(length2);
    }
    axis = normalize(axis);

    float t_min = 1e30;
    float t_max = -1e30;
    for (uint i = 0; i < 16; i++)
    {
        float t = dot(texels[i] - mean, axis);
        t_min = min(t_min, t);
        t_max = max(t_max, t);
    }
    float4 e0 = round(clamp(mean + axis * t_min, 0.0, 255.0));
    float4 e1 = round(clamp(mean + axis * t_max, 0.0, 255.0));
    uint levels[16];
    float error = choose_weights(texels, e0, e1, bits, levels);

    // Refine the endpoints by least squares for the chosen weights.
    float aa = 0.0, bb = 0.0, ab = 0.0;
    float4 ax = float4(0.0, 0.0, 0.0, 0.0);
    float4 bx = float4(0.0, 0.0, 0.0, 0.0);
    for (uint i = 0; i < 16; i++)
    {
        float b = weight_value(levels[i], bits) / 64.0;
        float a = 1.0 - b;
        aa += a * a;
        bb += b * b;
        ab += a * b;
        ax += a * texels[i];
        bx += b * texels[i];
    }
    float det = aa * bb - ab * ab;
    if (abs(det) > 1e-6)
    {
        float4 r0 = round(clamp((ax * bb - bx * ab) / det, 0.0, 255.0));
        float4 r1 = round(clamp((bx * aa - ax * ab) / det, 0.0, 255.0));
        uint refined_levels[16];
        float refined_error = choose_weights(texels, r0, r1, bits, refined_levels);
        if (refined_error < error)
        {
            e0 = r0;
            e1 = r1;
            levels = refined_levels;
        }
    }

    // The decoder swaps and blue-contracts endpoints whose second color sums
    // lower than the first, so store them in increasing order. The weight
    // levels are symmetric, so swapping mirrors them.
    uint max_level = (1u << bits) - 1;
    if (e1.r + e1.g + e1.b < e0.r + e0.g + e0.b)
    {
        float4 t = e0;
        e0 = e1;
        e1 = t;
        for (uint i = 0; i < 16; i++)
            levels[i] = max_level - levels[i];
    }

    uint words[4] = { 0, 0, 0, 0 };
    // Block mode (bits 0..10), one partition (bits 11..12, zero), then the
    // endpoint mode (bits 13..16).
    words[0] = (has_alpha ? MODE_2BIT : MODE_3BIT) | ((has_alpha ? CEM_RGBA : CEM_RGB) << 13);
    // Endpoints from bit 17, 8 bits each: r0 r1 g0 g1 b0 b1 (a0 a1).
    uint4 q0 = uint4(e0);
    uint4 q1 = uint4(e1);
    uint values[8] = { q0.r, q1.r, q0.g, q1.g, q0.b, q1.b, q0.a, q1.a };
    uint value_count = has_alpha ? 8 : 6;
    for (uint v = 0; v < value_count; v++)
        for (uint j = 0; j < 8; j++)
            set_bit(words, 17 + 8 * v + j, values[v] >> j);
    // Weights from the top of the block down, bit-reversed.
    for (uint i = 0; i < 16; i++)
        for (uint j = 0; j < bits; j++)
            set_bit(words, 127 - (i * bits + j), levels[i] >> j);

    g_rw_buffers[NonUniformResourceIndex(pc.output)].Store4(
        block_index(id) * 16, uint4(words[0], words[1], words[2], words[3]));
}
