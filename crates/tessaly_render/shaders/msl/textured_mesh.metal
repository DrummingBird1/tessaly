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
    _MatrixStorage_float4x4_ColMajornatural_0 mvp_0;
    float4 light_dir_0;
    uint texture_0;
    uint sampler_0;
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

float4 sample_texture_0(uint texture_1, uint sampler_1, float2 uv_0, KernelContext_0 thread* kernelContext_0)
{
    return (((&kernelContext_0->g_bindless_0->textures_0)->data_1[texture_1]).sample(((&kernelContext_0->g_bindless_0->samplers_0)->data_2[sampler_1]), (uv_0)));
}

struct pixelOutput_0
{
    float4 output_0 [[color(0)]];
};

struct pixelInput_0
{
    float3 normal_0 [[user(NORMAL)]];
    float2 uv_1 [[user(TEXCOORD)]];
};

[[fragment]] pixelOutput_0 fs_main(pixelInput_0 _S1 [[stage_in]], float4 position_0 [[position]], Push_natural_0 constant* pc_1 [[buffer(1)]], Bindless_default_0 constant* g_bindless_1 [[buffer(0)]])
{
    thread KernelContext_0 kernelContext_1;
    (&kernelContext_1)->pc_0 = pc_1;
    (&kernelContext_1)->g_bindless_0 = g_bindless_1;
    float4 _S2 = sample_texture_0(pc_1->texture_0, pc_1->sampler_0, _S1.uv_1, &kernelContext_1);
    pixelOutput_0 _S3 = { float4(_S2.xyz * float3((0.15000000596046448f + 0.85000002384185791f * saturate(dot(normalize(_S1.normal_0), normalize((&kernelContext_1)->pc_0->light_dir_0.xyz))))) , 1.0f) };
    return _S3;
}

struct vs_main_Result_0
{
    float4 position_1 [[position]];
    float3 normal_1 [[user(NORMAL)]];
    float2 uv_2 [[user(TEXCOORD)]];
};

struct vertexInput_0
{
    float3 position_2 [[attribute(0)]];
    float3 normal_2 [[attribute(1)]];
    float2 uv_3 [[attribute(2)]];
};

struct VsOut_0
{
    float4 position_3;
    float3 normal_3;
    float2 uv_4;
};

[[vertex]] vs_main_Result_0 vs_main(vertexInput_0 _S4 [[stage_in]], Push_natural_0 constant* pc_2 [[buffer(1)]], Bindless_default_0 constant* g_bindless_2 [[buffer(0)]])
{
    thread KernelContext_0 kernelContext_2;
    (&kernelContext_2)->pc_0 = pc_2;
    (&kernelContext_2)->g_bindless_0 = g_bindless_2;
    thread VsOut_0 output_1;
    (&output_1)->position_3 = (((float4(_S4.position_2, 1.0f)) * (matrix<float,int(4),int(4)> (pc_2->mvp_0.data_0[int(0)][int(0)], pc_2->mvp_0.data_0[int(1)][int(0)], pc_2->mvp_0.data_0[int(2)][int(0)], pc_2->mvp_0.data_0[int(3)][int(0)], pc_2->mvp_0.data_0[int(0)][int(1)], pc_2->mvp_0.data_0[int(1)][int(1)], pc_2->mvp_0.data_0[int(2)][int(1)], pc_2->mvp_0.data_0[int(3)][int(1)], pc_2->mvp_0.data_0[int(0)][int(2)], pc_2->mvp_0.data_0[int(1)][int(2)], pc_2->mvp_0.data_0[int(2)][int(2)], pc_2->mvp_0.data_0[int(3)][int(2)], pc_2->mvp_0.data_0[int(0)][int(3)], pc_2->mvp_0.data_0[int(1)][int(3)], pc_2->mvp_0.data_0[int(2)][int(3)], pc_2->mvp_0.data_0[int(3)][int(3)]))));
    (&output_1)->normal_3 = _S4.normal_2;
    (&output_1)->uv_4 = _S4.uv_3;
    thread vs_main_Result_0 _S5;
    (&_S5)->position_1 = output_1.position_3;
    (&_S5)->normal_1 = output_1.normal_3;
    (&_S5)->uv_2 = output_1.uv_4;
    return _S5;
}

