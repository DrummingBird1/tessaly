// tessaly:threads cs_bc1 8 8 1
// tessaly:threads cs_bc3 8 8 1
// tessaly:threads cs_bc4 8 8 1
// tessaly:threads cs_bc5 8 8 1
#include <metal_stdlib>
#include <metal_math>
#include <metal_texture>
using namespace metal;
struct Push_0
{
    uint source_0;
    uint output_0;
    uint width_0;
    uint height_0;
    uint blocks_x_0;
    uint mip_0;
    uint first_block_0;
};

struct _Array_default_Texture2D16384_0
{
    array<texture2d<float, access::sample>, int(16384)> data_0;
};

struct _Array_default_SamplerState1024_0
{
    array<sampler, int(1024)> data_1;
};

struct _Array_default_ByteAddressBuffer16384_0
{
    array<uint32_t device*, int(16384)> data_2;
};

struct _Array_default_RWByteAddressBuffer16384_0
{
    array<uint32_t device*, int(16384)> data_3;
};

struct Bindless_default_0
{
    _Array_default_Texture2D16384_0 textures_0;
    _Array_default_SamplerState1024_0 samplers_0;
    _Array_default_ByteAddressBuffer16384_0 buffers_0;
    _Array_default_RWByteAddressBuffer16384_0 rw_buffers_0;
};

struct KernelContext_0
{
    Push_0 constant* pc_0;
    Bindless_default_0 constant* g_bindless_0;
};

bool outside_0(uint3 id_0, KernelContext_0 thread* kernelContext_0)
{
    bool _S1;
    if((id_0.x) >= (kernelContext_0->pc_0->blocks_x_0))
    {
        _S1 = true;
    }
    else
    {
        _S1 = (id_0.y * 4U) >= (kernelContext_0->pc_0->height_0);
    }
    return _S1;
}

void load_block_0(uint2 block_0, array<float4, int(16)> thread* texels_0, KernelContext_0 thread* kernelContext_1)
{
    texture2d<float, access::sample> _S2 = (&kernelContext_1->g_bindless_0->textures_0)->data_0[kernelContext_1->pc_0->source_0];
    uint i_0 = 0U;
    for(;;)
    {
        if(i_0 < 16U)
        {
        }
        else
        {
            break;
        }
        int3 _S3 = int3(int2(min(block_0 * uint2(4U)  + uint2(i_0 % 4U, i_0 / 4U), uint2(kernelContext_1->pc_0->width_0 - 1U, kernelContext_1->pc_0->height_0 - 1U))), int(kernelContext_1->pc_0->mip_0));
        (*texels_0)[i_0] = ((_S2).read(vec<uint,2>(((_S3)).xy), uint(((_S3)).z))) * float4(255.0f) ;
        i_0 = i_0 + 1U;
    }
    return;
}

uint block_index_0(uint3 id_1, KernelContext_0 thread* kernelContext_2)
{
    return kernelContext_2->pc_0->first_block_0 + id_1.y * kernelContext_2->pc_0->blocks_x_0 + id_1.x;
}

uint pack_565_0(float3 c_0)
{
    uint3 _S4 = uint3(round(saturate(c_0 / float3(255.0f) ) * float3(31.0f, 63.0f, 31.0f)));
    return (((_S4.x) << 11U) | ((_S4.y) << 5U)) | (_S4.z);
}

float3 unpack_565_0(uint c_1)
{
    uint _S5 = (c_1 >> 11U) & 31U;
    uint _S6 = (c_1 >> 5U) & 63U;
    uint _S7 = c_1 & 31U;
    return float3(float((_S5 << 3U) | (_S5 >> 2U)), float((_S6 << 2U) | (_S6 >> 4U)), float((_S7 << 3U) | (_S7 >> 2U)));
}

