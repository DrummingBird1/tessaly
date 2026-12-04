#include <metal_stdlib>
#include <metal_math>
#include <metal_texture>
using namespace metal;
struct Push_0
{
    float2 screen_size_0;
    uint texture_0;
    uint sampler_0;
    uint srgb_target_0;
    uint linear_texture_0;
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

float3 gamma_from_linear_0(float3 linear_0)
{
    return select(float3(1.0549999475479126f)  * pow(linear_0, float3(0.4166666567325592f) ) - float3(0.05499999970197678f) , linear_0 * float3(12.92000007629394531f) , linear_0 <= (float3(0.00313080009073019f) ));
}

float3 linear_from_gamma_0(float3 gamma_0)
{
    return select(pow((gamma_0 + float3(0.05499999970197678f) ) / float3(1.0549999475479126f) , float3(2.40000009536743164f) ), gamma_0 / float3(12.92000007629394531f) , gamma_0 <= (float3(0.04044999927282333f) ));
}

struct pixelOutput_0
{
    float4 output_0 [[color(0)]];
};

struct pixelInput_0
{
    float2 uv_1 [[user(TEXCOORD)]];
    float4 color_0 [[user(COLOR)]];
};

[[fragment]] pixelOutput_0 fs_main(pixelInput_0 _S1 [[stage_in]], float4 position_0 [[position]], Push_0 constant* pc_1 [[buffer(1)]], Bindless_default_0 constant* g_bindless_1 [[buffer(0)]])
{
    thread KernelContext_0 kernelContext_1;
    (&kernelContext_1)->pc_0 = pc_1;
    (&kernelContext_1)->g_bindless_0 = g_bindless_1;
    float4 _S2 = sample_texture_0(pc_1->texture_0, pc_1->sampler_0, _S1.uv_1, &kernelContext_1);
    thread float4 texel_0 = _S2;
    if(((&kernelContext_1)->pc_0->linear_texture_0) != 0U)
    {
        texel_0.xyz = gamma_from_linear_0(texel_0.xyz);
    }
    thread float4 color_1 = _S1.color_0 * texel_0;
    if(((&kernelContext_1)->pc_0->srgb_target_0) != 0U)
    {
        color_1.xyz = linear_from_gamma_0(color_1.xyz);
    }
    pixelOutput_0 _S3 = { color_1 };
    return _S3;
}

struct vs_main_Result_0
{
    float4 position_1 [[position]];
    float2 uv_2 [[user(TEXCOORD)]];
    float4 color_2 [[user(COLOR)]];
};

struct vertexInput_0
{
    float2 position_2 [[attribute(0)]];
    float2 uv_3 [[attribute(1)]];
    float4 color_3 [[attribute(2)]];
};

struct VsOut_0
{
    float4 position_3;
    float2 uv_4;
    float4 color_4;
};

[[vertex]] vs_main_Result_0 vs_main(vertexInput_0 _S4 [[stage_in]], Push_0 constant* pc_2 [[buffer(1)]], Bindless_default_0 constant* g_bindless_2 [[buffer(0)]])
{
    thread KernelContext_0 kernelContext_2;
    (&kernelContext_2)->pc_0 = pc_2;
    (&kernelContext_2)->g_bindless_0 = g_bindless_2;
    float2 ndc_0 = _S4.position_2 / pc_2->screen_size_0 * float2(2.0f)  - float2(1.0f) ;
    thread VsOut_0 output_1;
    (&output_1)->position_3 = float4(ndc_0.x, - ndc_0.y, 0.0f, 1.0f);
    (&output_1)->uv_4 = _S4.uv_3;
    (&output_1)->color_4 = _S4.color_3;
    thread vs_main_Result_0 _S5;
    (&_S5)->position_1 = output_1.position_3;
    (&_S5)->uv_2 = output_1.uv_4;
    (&_S5)->color_2 = output_1.color_4;
    return _S5;
}

