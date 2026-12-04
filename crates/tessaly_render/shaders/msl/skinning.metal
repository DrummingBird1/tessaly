// tessaly:threads cs_main 64 1 1
#include <metal_stdlib>
#include <metal_math>
#include <metal_texture>
using namespace metal;

template<typename T, int A, int B>
matrix<T,A,B> _slang_matrixCompMult(matrix<T,A,B> m1, matrix<T,A,B> m2)
{
    matrix<T,A,B> result;
    for (int i = 0; i < A; i++)
        result[i] = m1[i] * m2[i];
    return result;
}

struct SkinPush_0
{
    uint source_0;
    uint weights_0;
    uint joints_0;
    uint joint_offset_0;
    uint joint_count_0;
    uint target_0;
    uint target_offset_0;
    uint vertex_count_0;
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
    SkinPush_0 constant* pc_0;
    Bindless_default_0 constant* g_bindless_0;
};

matrix<float,int(4),int(4)>  joint_matrix_0(uint32_t device* joints_1, uint joint_0, KernelContext_0 thread* kernelContext_0)
{
    uint offset_0 = kernelContext_0->pc_0->joint_offset_0 + min(joint_0, kernelContext_0->pc_0->joint_count_0 - 1U) * 64U;
    float _S1 = as_type<float>(joints_1[(offset_0)>>2]);
    float _S2 = as_type<float>(joints_1[(offset_0 + 4U)>>2]);
    float _S3 = as_type<float>(joints_1[(offset_0 + 8U)>>2]);
    float _S4 = as_type<float>(joints_1[(offset_0 + 12U)>>2]);
    uint _S5 = offset_0 + 16U;
    float _S6 = as_type<float>(joints_1[(_S5)>>2]);
    float _S7 = as_type<float>(joints_1[(_S5 + 4U)>>2]);
    float _S8 = as_type<float>(joints_1[(_S5 + 8U)>>2]);
    float _S9 = as_type<float>(joints_1[(_S5 + 12U)>>2]);
    uint _S10 = offset_0 + 32U;
    float _S11 = as_type<float>(joints_1[(_S10)>>2]);
    float _S12 = as_type<float>(joints_1[(_S10 + 4U)>>2]);
    float _S13 = as_type<float>(joints_1[(_S10 + 8U)>>2]);
    float _S14 = as_type<float>(joints_1[(_S10 + 12U)>>2]);
    uint _S15 = offset_0 + 48U;
    float _S16 = as_type<float>(joints_1[(_S15)>>2]);
    float _S17 = as_type<float>(joints_1[(_S15 + 4U)>>2]);
    float _S18 = as_type<float>(joints_1[(_S15 + 8U)>>2]);
    float _S19 = as_type<float>(joints_1[(_S15 + 12U)>>2]);
    return matrix<float,int(4),int(4)> (_S1, _S6, _S11, _S16, _S2, _S7, _S12, _S17, _S3, _S8, _S13, _S18, _S4, _S9, _S14, _S19);
}