uint bc1_indices_0(const array<float3, int(16)> thread* colors_0, uint c0_0, uint c1_0, float thread* error_0)
{
    thread array<float3, int(4)> palette_0;
    float3 _S8 = unpack_565_0(c0_0);
    palette_0[int(0)] = _S8;
    float3 _S9 = unpack_565_0(c1_0);
    palette_0[int(1)] = _S9;
    float3 _S10 = float3(2.0f) ;
    float3 _S11 = float3(3.0f) ;
    palette_0[int(2)] = (_S10 * _S8 + _S9) / _S11;
    palette_0[int(3)] = (_S8 + _S10 * _S9) / _S11;
    *error_0 = 0.0f;
    uint i_1 = 0U;
    uint indices_0 = 0U;
    for(;;)
    {
        if(i_1 < 16U)
        {
        }
        else
        {
            break;
        }
        float best_distance_0 = 1.00000001504746622e+30f;
        uint best_0 = 0U;
        uint j_0 = 0U;
        for(;;)
        {
            if(j_0 < 4U)
            {
            }
            else
            {
                break;
            }
            float3 d_0 = (*colors_0)[i_1] - palette_0[j_0];
            float distance_0 = dot(d_0, d_0);
            if(distance_0 < best_distance_0)
            {
                best_distance_0 = distance_0;
                best_0 = j_0;
            }
            j_0 = j_0 + 1U;
        }
        uint indices_1 = indices_0 | (best_0 << (2U * i_1));
        *error_0 = *error_0 + best_distance_0;
        i_1 = i_1 + 1U;
        indices_0 = indices_1;
    }
    return indices_0;
}

uint2 bc1_block_0(const array<float3, int(16)> thread* colors_1, float3 e0_0, float3 e1_0, float thread* error_1)
{
    uint c0_1 = pack_565_0(e0_0);
    uint c1_1 = pack_565_0(e1_0);
    uint i_2;
    if(c0_1 == c1_1)
    {
        *error_1 = 0.0f;
        float3 _S12 = unpack_565_0(c0_1);
        i_2 = 0U;
        for(;;)
        {
            if(i_2 < 16U)
            {
            }
            else
            {
                break;
            }
            float3 d_1 = (*colors_1)[i_2] - _S12;
            *error_1 = *error_1 + dot(d_1, d_1);
            i_2 = i_2 + 1U;
        }
        return uint2(c0_1 | (c1_1 << 16U), 0U);
    }
    uint c1_2;
    if(c0_1 < c1_1)
    {
        i_2 = c1_1;
        c1_2 = c0_1;
    }
    else
    {
        i_2 = c0_1;
        c1_2 = c1_1;
    }
    uint _S13 = bc1_indices_0(colors_1, i_2, c1_2, error_1);
    return uint2(i_2 | (c1_2 << 16U), _S13);
}

