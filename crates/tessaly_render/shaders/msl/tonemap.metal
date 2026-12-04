#include <metal_stdlib>
#include <metal_math>
#include <metal_texture>
using namespace metal;
struct Push_0
{
    uint hdr_texture_0;
    uint sampler_0;
    float exposure_0;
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

float4 sample_texture_0(uint texture_0, uint sampler_1, float2 uv_0, KernelContext_0 thread* kernelContext_0)
{
    return (((&kernelContext_0->g_bindless_0->textures_0)->data_0[texture_0]).sample(((&kernelContext_0->g_bindless_0->samplers_0)->data_1[sampler_1]), (uv_0)));
}

float3 pbr_neutral_0(float3 color_0)
{
    float _S1 = min(color_0.x, min(color_0.y, color_0.z));
    float offset_0;
    if(_S1 < 0.07999999821186066f)
    {
        offset_0 = _S1 - 6.25f * _S1 * _S1;
    }
    else
    {
        offset_0 = 0.03999999910593033f;
    }
    float3 _S2 = color_0 - float3(offset_0) ;
    float _S3 = max(_S2.x, max(_S2.y, _S2.z));
    if(_S3 < 0.75999999046325684f)
    {
        return _S2;
    }
    float new_peak_0 = 1.0f - 0.0576000027358532f / (_S3 + 0.24000000953674316f - 0.75999999046325684f);
    return mix(_S2 * float3((new_peak_0 / _S3)) , float3(new_peak_0) , float3((1.0f - 1.0f / (0.15000000596046448f * (_S3 - new_peak_0) + 1.0f))) );
}

struct pixelOutput_0
{
    float4 output_0 [[color(0)]];
};

struct pixelInput_0
{
    float2 uv_1 [[user(TEXCOORD)]];
};

[[fragment]] pixelOutput_0 fs_main(pixelInput_0 _S4 [[stage_in]], float4 position_0 [[position]], Push_0 constant* pc_1 [[buffer(1)]], Bindless_default_0 constant* g_bindless_1 [[buffer(0)]])
{
    thread KernelContext_0 kernelContext_1;
    (&kernelContext_1)->pc_0 = pc_1;
    (&kernelContext_1)->g_bindless_0 = g_bindless_1;
    float4 _S5 = sample_texture_0(pc_1->hdr_texture_0, pc_1->sampler_0, _S4.uv_1, &kernelContext_1);
    pixelOutput_0 _S6 = { float4(pbr_neutral_0(_S5.xyz * float3((&kernelContext_1)->pc_0->exposure_0) ), 1.0f) };
    return _S6;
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
    float _S7 = float((id_0 << 1U) & 2U);
    float _S8 = float(id_0 & 2U);
    thread VsOut_0 output_1;
    (&output_1)->position_2 = float4(float2(_S7, _S8) * float2(2.0f)  - float2(1.0f) , 0.0f, 1.0f);
    (&output_1)->uv_3 = float2(_S7, 1.0f - _S8);
    thread vs_main_Result_0 _S9;
    (&_S9)->position_1 = output_1.position_2;
    (&_S9)->uv_2 = output_1.uv_3;
    return _S9;
}

