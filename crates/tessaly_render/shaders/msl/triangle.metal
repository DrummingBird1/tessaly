#include <metal_stdlib>
#include <metal_math>
#include <metal_texture>
using namespace metal;
struct pixelOutput_0
{
    float4 output_0 [[color(0)]];
};

struct pixelInput_0
{
    float3 color_0 [[user(COLOR)]];
};

struct Push_0
{
    float angle_0;
    float aspect_0;
};

[[fragment]] pixelOutput_0 fs_main(pixelInput_0 _S1 [[stage_in]], float4 position_0 [[position]], Push_0 constant* pc_0 [[buffer(0)]])
{
    pixelOutput_0 _S2 = { float4(_S1.color_0, 1.0f) };
    return _S2;
}

struct vs_main_Result_0
{
    float4 position_1 [[position]];
    float3 color_1 [[user(COLOR)]];
};

struct vertexInput_0
{
    float2 position_2 [[attribute(0)]];
    float3 color_2 [[attribute(1)]];
};

struct VsOut_0
{
    float4 position_3;
    float3 color_3;
};

[[vertex]] vs_main_Result_0 vs_main(vertexInput_0 _S3 [[stage_in]], Push_0 constant* pc_1 [[buffer(0)]])
{
    float c_0 = cos(pc_1->angle_0);
    float s_0 = sin(pc_1->angle_0);
    float _S4 = _S3.position_2.x;
    float _S5 = _S3.position_2.y;
    thread float2 p_0 = float2(c_0 * _S4 - s_0 * _S5, s_0 * _S4 + c_0 * _S5) * float2(min(1.0f, pc_1->aspect_0)) ;
    p_0.x = p_0.x / pc_1->aspect_0;
    thread VsOut_0 output_1;
    (&output_1)->position_3 = float4(p_0, 0.0f, 1.0f);
    (&output_1)->color_3 = _S3.color_2;
    thread vs_main_Result_0 _S6;
    (&_S6)->position_1 = output_1.position_3;
    (&_S6)->color_1 = output_1.color_3;
    return _S6;
}