uint2 encode_bc1_0(const array<float3, int(16)> thread* colors_2)
{
    float3 _S14 = float3(0.0f, 0.0f, 0.0f);
    uint i_3 = 0U;
    float3 mean_0 = _S14;
    for(;;)
    {
        if(i_3 < 16U)
        {
        }
        else
        {
            break;
        }
        float3 mean_1 = mean_0 + (*colors_2)[i_3];
        i_3 = i_3 + 1U;
        mean_0 = mean_1;
    }
    float3 mean_2 = mean_0 / float3(16.0f) ;
    matrix<float,int(3),int(3)>  _S15 = matrix<float,int(3),int(3)> (0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f);
    float3 low_0 = (*colors_2)[int(0)];
    float3 high_0 = (*colors_2)[int(0)];
    i_3 = 0U;
    matrix<float,int(3),int(3)>  covariance_0 = _S15;
    for(;;)
    {
        if(i_3 < 16U)
        {
        }
        else
        {
            break;
        }
        float3 d_2 = (*colors_2)[i_3] - mean_2;
        matrix<float,int(3),int(3)>  _S16 = covariance_0 + matrix<float,int(3),int(3)> (d_2 * float3(d_2.x) , d_2 * float3(d_2.y) , d_2 * float3(d_2.z) );
        float3 _S17 = min(low_0, (*colors_2)[i_3]);
        float3 _S18 = max(high_0, (*colors_2)[i_3]);
        uint _S19 = i_3 + 1U;
        low_0 = _S17;
        high_0 = _S18;
        i_3 = _S19;
        covariance_0 = _S16;
    }
    float3 axis_0 = high_0 - low_0;
    float3 axis_1;
    if((dot(axis_0, axis_0)) < 9.99999997475242708e-07f)
    {
        axis_1 = float3(1.0f, 1.0f, 1.0f);
    }
    else
    {
        axis_1 = axis_0;
    }
    uint k_0 = 0U;
    for(;;)
    {
        if(k_0 < 8U)
        {
        }
        else
        {
            break;
        }
        float3 axis_2 = (((axis_1) * (covariance_0)));
        float length2_0 = dot(axis_2, axis_2);
        if(length2_0 < 9.999999960041972e-13f)
        {
            axis_1 = axis_0;
            break;
        }
        float3 axis_3 = axis_2 * float3(rsqrt(length2_0)) ;
        k_0 = k_0 + 1U;
        axis_1 = axis_3;
    }
    if((dot(axis_1, axis_1)) < 9.999999960041972e-13f)
    {
        axis_1 = float3(1.0f, 1.0f, 1.0f);
    }
    float3 axis_4 = normalize(axis_1);
    float t_min_0 = 1.00000001504746622e+30f;
    float t_max_0 = -1.00000001504746622e+30f;
    i_3 = 0U;
    for(;;)
    {
        if(i_3 < 16U)
        {
        }
        else
        {
            break;
        }
        float t_0 = dot((*colors_2)[i_3] - mean_2, axis_4);
        float _S20 = min(t_min_0, t_0);
        float _S21 = max(t_max_0, t_0);
        uint _S22 = i_3 + 1U;
        t_min_0 = _S20;
        t_max_0 = _S21;
        i_3 = _S22;
    }
    float3 _S23 = float3(0.0f) ;
    float3 _S24 = float3(255.0f) ;
    thread float error_2;
    uint2 _S25 = bc1_block_0(colors_2, clamp(mean_2 + axis_4 * float3(t_max_0) , _S23, _S24), clamp(mean_2 + axis_4 * float3(t_min_0) , _S23, _S24), &error_2);
    uint _S26 = _S25.x;
    if((_S26 >> 16U) == (_S26 & 65535U))
    {
        return _S25;
    }
    i_3 = 0U;
    float aa_0 = 0.0f;
    float bb_0 = 0.0f;
    float ab_0 = 0.0f;
    float3 ax_0 = _S14;
    float3 bx_0 = _S14;
    for(;;)
    {
        if(i_3 < 16U)
        {
        }
        else
        {
            break;
        }
        uint index_0 = ((_S25.y) >> (2U * i_3)) & 3U;
        float a_0;
        if(index_0 == 0U)
        {
            a_0 = 1.0f;
        }
        else
        {
            if(index_0 == 1U)
            {
                t_min_0 = 0.0f;
            }
            else
            {
                if(index_0 == 2U)
                {
                    t_min_0 = 0.66666668653488159f;
                }
                else
                {
                    t_min_0 = 0.3333333432674408f;
                }
            }
            a_0 = t_min_0;
        }
        float b_0 = 1.0f - a_0;
        float aa_1 = aa_0 + a_0 * a_0;
        float bb_1 = bb_0 + b_0 * b_0;
        float ab_1 = ab_0 + a_0 * b_0;
        float3 ax_1 = ax_0 + float3(a_0)  * (*colors_2)[i_3];
        float3 bx_1 = bx_0 + float3(b_0)  * (*colors_2)[i_3];
        i_3 = i_3 + 1U;
        aa_0 = aa_1;
        bb_0 = bb_1;
        ab_0 = ab_1;
        ax_0 = ax_1;
        bx_0 = bx_1;
    }
    float det_0 = aa_0 * bb_0 - ab_0 * ab_0;
    if((abs(det_0)) > 9.99999997475242708e-07f)
    {
        float3 _S27 = float3(det_0) ;
        thread float refined_error_0;
        uint2 _S28 = bc1_block_0(colors_2, clamp((ax_0 * float3(bb_0)  - bx_0 * float3(ab_0) ) / _S27, _S23, _S24), clamp((bx_0 * float3(aa_0)  - ax_0 * float3(ab_0) ) / _S27, _S23, _S24), &refined_error_0);
        if(refined_error_0 < error_2)
        {
            return _S28;
        }
    }
    return _S25;
}

[[kernel]] void cs_bc1(uint3 id_2 [[thread_position_in_grid]], Push_0 constant* pc_1 [[buffer(1)]], Bindless_default_0 constant* g_bindless_1 [[buffer(0)]])
{
    thread KernelContext_0 kernelContext_3;
    (&kernelContext_3)->pc_0 = pc_1;
    (&kernelContext_3)->g_bindless_0 = g_bindless_1;
    bool _S29 = outside_0(id_2, &kernelContext_3);
    if(_S29)
    {
        return;
    }
    thread array<float4, int(16)> texels_1;
    load_block_0(id_2.xy, &texels_1, &kernelContext_3);
    thread array<float3, int(16)> colors_3;
    uint i_4 = 0U;
    for(;;)
    {
        if(i_4 < 16U)
        {
        }
        else
        {
            break;
        }
        colors_3[i_4] = texels_1[i_4].xyz;
        i_4 = i_4 + 1U;
    }
    uint32_t device* _S30 = (&(&kernelContext_3)->g_bindless_0->rw_buffers_0)->data_3[(&kernelContext_3)->pc_0->output_0];
    uint _S31 = block_index_0(id_2, &kernelContext_3);
    uint _S32 = _S31 * 8U;
    thread array<float3, int(16)> _S33 = colors_3;
    uint2 _S34 = encode_bc1_0(&_S33);
    _S30[(_S32)>>2] = as_type<uint32_t>(_S34[int(0)]);
    _S30[(_S32 + 4U)>>2] = as_type<uint32_t>(_S34[int(1)]);
    return;
}

