// tessaly:threads cs_main 8 8 1
#include <metal_stdlib>
#include <metal_math>
#include <metal_texture>
using namespace metal;
struct Push_0
{
    uint buffer_0;
    float time_0;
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

[[kernel]] void cs_main(uint3 id_0 [[thread_position_in_grid]], Push_0 constant* pc_1 [[buffer(1)]], Bindless_default_0 constant* g_bindless_1 [[buffer(0)]])
{
    thread KernelContext_0 kernelContext_0;
    (&kernelContext_0)->pc_0 = pc_1;
    (&kernelContext_0)->g_bindless_0 = g_bindless_1;
    uint _S1 = id_0.x;
    bool _S2;
    if(_S1 >= 16U)
    {
        _S2 = true;
    }
    else
    {
        _S2 = (id_0.y) >= 16U;
    }
    if(_S2)
    {
        return;
    }
    float2 cell_0 = (float2(id_0.xy) + float2(0.5f) ) / float2(16.0f) ;
    uint _S3 = id_0.y;
    float checker_0;
    if(((_S1 ^ _S3) & 1U) == 0U)
    {
        checker_0 = 1.0f;
    }
    else
    {
        checker_0 = 0.60000002384185791f;
    }
    float _S4 = cell_0.y * checker_0;
    float _S5 = (0.5f + 0.5f * sin((&kernelContext_0)->pc_0->time_0)) * checker_0;
    uint32_t device* _S6 = (&(&kernelContext_0)->g_bindless_0->rw_buffers_0)->data_3[(&kernelContext_0)->pc_0->buffer_0];
    uint _S7 = (_S3 * 16U + _S1) * 16U;
    _S6[(_S7)>>2] = as_type<uint32_t>(cell_0.x * checker_0);
    _S6[(_S7 + 4U)>>2] = as_type<uint32_t>(_S4);
    _S6[(_S7 + 8U)>>2] = as_type<uint32_t>(_S5);
    _S6[(_S7 + 12U)>>2] = as_type<uint32_t>(1.0f);
    return;
}

struct pixelOutput_0
{
    float4 output_0 [[color(0)]];
};

struct pixelInput_0
{
    float2 uv_0 [[user(TEXCOORD)]];
};

[[fragment]] pixelOutput_0 fs_main(pixelInput_0 _S8 [[stage_in]], float4 position_0 [[position]], Push_0 constant* pc_2 [[buffer(1)]], Bindless_default_0 constant* g_bindless_2 [[buffer(0)]])
{
    thread KernelContext_0 kernelContext_1;
    (&kernelContext_1)->pc_0 = pc_2;
    (&kernelContext_1)->g_bindless_0 = g_bindless_2;
    uint2 cell_1 = min(uint2(_S8.uv_0 * float2(16.0f) ), uint2(15U) );
    uint32_t device* _S9 = (&g_bindless_2->buffers_0)->data_2[pc_2->buffer_0];
    uint _S10 = (cell_1.y * 16U + cell_1.x) * 16U;
    float _S11 = as_type<float>(_S9[(_S10)>>2]);
    float _S12 = as_type<float>(_S9[(_S10 + 4U)>>2]);
    float _S13 = as_type<float>(_S9[(_S10 + 8U)>>2]);
    float _S14 = as_type<float>(_S9[(_S10 + 12U)>>2]);
    pixelOutput_0 _S15 = { float4(_S11, _S12, _S13, _S14) };
    return _S15;
}

struct vs_main_Result_0
{
    float4 position_1 [[position]];
    float2 uv_1 [[user(TEXCOORD)]];
};

struct VsOut_0
{
    float4 position_2;
    float2 uv_2;
};

[[vertex]] vs_main_Result_0 vs_main(uint id_1 [[vertex_id]], Push_0 constant* pc_3 [[buffer(1)]], Bindless_default_0 constant* g_bindless_3 [[buffer(0)]])
{
    thread KernelContext_0 kernelContext_2;
    (&kernelContext_2)->pc_0 = pc_3;
    (&kernelContext_2)->g_bindless_0 = g_bindless_3;
    float _S16 = float((id_1 << 1U) & 2U);
    float _S17 = float(id_1 & 2U);
    thread VsOut_0 output_1;
    (&output_1)->position_2 = float4(float2(_S16, _S17) * float2(2.0f)  - float2(1.0f) , 0.0f, 1.0f);
    (&output_1)->uv_2 = float2(_S16, 1.0f - _S17);
    thread vs_main_Result_0 _S18;
    (&_S18)->position_1 = output_1.position_2;
    (&_S18)->uv_1 = output_1.uv_2;
    return _S18;
}

