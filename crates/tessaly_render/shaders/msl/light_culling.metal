// tessaly:threads cs_main 64 1 1
#include <metal_stdlib>
#include <metal_math>
#include <metal_texture>
using namespace metal;
struct FrameData_0
{
    array<float4, int(4)> view_projection_0;
    float4 camera_position_0;
    float4 sun_direction_0;
    float4 sun_radiance_0;
    float4 sky_color_0;
    float4 ground_color_0;
    float4 camera_forward_0;
    float4 cascade_splits_0;
    float4 cascade_texels_0;
    float4 shadow_params_0;
    array<float4, int(16)> cascades_0;
    float4 cluster_params_0;
    float4 cluster_screen_0;
    uint4 cluster_info_0;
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

struct _MatrixStorage_float4x4_ColMajornatural_0
{
    array<float4, int(4)> data_4;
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

struct KernelContext_0
{
    Bindless_default_0 constant* g_bindless_0;
    Push_natural_0 constant* pc_0;
};

FrameData_0 frame_data_0(KernelContext_0 thread* kernelContext_0)
{
    uint32_t device* _S1 = (&kernelContext_0->g_bindless_0->buffers_0)->data_2[kernelContext_0->pc_0->frame_buffer_0];
    uint _S2 = kernelContext_0->pc_0->frame_offset_0;
    float _S3 = as_type<float>(_S1[(kernelContext_0->pc_0->frame_offset_0)>>2]);
    float _S4 = as_type<float>(_S1[(_S2 + 4U)>>2]);
    float _S5 = as_type<float>(_S1[(_S2 + 8U)>>2]);
    float _S6 = as_type<float>(_S1[(_S2 + 12U)>>2]);
    float4 _S7 = float4(_S3, _S4, _S5, _S6);
    float _S8 = as_type<float>(_S1[(_S2 + 16U)>>2]);
    float _S9 = as_type<float>(_S1[(_S2 + 20U)>>2]);
    float _S10 = as_type<float>(_S1[(_S2 + 24U)>>2]);
    float _S11 = as_type<float>(_S1[(_S2 + 28U)>>2]);
    float4 _S12 = float4(_S8, _S9, _S10, _S11);
    float _S13 = as_type<float>(_S1[(_S2 + 32U)>>2]);
    float _S14 = as_type<float>(_S1[(_S2 + 36U)>>2]);
    float _S15 = as_type<float>(_S1[(_S2 + 40U)>>2]);
    float _S16 = as_type<float>(_S1[(_S2 + 44U)>>2]);
    float4 _S17 = float4(_S13, _S14, _S15, _S16);
    float _S18 = as_type<float>(_S1[(_S2 + 48U)>>2]);
    float _S19 = as_type<float>(_S1[(_S2 + 52U)>>2]);
    float _S20 = as_type<float>(_S1[(_S2 + 56U)>>2]);
    float _S21 = as_type<float>(_S1[(_S2 + 60U)>>2]);
    array<float4, int(4)> _S22 = { _S7, _S12, _S17, float4(_S18, _S19, _S20, _S21) };
    float _S23 = as_type<float>(_S1[(_S2 + 64U)>>2]);
    float _S24 = as_type<float>(_S1[(_S2 + 68U)>>2]);
    float _S25 = as_type<float>(_S1[(_S2 + 72U)>>2]);
    float _S26 = as_type<float>(_S1[(_S2 + 76U)>>2]);
    float4 _S27 = float4(_S23, _S24, _S25, _S26);
    float _S28 = as_type<float>(_S1[(_S2 + 80U)>>2]);
    float _S29 = as_type<float>(_S1[(_S2 + 84U)>>2]);
    float _S30 = as_type<float>(_S1[(_S2 + 88U)>>2]);
    float _S31 = as_type<float>(_S1[(_S2 + 92U)>>2]);
    float4 _S32 = float4(_S28, _S29, _S30, _S31);
    float _S33 = as_type<float>(_S1[(_S2 + 96U)>>2]);
    float _S34 = as_type<float>(_S1[(_S2 + 100U)>>2]);
    float _S35 = as_type<float>(_S1[(_S2 + 104U)>>2]);
    float _S36 = as_type<float>(_S1[(_S2 + 108U)>>2]);
    float4 _S37 = float4(_S33, _S34, _S35, _S36);
    float _S38 = as_type<float>(_S1[(_S2 + 112U)>>2]);
    float _S39 = as_type<float>(_S1[(_S2 + 116U)>>2]);
    float _S40 = as_type<float>(_S1[(_S2 + 120U)>>2]);
    float _S41 = as_type<float>(_S1[(_S2 + 124U)>>2]);
    float4 _S42 = float4(_S38, _S39, _S40, _S41);
    float _S43 = as_type<float>(_S1[(_S2 + 128U)>>2]);
    float _S44 = as_type<float>(_S1[(_S2 + 132U)>>2]);
    float _S45 = as_type<float>(_S1[(_S2 + 136U)>>2]);
    float _S46 = as_type<float>(_S1[(_S2 + 140U)>>2]);
    float4 _S47 = float4(_S43, _S44, _S45, _S46);
    float _S48 = as_type<float>(_S1[(_S2 + 144U)>>2]);
    float _S49 = as_type<float>(_S1[(_S2 + 148U)>>2]);
    float _S50 = as_type<float>(_S1[(_S2 + 152U)>>2]);
    float _S51 = as_type<float>(_S1[(_S2 + 156U)>>2]);
    float4 _S52 = float4(_S48, _S49, _S50, _S51);
    float _S53 = as_type<float>(_S1[(_S2 + 160U)>>2]);
    float _S54 = as_type<float>(_S1[(_S2 + 164U)>>2]);
    float _S55 = as_type<float>(_S1[(_S2 + 168U)>>2]);
    float _S56 = as_type<float>(_S1[(_S2 + 172U)>>2]);
    float4 _S57 = float4(_S53, _S54, _S55, _S56);
    float _S58 = as_type<float>(_S1[(_S2 + 176U)>>2]);
    float _S59 = as_type<float>(_S1[(_S2 + 180U)>>2]);
    float _S60 = as_type<float>(_S1[(_S2 + 184U)>>2]);
    float _S61 = as_type<float>(_S1[(_S2 + 188U)>>2]);
    float4 _S62 = float4(_S58, _S59, _S60, _S61);
    float _S63 = as_type<float>(_S1[(_S2 + 192U)>>2]);
    float _S64 = as_type<float>(_S1[(_S2 + 196U)>>2]);
    float _S65 = as_type<float>(_S1[(_S2 + 200U)>>2]);
    float _S66 = as_type<float>(_S1[(_S2 + 204U)>>2]);
    float4 _S67 = float4(_S63, _S64, _S65, _S66);
    float _S68 = as_type<float>(_S1[(_S2 + 208U)>>2]);
    float _S69 = as_type<float>(_S1[(_S2 + 212U)>>2]);
    float _S70 = as_type<float>(_S1[(_S2 + 216U)>>2]);
    float _S71 = as_type<float>(_S1[(_S2 + 220U)>>2]);
    float4 _S72 = float4(_S68, _S69, _S70, _S71);
    float _S73 = as_type<float>(_S1[(_S2 + 224U)>>2]);
    float _S74 = as_type<float>(_S1[(_S2 + 228U)>>2]);
    float _S75 = as_type<float>(_S1[(_S2 + 232U)>>2]);
    float _S76 = as_type<float>(_S1[(_S2 + 236U)>>2]);
    float4 _S77 = float4(_S73, _S74, _S75, _S76);
    float _S78 = as_type<float>(_S1[(_S2 + 240U)>>2]);
    float _S79 = as_type<float>(_S1[(_S2 + 244U)>>2]);
    float _S80 = as_type<float>(_S1[(_S2 + 248U)>>2]);
    float _S81 = as_type<float>(_S1[(_S2 + 252U)>>2]);
    float4 _S82 = float4(_S78, _S79, _S80, _S81);
    float _S83 = as_type<float>(_S1[(_S2 + 256U)>>2]);
    float _S84 = as_type<float>(_S1[(_S2 + 260U)>>2]);
    float _S85 = as_type<float>(_S1[(_S2 + 264U)>>2]);
    float _S86 = as_type<float>(_S1[(_S2 + 268U)>>2]);
    float4 _S87 = float4(_S83, _S84, _S85, _S86);
    float _S88 = as_type<float>(_S1[(_S2 + 272U)>>2]);
    float _S89 = as_type<float>(_S1[(_S2 + 276U)>>2]);
    float _S90 = as_type<float>(_S1[(_S2 + 280U)>>2]);
    float _S91 = as_type<float>(_S1[(_S2 + 284U)>>2]);
    float4 _S92 = float4(_S88, _S89, _S90, _S91);
    float _S93 = as_type<float>(_S1[(_S2 + 288U)>>2]);
    float _S94 = as_type<float>(_S1[(_S2 + 292U)>>2]);
    float _S95 = as_type<float>(_S1[(_S2 + 296U)>>2]);
    float _S96 = as_type<float>(_S1[(_S2 + 300U)>>2]);
    float4 _S97 = float4(_S93, _S94, _S95, _S96);
    float _S98 = as_type<float>(_S1[(_S2 + 304U)>>2]);
    float _S99 = as_type<float>(_S1[(_S2 + 308U)>>2]);
    float _S100 = as_type<float>(_S1[(_S2 + 312U)>>2]);
    float _S101 = as_type<float>(_S1[(_S2 + 316U)>>2]);
    float4 _S102 = float4(_S98, _S99, _S100, _S101);
    float _S103 = as_type<float>(_S1[(_S2 + 320U)>>2]);
    float _S104 = as_type<float>(_S1[(_S2 + 324U)>>2]);
    float _S105 = as_type<float>(_S1[(_S2 + 328U)>>2]);
    float _S106 = as_type<float>(_S1[(_S2 + 332U)>>2]);
    float4 _S107 = float4(_S103, _S104, _S105, _S106);
    float _S108 = as_type<float>(_S1[(_S2 + 336U)>>2]);
    float _S109 = as_type<float>(_S1[(_S2 + 340U)>>2]);
    float _S110 = as_type<float>(_S1[(_S2 + 344U)>>2]);
    float _S111 = as_type<float>(_S1[(_S2 + 348U)>>2]);
    float4 _S112 = float4(_S108, _S109, _S110, _S111);
    float _S113 = as_type<float>(_S1[(_S2 + 352U)>>2]);
    float _S114 = as_type<float>(_S1[(_S2 + 356U)>>2]);
    float _S115 = as_type<float>(_S1[(_S2 + 360U)>>2]);
    float _S116 = as_type<float>(_S1[(_S2 + 364U)>>2]);
    float4 _S117 = float4(_S113, _S114, _S115, _S116);
    float _S118 = as_type<float>(_S1[(_S2 + 368U)>>2]);
    float _S119 = as_type<float>(_S1[(_S2 + 372U)>>2]);
    float _S120 = as_type<float>(_S1[(_S2 + 376U)>>2]);
    float _S121 = as_type<float>(_S1[(_S2 + 380U)>>2]);
    float4 _S122 = float4(_S118, _S119, _S120, _S121);
    float _S123 = as_type<float>(_S1[(_S2 + 384U)>>2]);
    float _S124 = as_type<float>(_S1[(_S2 + 388U)>>2]);
    float _S125 = as_type<float>(_S1[(_S2 + 392U)>>2]);
    float _S126 = as_type<float>(_S1[(_S2 + 396U)>>2]);
    float4 _S127 = float4(_S123, _S124, _S125, _S126);
    float _S128 = as_type<float>(_S1[(_S2 + 400U)>>2]);
    float _S129 = as_type<float>(_S1[(_S2 + 404U)>>2]);
    float _S130 = as_type<float>(_S1[(_S2 + 408U)>>2]);
    float _S131 = as_type<float>(_S1[(_S2 + 412U)>>2]);
    float4 _S132 = float4(_S128, _S129, _S130, _S131);
    float _S133 = as_type<float>(_S1[(_S2 + 416U)>>2]);
    float _S134 = as_type<float>(_S1[(_S2 + 420U)>>2]);
    float _S135 = as_type<float>(_S1[(_S2 + 424U)>>2]);
    float _S136 = as_type<float>(_S1[(_S2 + 428U)>>2]);
    float4 _S137 = float4(_S133, _S134, _S135, _S136);
    float _S138 = as_type<float>(_S1[(_S2 + 432U)>>2]);
    float _S139 = as_type<float>(_S1[(_S2 + 436U)>>2]);
    float _S140 = as_type<float>(_S1[(_S2 + 440U)>>2]);
    float _S141 = as_type<float>(_S1[(_S2 + 444U)>>2]);
    float4 _S142 = float4(_S138, _S139, _S140, _S141);
    float _S143 = as_type<float>(_S1[(_S2 + 448U)>>2]);
    float _S144 = as_type<float>(_S1[(_S2 + 452U)>>2]);
    float _S145 = as_type<float>(_S1[(_S2 + 456U)>>2]);
    float _S146 = as_type<float>(_S1[(_S2 + 460U)>>2]);
    array<float4, int(16)> _S147 = { _S72, _S77, _S82, _S87, _S92, _S97, _S102, _S107, _S112, _S117, _S122, _S127, _S132, _S137, _S142, float4(_S143, _S144, _S145, _S146) };
    float _S148 = as_type<float>(_S1[(_S2 + 464U)>>2]);
    float _S149 = as_type<float>(_S1[(_S2 + 468U)>>2]);
    float _S150 = as_type<float>(_S1[(_S2 + 472U)>>2]);
    float _S151 = as_type<float>(_S1[(_S2 + 476U)>>2]);
    float4 _S152 = float4(_S148, _S149, _S150, _S151);
    float _S153 = as_type<float>(_S1[(_S2 + 480U)>>2]);
    float _S154 = as_type<float>(_S1[(_S2 + 484U)>>2]);
    float _S155 = as_type<float>(_S1[(_S2 + 488U)>>2]);
    float _S156 = as_type<float>(_S1[(_S2 + 492U)>>2]);
    float4 _S157 = float4(_S153, _S154, _S155, _S156);
    uint _S158 = as_type<uint>(_S1[(_S2 + 496U)>>2]);
    uint _S159 = as_type<uint>(_S1[(_S2 + 500U)>>2]);
    uint _S160 = as_type<uint>(_S1[(_S2 + 504U)>>2]);
    uint _S161 = as_type<uint>(_S1[(_S2 + 508U)>>2]);
    FrameData_0 _S162 = { _S22, _S27, _S32, _S37, _S42, _S47, _S52, _S57, _S62, _S67, _S147, _S152, _S157, uint4(_S158, _S159, _S160, _S161) };
    return _S162;
}

struct Light_0
{
    float4 position_range_0;
    float4 radiance_0;
    float4 direction_scale_0;
    float4 view_position_offset_0;
};

Light_0 load_light_0(const FrameData_0 thread* frame_0, uint index_0, KernelContext_0 thread* kernelContext_1)
{
    uint32_t device* _S163 = (&kernelContext_1->g_bindless_0->buffers_0)->data_2[frame_0->cluster_info_0.x];
    uint _S164 = frame_0->cluster_info_0.y + index_0 * 64U;
    float _S165 = as_type<float>(_S163[(_S164)>>2]);
    float _S166 = as_type<float>(_S163[(_S164 + 4U)>>2]);
    float _S167 = as_type<float>(_S163[(_S164 + 8U)>>2]);
    float _S168 = as_type<float>(_S163[(_S164 + 12U)>>2]);
    float4 _S169 = float4(_S165, _S166, _S167, _S168);
    float _S170 = as_type<float>(_S163[(_S164 + 16U)>>2]);
    float _S171 = as_type<float>(_S163[(_S164 + 20U)>>2]);
    float _S172 = as_type<float>(_S163[(_S164 + 24U)>>2]);
    float _S173 = as_type<float>(_S163[(_S164 + 28U)>>2]);
    float4 _S174 = float4(_S170, _S171, _S172, _S173);
    float _S175 = as_type<float>(_S163[(_S164 + 32U)>>2]);
    float _S176 = as_type<float>(_S163[(_S164 + 36U)>>2]);
    float _S177 = as_type<float>(_S163[(_S164 + 40U)>>2]);
    float _S178 = as_type<float>(_S163[(_S164 + 44U)>>2]);
    float4 _S179 = float4(_S175, _S176, _S177, _S178);
    float _S180 = as_type<float>(_S163[(_S164 + 48U)>>2]);
    float _S181 = as_type<float>(_S163[(_S164 + 52U)>>2]);
    float _S182 = as_type<float>(_S163[(_S164 + 56U)>>2]);
    float _S183 = as_type<float>(_S163[(_S164 + 60U)>>2]);
    Light_0 _S184 = { _S169, _S174, _S179, float4(_S180, _S181, _S182, _S183) };
    return _S184;
}

[[kernel]] void cs_main(uint3 id_0 [[thread_position_in_grid]], Bindless_default_0 constant* g_bindless_1 [[buffer(0)]], Push_natural_0 constant* pc_1 [[buffer(1)]])
{
    thread KernelContext_0 kernelContext_2;
    (&kernelContext_2)->g_bindless_0 = g_bindless_1;
    (&kernelContext_2)->pc_0 = pc_1;
    uint cluster_0 = id_0.x;
    if(cluster_0 >= 3456U)
    {
        return;
    }
    FrameData_0 _S185 = frame_data_0(&kernelContext_2);
    uint _S186 = cluster_0 % 16U;
    uint _S187 = cluster_0 / 16U % 9U;
    uint _S188 = cluster_0 / 144U;
    float near_0 = _S185.cluster_params_0.w;
    float slices_0 = _S185.cluster_params_0.z;
    float depth0_0 = near_0 * exp(float(_S188) / slices_0);
    float depth1_0 = near_0 * exp(float(_S188 + 1U) / slices_0);
    float2 ndc0_0 = float2(-1.0f + 2.0f * float(_S186) / 16.0f, 1.0f - 2.0f * float(_S187 + 1U) / 9.0f);
    float2 ndc1_0 = float2(-1.0f + 2.0f * float(_S186 + 1U) / 16.0f, 1.0f - 2.0f * float(_S187) / 9.0f);
    float2 scale_0 = _S185.cluster_params_0.xy;
    float2 _S189 = float2(depth0_0) ;
    float2 a0_0 = ndc0_0 * _S189 / scale_0;
    float2 a1_0 = ndc1_0 * _S189 / scale_0;
    float2 _S190 = float2(depth1_0) ;
    float2 b0_0 = ndc0_0 * _S190 / scale_0;
    float2 b1_0 = ndc1_0 * _S190 / scale_0;
    float3 _S191 = float3(min(min(a0_0, a1_0), min(b0_0, b1_0)), depth0_0);
    float3 _S192 = float3(max(max(a0_0, a1_0), max(b0_0, b1_0)), depth1_0);
    uint32_t device* _S193 = (&(&kernelContext_2)->g_bindless_0->rw_buffers_0)->data_3[_S185.cluster_info_0.w];
    uint base_0 = cluster_0 * 256U;
    uint i_0 = 0U;
    uint count_0 = 0U;
    for(;;)
    {
        bool _S194;
        if(i_0 < (_S185.cluster_info_0.z))
        {
            _S194 = count_0 < 63U;
        }
        else
        {
            _S194 = false;
        }
        if(_S194)
        {
        }
        else
        {
            break;
        }
        thread FrameData_0 _S195 = _S185;
        Light_0 _S196 = load_light_0(&_S195, i_0, &kernelContext_2);
        float3 center_0 = _S196.view_position_offset_0.xyz;
        float range_0 = _S196.position_range_0.w;
        float3 _S197 = float3(0.0f) ;
        float3 outside_0 = max(_S191 - center_0, _S197) + max(center_0 - _S192, _S197);
        if((dot(outside_0, outside_0)) <= (range_0 * range_0))
        {
            _S193[(base_0 + 4U + count_0 * 4U)>>2] = as_type<uint32_t>(i_0);
            count_0 = count_0 + 1U;
        }
        i_0 = i_0 + 1U;
    }
    _S193[(base_0)>>2] = as_type<uint32_t>(count_0);
    return;
}