uint2 encode_bc4_0(const array<float, int(16)> thread* values_0)
{
    float low_1 = (*values_0)[int(0)];
    float high_1 = (*values_0)[int(0)];
    uint i_5 = 1U;
    for(;;)
    {
        if(i_5 < 16U)
        {
        }
        else
        {
            break;
        }
        float _S35 = min(low_1, (*values_0)[i_5]);
        float _S36 = max(high_1, (*values_0)[i_5]);
        uint _S37 = i_5 + 1U;
        low_1 = _S35;
        high_1 = _S36;
        i_5 = _S37;
    }
    uint r0_0 = uint(round(high_1));
    uint r1_0 = uint(round(low_1));
    if(r0_0 == r1_0)
    {
        return uint2(r0_0 | (r1_0 << 8U), 0U);
    }
    thread array<float, int(8)> palette_1;
    float _S38 = float(r0_0);
    palette_1[int(0)] = _S38;
    float _S39 = float(r1_0);
    palette_1[int(1)] = _S39;
    uint j_1 = 2U;
    for(;;)
    {
        if(j_1 < 8U)
        {
        }
        else
        {
            break;
        }
        palette_1[j_1] = (float(8U - j_1) * _S38 + float(j_1 - 1U) * _S39) / 7.0f;
        j_1 = j_1 + 1U;
    }
    i_5 = 0U;
    uint lo_0 = 0U;
    uint hi_0 = 0U;
    for(;;)
    {
        if(i_5 < 16U)
        {
        }
        else
        {
            break;
        }
        float best_distance_1 = 1.00000001504746622e+30f;
        uint best_1 = 0U;
        j_1 = 0U;
        for(;;)
        {
            if(j_1 < 8U)
            {
            }
            else
            {
                break;
            }
            float distance_1 = abs((*values_0)[i_5] - palette_1[j_1]);
            if(distance_1 < best_distance_1)
            {
                best_distance_1 = distance_1;
                best_1 = j_1;
            }
            j_1 = j_1 + 1U;
        }
        uint bit_0 = 3U * i_5;
        if(bit_0 < 32U)
        {
            uint lo_1 = lo_0 | (best_1 << bit_0);
            uint hi_1;
            if(bit_0 > 29U)
            {
                hi_1 = hi_0 | (best_1 >> (32U - bit_0));
            }
            else
            {
                hi_1 = hi_0;
            }
            lo_0 = lo_1;
            hi_0 = hi_1;
        }
        else
        {
            hi_0 = hi_0 | (best_1 << (bit_0 - 32U));
        }
        i_5 = i_5 + 1U;
    }
    return uint2((r0_0 | (r1_0 << 8U)) | (lo_0 << 16U), (lo_0 >> 16U) | (hi_0 << 16U));
}

[[kernel]] void cs_bc3(uint3 id_3 [[thread_position_in_grid]], Push_0 constant* pc_2 [[buffer(1)]], Bindless_default_0 constant* g_bindless_2 [[buffer(0)]])
{
    thread KernelContext_0 kernelContext_4;
    (&kernelContext_4)->pc_0 = pc_2;
    (&kernelContext_4)->g_bindless_0 = g_bindless_2;
    bool _S40 = outside_0(id_3, &kernelContext_4);
    if(_S40)
    {
        return;
    }
    thread array<float4, int(16)> texels_2;
    load_block_0(id_3.xy, &texels_2, &kernelContext_4);
    thread array<float3, int(16)> colors_4;
    thread array<float, int(16)> alpha_0;
    uint i_6 = 0U;
    for(;;)
    {
        if(i_6 < 16U)
        {
        }
        else
        {
            break;
        }
        colors_4[i_6] = texels_2[i_6].xyz;
        alpha_0[i_6] = texels_2[i_6].w;
        i_6 = i_6 + 1U;
    }
    thread array<float, int(16)> _S41 = alpha_0;
    uint2 _S42 = encode_bc4_0(&_S41);
    thread array<float3, int(16)> _S43 = colors_4;
    uint2 _S44 = encode_bc1_0(&_S43);
    uint32_t device* _S45 = (&(&kernelContext_4)->g_bindless_0->rw_buffers_0)->data_3[(&kernelContext_4)->pc_0->output_0];
    uint _S46 = block_index_0(id_3, &kernelContext_4);
    uint _S47 = _S46 * 16U;
    _S45[(_S47)>>2] = as_type<uint32_t>(_S42[int(0)]);
    _S45[(_S47 + 4U)>>2] = as_type<uint32_t>(_S42[int(1)]);
    _S45[(_S47 + 8U)>>2] = as_type<uint32_t>(_S44[int(0)]);
    _S45[(_S47 + 12U)>>2] = as_type<uint32_t>(_S44[int(1)]);
    return;
}