[[kernel]] void cs_main(uint3 id_0 [[thread_position_in_grid]], SkinPush_0 constant* pc_1 [[buffer(1)]], Bindless_default_0 constant* g_bindless_1 [[buffer(0)]])
{
    thread KernelContext_0 kernelContext_1;
    (&kernelContext_1)->pc_0 = pc_1;
    (&kernelContext_1)->g_bindless_0 = g_bindless_1;
    uint v_0 = id_0.x;
    if(v_0 >= (pc_1->vertex_count_0))
    {
        return;
    }
    uint32_t device* _S20 = (&(&kernelContext_1)->g_bindless_0->buffers_0)->data_2[(&kernelContext_1)->pc_0->source_0];
    uint32_t device* _S21 = (&(&kernelContext_1)->g_bindless_0->buffers_0)->data_2[(&kernelContext_1)->pc_0->weights_0];
    uint32_t device* _S22 = (&(&kernelContext_1)->g_bindless_0->buffers_0)->data_2[(&kernelContext_1)->pc_0->joints_0];
    uint base_0 = v_0 * 48U;
    float _S23 = as_type<float>(_S20[(base_0)>>2]);
    float _S24 = as_type<float>(_S20[(base_0 + 4U)>>2]);
    float _S25 = as_type<float>(_S20[(base_0 + 8U)>>2]);
    float3 _S26 = float3(_S23, _S24, _S25);
    uint _S27 = base_0 + 12U;
    float _S28 = as_type<float>(_S20[(_S27)>>2]);
    float _S29 = as_type<float>(_S20[(_S27 + 4U)>>2]);
    float _S30 = as_type<float>(_S20[(_S27 + 8U)>>2]);
    float3 _S31 = float3(_S28, _S29, _S30);
    uint _S32 = base_0 + 24U;
    float _S33 = as_type<float>(_S20[(_S32)>>2]);
    float _S34 = as_type<float>(_S20[(_S32 + 4U)>>2]);
    float _S35 = as_type<float>(_S20[(_S32 + 8U)>>2]);
    float _S36 = as_type<float>(_S20[(_S32 + 12U)>>2]);
    uint _S37 = base_0 + 40U;
    float _S38 = as_type<float>(_S20[(_S37)>>2]);
    float _S39 = as_type<float>(_S20[(_S37 + 4U)>>2]);
    uint _S40 = v_0 * 24U;
    uint _S41 = as_type<uint>(_S21[(_S40)>>2]);
    uint _S42 = as_type<uint>(_S21[(_S40 + 4U)>>2]);
    uint _S43 = _S41 & 65535U;
    uint _S44 = _S41 >> 16U;
    uint _S45 = _S42 & 65535U;
    uint _S46 = _S42 >> 16U;
    uint _S47 = _S40 + 8U;
    float _S48 = as_type<float>(_S21[(_S47)>>2]);
    float _S49 = as_type<float>(_S21[(_S47 + 4U)>>2]);
    float _S50 = as_type<float>(_S21[(_S47 + 8U)>>2]);
    float _S51 = as_type<float>(_S21[(_S47 + 12U)>>2]);
    matrix<float,int(4),int(4)>  _S52 = joint_matrix_0(_S22, _S43, &kernelContext_1);
    matrix<float,int(4),int(4)>  _S53 = _slang_matrixCompMult(_S52, matrix<float,int(4),int(4)> (_S48, _S48, _S48, _S48, _S48, _S48, _S48, _S48, _S48, _S48, _S48, _S48, _S48, _S48, _S48, _S48));
    matrix<float,int(4),int(4)>  _S54 = joint_matrix_0(_S22, _S44, &kernelContext_1);
    matrix<float,int(4),int(4)>  _S55 = _S53 + _slang_matrixCompMult(_S54, matrix<float,int(4),int(4)> (_S49, _S49, _S49, _S49, _S49, _S49, _S49, _S49, _S49, _S49, _S49, _S49, _S49, _S49, _S49, _S49));
    matrix<float,int(4),int(4)>  _S56 = joint_matrix_0(_S22, _S45, &kernelContext_1);
    matrix<float,int(4),int(4)>  _S57 = _S55 + _slang_matrixCompMult(_S56, matrix<float,int(4),int(4)> (_S50, _S50, _S50, _S50, _S50, _S50, _S50, _S50, _S50, _S50, _S50, _S50, _S50, _S50, _S50, _S50));
    matrix<float,int(4),int(4)>  _S58 = joint_matrix_0(_S22, _S46, &kernelContext_1);
    matrix<float,int(4),int(4)>  m_0 = _S57 + _slang_matrixCompMult(_S58, matrix<float,int(4),int(4)> (_S51, _S51, _S51, _S51, _S51, _S51, _S51, _S51, _S51, _S51, _S51, _S51, _S51, _S51, _S51, _S51));
    float3 p_0 = (((float4(_S26, 1.0f)) * (m_0))).xyz;
    float3 r0_0 = m_0[int(0)].xyz;
    float3 r1_0 = m_0[int(1)].xyz;
    float3 r2_0 = m_0[int(2)].xyz;
    float3 _S59 = cross(r1_0, r2_0);
    float3 _S60 = (((_S31) * (matrix<float,int(3),int(3)> (_S59, cross(r2_0, r0_0), cross(r0_0, r1_0)))));
    float _S61;
    if((dot(r0_0, _S59)) < 0.0f)
    {
        _S61 = -1.0f;
    }
    else
    {
        _S61 = 1.0f;
    }
    float3 n_0 = normalize(_S60 * float3(_S61) );
    float3 t_0 = normalize((((float4(float3(_S33, _S34, _S35), 0.0f)) * (m_0))).xyz);
    uint32_t device* _S62 = (&(&kernelContext_1)->g_bindless_0->rw_buffers_0)->data_3[(&kernelContext_1)->pc_0->target_0];
    uint out_base_0 = (&kernelContext_1)->pc_0->target_offset_0 + base_0;
    _S62[(out_base_0)>>2] = as_type<uint32_t>(p_0[int(0)]);
    _S62[(out_base_0 + 4U)>>2] = as_type<uint32_t>(p_0[int(1)]);
    _S62[(out_base_0 + 8U)>>2] = as_type<uint32_t>(p_0[int(2)]);
    uint _S63 = out_base_0 + 12U;
    _S62[(_S63)>>2] = as_type<uint32_t>(n_0[int(0)]);
    _S62[(_S63 + 4U)>>2] = as_type<uint32_t>(n_0[int(1)]);
    _S62[(_S63 + 8U)>>2] = as_type<uint32_t>(n_0[int(2)]);
    uint _S64 = out_base_0 + 24U;
    _S62[(_S64)>>2] = as_type<uint32_t>(t_0[int(0)]);
    _S62[(_S64 + 4U)>>2] = as_type<uint32_t>(t_0[int(1)]);
    _S62[(_S64 + 8U)>>2] = as_type<uint32_t>(t_0[int(2)]);
    _S62[(_S64 + 12U)>>2] = as_type<uint32_t>(_S36);
    uint _S65 = out_base_0 + 40U;
    _S62[(_S65)>>2] = as_type<uint32_t>(_S38);
    _S62[(_S65 + 4U)>>2] = as_type<uint32_t>(_S39);
    return;
}

