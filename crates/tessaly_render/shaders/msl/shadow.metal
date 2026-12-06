#include <metal_stdlib>
#include <metal_math>
#include <metal_texture>
using namespace metal;
struct _MatrixStorage_float4x4_ColMajornatural_0
{
    array<float4, int(4)> data_0;
};

struct Push_natural_0
{
    _MatrixStorage_float4x4_ColMajornatural_0 model_0;
    uint frame_buffer_0;
    uint frame_offset_0;
    uint material_buffer_0;
    uint material_index_0;
    uint sampler_0;
    uint extra0_0;
    uint extra1_0;
};

struct _Array_default_Texture2D16384_0
{
    array<texture2d<float, access::sample>, int(16384)> data_1;
};

struct _Array_default_SamplerState1024_0
{
    array<sampler, int(1024)> data_2;
};

struct _Array_default_ByteAddressBuffer16384_0
{
    array<uint32_t device*, int(16384)> data_3;
};

struct _Array_default_RWByteAddressBuffer16384_0
{
    array<uint32_t device*, int(16384)> data_4;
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
    Push_natural_0 constant* pc_0;
    Bindless_default_0 constant* g_bindless_0;
};

float4 cascade_transform_0(uint cascade_0, float4 v_0, KernelContext_0 thread* kernelContext_0)
{
    uint32_t device* _S1 = (&kernelContext_0->g_bindless_0->buffers_0)->data_3[kernelContext_0->pc_0->frame_buffer_0];
    uint offset_0 = kernelContext_0->pc_0->frame_offset_0 + 208U + cascade_0 * 64U;
    float _S2 = as_type<float>(_S1[(offset_0)>>2]);
    float _S3 = as_type<float>(_S1[(offset_0 + 4U)>>2]);
    float _S4 = as_type<float>(_S1[(offset_0 + 8U)>>2]);
    float _S5 = as_type<float>(_S1[(offset_0 + 12U)>>2]);
    float4 _S6 = float4(_S2, _S3, _S4, _S5) * float4(v_0.x) ;
    uint _S7 = offset_0 + 16U;
    float _S8 = as_type<float>(_S1[(_S7)>>2]);
    float _S9 = as_type<float>(_S1[(_S7 + 4U)>>2]);
    float _S10 = as_type<float>(_S1[(_S7 + 8U)>>2]);
    float _S11 = as_type<float>(_S1[(_S7 + 12U)>>2]);
    float4 _S12 = _S6 + float4(_S8, _S9, _S10, _S11) * float4(v_0.y) ;
    uint _S13 = offset_0 + 32U;
    float _S14 = as_type<float>(_S1[(_S13)>>2]);
    float _S15 = as_type<float>(_S1[(_S13 + 4U)>>2]);
    float _S16 = as_type<float>(_S1[(_S13 + 8U)>>2]);
    float _S17 = as_type<float>(_S1[(_S13 + 12U)>>2]);
    float4 _S18 = _S12 + float4(_S14, _S15, _S16, _S17) * float4(v_0.z) ;
    uint _S19 = offset_0 + 48U;
    float _S20 = as_type<float>(_S1[(_S19)>>2]);
    float _S21 = as_type<float>(_S1[(_S19 + 4U)>>2]);
    float _S22 = as_type<float>(_S1[(_S19 + 8U)>>2]);
    float _S23 = as_type<float>(_S1[(_S19 + 12U)>>2]);
    return _S18 + float4(_S20, _S21, _S22, _S23) * float4(v_0.w) ;
}

struct Material_0
{
    float4 base_color_0;
    float4 emissive_normal_scale_0;
    float4 params_0;
    uint4 textures0_0;
    uint4 textures1_0;
};

Material_0 material_0(KernelContext_0 thread* kernelContext_1)
{
    uint offset_1 = kernelContext_1->pc_0->material_index_0 * 80U;
    uint32_t device* _S24 = (&kernelContext_1->g_bindless_0->buffers_0)->data_3[kernelContext_1->pc_0->material_buffer_0];
    float _S25 = as_type<float>(_S24[(offset_1)>>2]);
    float _S26 = as_type<float>(_S24[(offset_1 + 4U)>>2]);
    float _S27 = as_type<float>(_S24[(offset_1 + 8U)>>2]);
    float _S28 = as_type<float>(_S24[(offset_1 + 12U)>>2]);
    float4 _S29 = float4(_S25, _S26, _S27, _S28);
    float _S30 = as_type<float>(_S24[(offset_1 + 16U)>>2]);
    float _S31 = as_type<float>(_S24[(offset_1 + 20U)>>2]);
    float _S32 = as_type<float>(_S24[(offset_1 + 24U)>>2]);
    float _S33 = as_type<float>(_S24[(offset_1 + 28U)>>2]);
    float4 _S34 = float4(_S30, _S31, _S32, _S33);
    float _S35 = as_type<float>(_S24[(offset_1 + 32U)>>2]);
    float _S36 = as_type<float>(_S24[(offset_1 + 36U)>>2]);
    float _S37 = as_type<float>(_S24[(offset_1 + 40U)>>2]);
    float _S38 = as_type<float>(_S24[(offset_1 + 44U)>>2]);
    float4 _S39 = float4(_S35, _S36, _S37, _S38);
    uint _S40 = as_type<uint>(_S24[(offset_1 + 48U)>>2]);
    uint _S41 = as_type<uint>(_S24[(offset_1 + 52U)>>2]);
    uint _S42 = as_type<uint>(_S24[(offset_1 + 56U)>>2]);
    uint _S43 = as_type<uint>(_S24[(offset_1 + 60U)>>2]);
    uint4 _S44 = uint4(_S40, _S41, _S42, _S43);
    uint _S45 = as_type<uint>(_S24[(offset_1 + 64U)>>2]);
    uint _S46 = as_type<uint>(_S24[(offset_1 + 68U)>>2]);
    uint _S47 = as_type<uint>(_S24[(offset_1 + 72U)>>2]);
    uint _S48 = as_type<uint>(_S24[(offset_1 + 76U)>>2]);
    Material_0 _S49 = { _S29, _S34, _S39, _S44, uint4(_S45, _S46, _S47, _S48) };
    return _S49;
}

