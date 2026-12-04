#include <metal_stdlib>
#include <metal_math>
#include <metal_texture>
using namespace metal;
struct Push_0
{
    uint texture_0;
    uint sampler_0;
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

float4 sample_texture_0(uint texture_1, uint sampler_1, float2 uv_0, KernelContext_0 thread* kernelContext_0)
{
    return (((&kernelContext_0->g_bindless_0->textures_0)->data_0[texture_1]).sample(((&kernelContext_0->g_bindless_0->samplers_0)->data_1[sampler_1]), (uv_0)));
}

struct pixelOutput_0
{
    float4 output_0 [[color(0)]];
};

struct pixelInput_0
{
    float2 uv_1 [[user(TEXCOORD)]];
};

[[fragment]] pixelOutput_0 fs_main(pixelInput_0 _S1 [[stage_in]], float4 position_0 [[position]], Push_0 constant* pc_1 [[buffer(1)]], Bindless_default_0 constant* g_bindless_1 [[buffer(0)]])
{
    thread KernelContext_0 kernelContext_1;
    (&kernelContext_1)->pc_0 = pc_1;
    (&kernelContext_1)->g_bindless_0 = g_bindless_1;
    float4 _S2 = sample_texture_0(pc_1->texture_0, pc_1->sampler_0, _S1.uv_1, &kernelContext_1);
    pixelOutput_0 _S3 = { _S2 };
    return _S3;
}

struct vs_main_Result_0
{
    float4 position_1 [[position]];
    float2 uv_2 [[user(TEXCOORD)]];
};

struct VsOut_0
{
    float4 position_2;
    float2 uv_3;
};

[[vertex]] vs_main_Result_0 vs_main(uint id_0 [[vertex_id]], Push_0 constant* pc_2 [[buffer(1)]], Bindless_default_0 constant* g_bindless_2 [[buffer(0)]])
{
    thread KernelContext_0 kernelContext_2;
    (&kernelContext_2)->pc_0 = pc_2;
    (&kernelContext_2)->g_bindless_0 = g_bindless_2;
    float _S4 = float((id_0 << 1U) & 2U);
    float _S5 = float(id_0 & 2U);
    thread VsOut_0 output_1;
    (&output_1)->position_2 = float4(float2(_S4, _S5) * float2(2.0f)  - float2(1.0f) , 0.0f, 1.0f);
    (&output_1)->uv_3 = float2(_S4, 1.0f - _S5);
    thread vs_main_Result_0 _S6;
    (&_S6)->position_1 = output_1.position_2;
    (&_S6)->uv_2 = output_1.uv_3;
    return _S6;
}

