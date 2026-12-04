// tessaly:threads cs_astc 8 8 1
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

float weight_value_0(uint k_0, uint bits_0)
{
    uint w_0;
    if(bits_0 == 3U)
    {
        w_0 = (k_0 << 3U) | k_0;
    }
    else
    {
        w_0 = ((k_0 << 4U) | (k_0 << 2U)) | k_0;
    }
    if(w_0 > 32U)
    {
        w_0 = w_0 + 1U;
    }
    return float(w_0);
}

float choose_weights_0(const array<float4, int(16)> thread* texels_1, float4 e0_0, float4 e1_0, uint bits_1, array<uint, int(16)> thread* levels_0)
{
    uint _S4 = 1U << bits_1;
    uint i_1 = 0U;
    float error_0 = 0.0f;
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
        uint k_1 = 0U;
        for(;;)
        {
            if(k_1 < _S4)
            {
            }
            else
            {
                break;
            }
            float4 d_0 = (*texels_1)[i_1] - mix(e0_0, e1_0, float4((weight_value_0(k_1, bits_1) / 64.0f)) );
            float distance_0 = dot(d_0, d_0);
            if(distance_0 < best_distance_0)
            {
                best_distance_0 = distance_0;
                best_0 = k_1;
            }
            k_1 = k_1 + 1U;
        }
        (*levels_0)[i_1] = best_0;
        float error_1 = error_0 + best_distance_0;
        i_1 = i_1 + 1U;
        error_0 = error_1;
    }
    return error_0;
}

void set_bit_0(array<uint, int(4)> thread* words_0, uint bit_0, uint value_0)
{
    (*words_0)[bit_0 >> 5U] = ((*words_0)[bit_0 >> 5U]) | ((value_0 & 1U) << (bit_0 & 31U));
    return;
}

uint block_index_0(uint3 id_1, KernelContext_0 thread* kernelContext_2)
{
    return kernelContext_2->pc_0->first_block_0 + id_1.y * kernelContext_2->pc_0->blocks_x_0 + id_1.x;
}