float4 sample_texture_0(uint texture_0, uint sampler_1, float2 uv_0, KernelContext_0 thread* kernelContext_2)
{
    return (((&kernelContext_2->g_bindless_0->textures_0)->data_1[texture_0]).sample(((&kernelContext_2->g_bindless_0->samplers_0)->data_2[sampler_1]), (uv_0)));
}

float4 sample_or_0(uint texture_1, float2 uv_1, float4 fallback_0, KernelContext_0 thread* kernelContext_3)
{
    if(texture_1 == 4294967295U)
    {
        return fallback_0;
    }
    float4 _S50 = sample_texture_0(texture_1, kernelContext_3->pc_0->sampler_0, uv_1, kernelContext_3);
    return _S50;
}

struct pixelInput_0
{
    float2 uv_2 [[user(TEXCOORD)]];
};

[[fragment]] void fs_masked(pixelInput_0 _S51 [[stage_in]], float4 position_0 [[position]], Push_natural_0 constant* pc_1 [[buffer(1)]], Bindless_default_0 constant* g_bindless_1 [[buffer(0)]])
{
    thread KernelContext_0 kernelContext_4;
    (&kernelContext_4)->pc_0 = pc_1;
    (&kernelContext_4)->g_bindless_0 = g_bindless_1;
    Material_0 _S52 = material_0(&kernelContext_4);
    float _S53 = _S52.base_color_0.w;
    float4 _S54 = sample_or_0(_S52.textures0_0.x, _S51.uv_2, float4(1.0f, 1.0f, 1.0f, 1.0f), &kernelContext_4);
    if((_S53 * _S54.w) < (_S52.params_0.w))
    {
        discard_fragment();
    }
    return;
}

struct vs_main_Result_0
{
    float4 position_1 [[position]];
    float2 uv_3 [[user(TEXCOORD)]];
};

struct vertexInput_0
{
    float3 position_2 [[attribute(0)]];
    float2 uv_4 [[attribute(3)]];
};

struct VsOut_0
{
    float4 position_3;
    float2 uv_5;
};

[[vertex]] vs_main_Result_0 vs_main(vertexInput_0 _S55 [[stage_in]], Push_natural_0 constant* pc_2 [[buffer(1)]], Bindless_default_0 constant* g_bindless_2 [[buffer(0)]])
{
    thread KernelContext_0 kernelContext_5;
    (&kernelContext_5)->pc_0 = pc_2;
    (&kernelContext_5)->g_bindless_0 = g_bindless_2;
    thread VsOut_0 output_0;
    float4 _S56 = cascade_transform_0(pc_2->extra0_0, (((float4(_S55.position_2, 1.0f)) * (matrix<float,int(4),int(4)> (pc_2->model_0.data_0[int(0)][int(0)], pc_2->model_0.data_0[int(1)][int(0)], pc_2->model_0.data_0[int(2)][int(0)], pc_2->model_0.data_0[int(3)][int(0)], pc_2->model_0.data_0[int(0)][int(1)], pc_2->model_0.data_0[int(1)][int(1)], pc_2->model_0.data_0[int(2)][int(1)], pc_2->model_0.data_0[int(3)][int(1)], pc_2->model_0.data_0[int(0)][int(2)], pc_2->model_0.data_0[int(1)][int(2)], pc_2->model_0.data_0[int(2)][int(2)], pc_2->model_0.data_0[int(3)][int(2)], pc_2->model_0.data_0[int(0)][int(3)], pc_2->model_0.data_0[int(1)][int(3)], pc_2->model_0.data_0[int(2)][int(3)], pc_2->model_0.data_0[int(3)][int(3)])))), &kernelContext_5);
    (&output_0)->position_3 = _S56;
    (&output_0)->uv_5 = _S55.uv_4;
    thread vs_main_Result_0 _S57;
    (&_S57)->position_1 = output_0.position_3;
    (&_S57)->uv_3 = output_0.uv_5;
    return _S57;
}