[[kernel]] void cs_bc4(uint3 id_4 [[thread_position_in_grid]], Push_0 constant* pc_3 [[buffer(1)]], Bindless_default_0 constant* g_bindless_3 [[buffer(0)]])
{
    thread KernelContext_0 kernelContext_5;
    (&kernelContext_5)->pc_0 = pc_3;
    (&kernelContext_5)->g_bindless_0 = g_bindless_3;
    bool _S48 = outside_0(id_4, &kernelContext_5);
    if(_S48)
    {
        return;
    }
    thread array<float4, int(16)> texels_3;
    load_block_0(id_4.xy, &texels_3, &kernelContext_5);
    thread array<float, int(16)> red_0;
    uint i_7 = 0U;
    for(;;)
    {
        if(i_7 < 16U)
        {
        }
        else
        {
            break;
        }
        red_0[i_7] = texels_3[i_7].x;
        i_7 = i_7 + 1U;
    }
    uint32_t device* _S49 = (&(&kernelContext_5)->g_bindless_0->rw_buffers_0)->data_3[(&kernelContext_5)->pc_0->output_0];
    uint _S50 = block_index_0(id_4, &kernelContext_5);
    uint _S51 = _S50 * 8U;
    thread array<float, int(16)> _S52 = red_0;
    uint2 _S53 = encode_bc4_0(&_S52);
    _S49[(_S51)>>2] = as_type<uint32_t>(_S53[int(0)]);
    _S49[(_S51 + 4U)>>2] = as_type<uint32_t>(_S53[int(1)]);
    return;
}

[[kernel]] void cs_bc5(uint3 id_5 [[thread_position_in_grid]], Push_0 constant* pc_4 [[buffer(1)]], Bindless_default_0 constant* g_bindless_4 [[buffer(0)]])
{
    thread KernelContext_0 kernelContext_6;
    (&kernelContext_6)->pc_0 = pc_4;
    (&kernelContext_6)->g_bindless_0 = g_bindless_4;
    bool _S54 = outside_0(id_5, &kernelContext_6);
    if(_S54)
    {
        return;
    }
    thread array<float4, int(16)> texels_4;
    load_block_0(id_5.xy, &texels_4, &kernelContext_6);
    thread array<float, int(16)> red_1;
    thread array<float, int(16)> green_0;
    uint i_8 = 0U;
    for(;;)
    {
        if(i_8 < 16U)
        {
        }
        else
        {
            break;
        }
        red_1[i_8] = texels_4[i_8].x;
        green_0[i_8] = texels_4[i_8].y;
        i_8 = i_8 + 1U;
    }
    thread array<float, int(16)> _S55 = red_1;
    uint2 _S56 = encode_bc4_0(&_S55);
    thread array<float, int(16)> _S57 = green_0;
    uint2 _S58 = encode_bc4_0(&_S57);
    uint32_t device* _S59 = (&(&kernelContext_6)->g_bindless_0->rw_buffers_0)->data_3[(&kernelContext_6)->pc_0->output_0];
    uint _S60 = block_index_0(id_5, &kernelContext_6);
    uint _S61 = _S60 * 16U;
    _S59[(_S61)>>2] = as_type<uint32_t>(_S56[int(0)]);
    _S59[(_S61 + 4U)>>2] = as_type<uint32_t>(_S56[int(1)]);
    _S59[(_S61 + 8U)>>2] = as_type<uint32_t>(_S58[int(0)]);
    _S59[(_S61 + 12U)>>2] = as_type<uint32_t>(_S58[int(1)]);
    return;
}