[[kernel]] void cs_astc(uint3 id_2 [[thread_position_in_grid]], Push_0 constant* pc_1 [[buffer(1)]], Bindless_default_0 constant* g_bindless_1 [[buffer(0)]])
{
    uint j_0;
    thread KernelContext_0 kernelContext_3;
    (&kernelContext_3)->pc_0 = pc_1;
    (&kernelContext_3)->g_bindless_0 = g_bindless_1;
    bool _S5 = outside_0(id_2, &kernelContext_3);
    if(_S5)
    {
        return;
    }
    thread array<float4, int(16)> texels_2;
    load_block_0(id_2.xy, &texels_2, &kernelContext_3);
    float4 _S6 = float4(0.0f, 0.0f, 0.0f, 0.0f);
    thread float4 mean_0 = _S6;
    bool has_alpha_0 = false;
    uint i_2 = 0U;
    for(;;)
    {
        if(i_2 < 16U)
        {
        }
        else
        {
            break;
        }
        if(has_alpha_0)
        {
            has_alpha_0 = true;
        }
        else
        {
            has_alpha_0 = (texels_2[i_2].w) < 254.5f;
        }
        mean_0 = mean_0 + texels_2[i_2];
        i_2 = i_2 + 1U;
    }
    mean_0 = mean_0 / float4(16.0f) ;
    if(!has_alpha_0)
    {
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
            texels_2[i_2].w = 255.0f;
            i_2 = i_2 + 1U;
        }
        mean_0.w = 255.0f;
    }
    int _S7;
    if(has_alpha_0)
    {
        _S7 = int(2);
    }
    else
    {
        _S7 = int(3);
    }
    uint bits_2 = uint(_S7);
    matrix<float,int(4),int(4)>  _S8 = matrix<float,int(4),int(4)> (0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f);
    float4 low_0 = texels_2[int(0)];
    float4 high_0 = texels_2[int(0)];
    i_2 = 0U;
    matrix<float,int(4),int(4)>  covariance_0 = _S8;
    for(;;)
    {
        if(i_2 < 16U)
        {
        }
        else
        {
            break;
        }
        float4 d_1 = texels_2[i_2] - mean_0;
        matrix<float,int(4),int(4)>  _S9 = covariance_0 + matrix<float,int(4),int(4)> (d_1 * float4(d_1.x) , d_1 * float4(d_1.y) , d_1 * float4(d_1.z) , d_1 * float4(d_1.w) );
        float4 _S10 = min(low_0, texels_2[i_2]);
        float4 _S11 = max(high_0, texels_2[i_2]);
        uint _S12 = i_2 + 1U;
        low_0 = _S10;
        high_0 = _S11;
        i_2 = _S12;
        covariance_0 = _S9;
    }
    float4 axis_0 = high_0 - low_0;
    float4 axis_1;
    if((dot(axis_0, axis_0)) < 9.99999997475242708e-07f)
    {
        axis_1 = float4(1.0f, 1.0f, 1.0f, 0.0f);
    }
    else
    {
        axis_1 = axis_0;
    }
    uint k_2 = 0U;
    for(;;)
    {
        if(k_2 < 8U)
        {
        }
        else
        {
            break;
        }
        float4 next_0 = (((axis_1) * (covariance_0)));
        float length2_0 = dot(next_0, next_0);
        if(length2_0 < 9.999999960041972e-13f)
        {
            break;
        }
        float4 _S13 = next_0 * float4(rsqrt(length2_0)) ;
        uint _S14 = k_2 + 1U;
        axis_1 = _S13;
        k_2 = _S14;
    }
    float4 axis_2 = normalize(axis_1);
    float t_min_0 = 1.00000001504746622e+30f;
    float t_max_0 = -1.00000001504746622e+30f;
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
        float t_0 = dot(texels_2[i_2] - mean_0, axis_2);
        float _S15 = min(t_min_0, t_0);
        float _S16 = max(t_max_0, t_0);
        uint _S17 = i_2 + 1U;
        t_min_0 = _S15;
        t_max_0 = _S16;
        i_2 = _S17;
    }
    float4 _S18 = float4(0.0f) ;
    float4 _S19 = float4(255.0f) ;
    float4 e0_1 = round(clamp(mean_0 + axis_2 * float4(t_min_0) , _S18, _S19));
    float4 e1_1 = round(clamp(mean_0 + axis_2 * float4(t_max_0) , _S18, _S19));
    thread array<float4, int(16)> _S20 = texels_2;
    thread array<uint, int(16)> levels_1;
    float _S21 = choose_weights_0(&_S20, e0_1, e1_1, bits_2, &levels_1);
    i_2 = 0U;
    float aa_0 = 0.0f;
    float bb_0 = 0.0f;
    float ab_0 = 0.0f;
    float4 ax_0 = _S6;
    float4 bx_0 = _S6;
    for(;;)
    {
        if(i_2 < 16U)
        {
        }
        else
        {
            break;
        }
        float b_0 = weight_value_0(levels_1[i_2], bits_2) / 64.0f;
        float a_0 = 1.0f - b_0;
        float aa_1 = aa_0 + a_0 * a_0;
        float bb_1 = bb_0 + b_0 * b_0;
        float ab_1 = ab_0 + a_0 * b_0;
        float4 ax_1 = ax_0 + float4(a_0)  * texels_2[i_2];
        float4 bx_1 = bx_0 + float4(b_0)  * texels_2[i_2];
        i_2 = i_2 + 1U;
        aa_0 = aa_1;
        bb_0 = bb_1;
        ab_0 = ab_1;
        ax_0 = ax_1;
        bx_0 = bx_1;
    }
    float det_0 = aa_0 * bb_0 - ab_0 * ab_0;
    float4 e1_2;
    float4 e0_2;
    if((abs(det_0)) > 9.99999997475242708e-07f)
    {
        float4 _S22 = float4(det_0) ;
        float4 r0_0 = round(clamp((ax_0 * float4(bb_0)  - bx_0 * float4(ab_0) ) / _S22, _S18, _S19));
        float4 r1_0 = round(clamp((bx_0 * float4(aa_0)  - ax_0 * float4(ab_0) ) / _S22, _S18, _S19));
        thread array<float4, int(16)> _S23 = texels_2;
        thread array<uint, int(16)> refined_levels_0;
        float _S24 = choose_weights_0(&_S23, r0_0, r1_0, bits_2, &refined_levels_0);
        if(_S24 < _S21)
        {
            levels_1 = refined_levels_0;
            e1_2 = r1_0;
            e0_2 = r0_0;
        }
        else
        {
            e1_2 = e1_1;
            e0_2 = e0_1;
        }
    }
    else
    {
        e1_2 = e1_1;
        e0_2 = e0_1;
    }
    uint _S25 = (1U << bits_2) - 1U;
    if((e1_2.x + e1_2.y + e1_2.z) < (e0_2.x + e0_2.y + e0_2.z))
    {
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
            levels_1[i_2] = _S25 - levels_1[i_2];
            i_2 = i_2 + 1U;
        }
        float4 _S26 = e0_2;
        e0_2 = e1_2;
        e1_2 = _S26;
    }
    thread array<uint, int(4)> words_1;
    words_1[int(0)] = 0U;
    words_1[int(1)] = 0U;
    words_1[int(2)] = 0U;
    words_1[int(3)] = 0U;
    if(has_alpha_0)
    {
        i_2 = 66U;
    }
    else
    {
        i_2 = 83U;
    }
    if(has_alpha_0)
    {
        k_2 = 12U;
    }
    else
    {
        k_2 = 8U;
    }
    words_1[int(0)] = i_2 | (k_2 << 13U);
    uint4 _S27 = uint4(e0_2);
    uint4 _S28 = uint4(e1_2);
    array<uint, int(8)> _S29 = { _S27.x, _S28.x, _S27.y, _S28.y, _S27.z, _S28.z, _S27.w, _S28.w };
    if(has_alpha_0)
    {
        _S7 = int(8);
    }
    else
    {
        _S7 = int(6);
    }
    uint _S30 = uint(_S7);
    uint v_0 = 0U;
    for(;;)
    {
        if(v_0 < _S30)
        {
        }
        else
        {
            break;
        }
        j_0 = 0U;
        for(;;)
        {
            if(j_0 < 8U)
            {
            }
            else
            {
                break;
            }
            set_bit_0(&words_1, 17U + 8U * v_0 + j_0, (_S29[v_0]) >> j_0);
            j_0 = j_0 + 1U;
        }
        v_0 = v_0 + 1U;
    }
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
        j_0 = 0U;
        for(;;)
        {
            if(j_0 < bits_2)
            {
            }
            else
            {
                break;
            }
            set_bit_0(&words_1, 127U - (i_2 * bits_2 + j_0), (levels_1[i_2]) >> j_0);
            j_0 = j_0 + 1U;
        }
        i_2 = i_2 + 1U;
    }
    uint32_t device* _S31 = (&(&kernelContext_3)->g_bindless_0->rw_buffers_0)->data_3[(&kernelContext_3)->pc_0->output_0];
    uint _S32 = block_index_0(id_2, &kernelContext_3);
    uint _S33 = _S32 * 16U;
    uint _S34 = words_1[int(1)];
    uint _S35 = words_1[int(2)];
    uint _S36 = words_1[int(3)];
    _S31[(_S33)>>2] = as_type<uint32_t>(words_1[int(0)]);
    _S31[(_S33 + 4U)>>2] = as_type<uint32_t>(_S34);
    _S31[(_S33 + 8U)>>2] = as_type<uint32_t>(_S35);
    _S31[(_S33 + 12U)>>2] = as_type<uint32_t>(_S36);
    return;
}

