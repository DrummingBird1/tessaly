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

float4 transform_0(const array<float4, int(4)> thread* columns_0, float4 v_0)
{
    return (*columns_0)[int(0)] * float4(v_0.x)  + (*columns_0)[int(1)] * float4(v_0.y)  + (*columns_0)[int(2)] * float4(v_0.z)  + (*columns_0)[int(3)] * float4(v_0.w) ;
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
    uint offset_0 = kernelContext_1->pc_0->material_index_0 * 80U;
    uint32_t device* _S163 = (&kernelContext_1->g_bindless_0->buffers_0)->data_2[kernelContext_1->pc_0->material_buffer_0];
    float _S164 = as_type<float>(_S163[(offset_0)>>2]);
    float _S165 = as_type<float>(_S163[(offset_0 + 4U)>>2]);
    float _S166 = as_type<float>(_S163[(offset_0 + 8U)>>2]);
    float _S167 = as_type<float>(_S163[(offset_0 + 12U)>>2]);
    float4 _S168 = float4(_S164, _S165, _S166, _S167);
    float _S169 = as_type<float>(_S163[(offset_0 + 16U)>>2]);
    float _S170 = as_type<float>(_S163[(offset_0 + 20U)>>2]);
    float _S171 = as_type<float>(_S163[(offset_0 + 24U)>>2]);
    float _S172 = as_type<float>(_S163[(offset_0 + 28U)>>2]);
    float4 _S173 = float4(_S169, _S170, _S171, _S172);
    float _S174 = as_type<float>(_S163[(offset_0 + 32U)>>2]);
    float _S175 = as_type<float>(_S163[(offset_0 + 36U)>>2]);
    float _S176 = as_type<float>(_S163[(offset_0 + 40U)>>2]);
    float _S177 = as_type<float>(_S163[(offset_0 + 44U)>>2]);
    float4 _S178 = float4(_S174, _S175, _S176, _S177);
    uint _S179 = as_type<uint>(_S163[(offset_0 + 48U)>>2]);
    uint _S180 = as_type<uint>(_S163[(offset_0 + 52U)>>2]);
    uint _S181 = as_type<uint>(_S163[(offset_0 + 56U)>>2]);
    uint _S182 = as_type<uint>(_S163[(offset_0 + 60U)>>2]);
    uint4 _S183 = uint4(_S179, _S180, _S181, _S182);
    uint _S184 = as_type<uint>(_S163[(offset_0 + 64U)>>2]);
    uint _S185 = as_type<uint>(_S163[(offset_0 + 68U)>>2]);
    uint _S186 = as_type<uint>(_S163[(offset_0 + 72U)>>2]);
    uint _S187 = as_type<uint>(_S163[(offset_0 + 76U)>>2]);
    Material_0 _S188 = { _S168, _S173, _S178, _S183, uint4(_S184, _S185, _S186, _S187) };
    return _S188;
}

float4 sample_texture_0(uint texture_0, uint sampler_1, float2 uv_0, KernelContext_0 thread* kernelContext_2)
{
    return (((&kernelContext_2->g_bindless_0->textures_0)->data_0[texture_0]).sample(((&kernelContext_2->g_bindless_0->samplers_0)->data_1[sampler_1]), (uv_0)));
}

float4 sample_or_0(uint texture_1, float2 uv_1, float4 fallback_0, KernelContext_0 thread* kernelContext_3)
{
    if(texture_1 == 4294967295U)
    {
        return fallback_0;
    }
    float4 _S189 = sample_texture_0(texture_1, kernelContext_3->pc_0->sampler_0, uv_1, kernelContext_3);
    return _S189;
}

float4 cascade_transform_0(uint cascade_0, float4 v_1, KernelContext_0 thread* kernelContext_4)
{
    uint32_t device* _S190 = (&kernelContext_4->g_bindless_0->buffers_0)->data_2[kernelContext_4->pc_0->frame_buffer_0];
    uint offset_1 = kernelContext_4->pc_0->frame_offset_0 + 208U + cascade_0 * 64U;
    float _S191 = as_type<float>(_S190[(offset_1)>>2]);
    float _S192 = as_type<float>(_S190[(offset_1 + 4U)>>2]);
    float _S193 = as_type<float>(_S190[(offset_1 + 8U)>>2]);
    float _S194 = as_type<float>(_S190[(offset_1 + 12U)>>2]);
    float4 _S195 = float4(_S191, _S192, _S193, _S194) * float4(v_1.x) ;
    uint _S196 = offset_1 + 16U;
    float _S197 = as_type<float>(_S190[(_S196)>>2]);
    float _S198 = as_type<float>(_S190[(_S196 + 4U)>>2]);
    float _S199 = as_type<float>(_S190[(_S196 + 8U)>>2]);
    float _S200 = as_type<float>(_S190[(_S196 + 12U)>>2]);
    float4 _S201 = _S195 + float4(_S197, _S198, _S199, _S200) * float4(v_1.y) ;
    uint _S202 = offset_1 + 32U;
    float _S203 = as_type<float>(_S190[(_S202)>>2]);
    float _S204 = as_type<float>(_S190[(_S202 + 4U)>>2]);
    float _S205 = as_type<float>(_S190[(_S202 + 8U)>>2]);
    float _S206 = as_type<float>(_S190[(_S202 + 12U)>>2]);
    float4 _S207 = _S201 + float4(_S203, _S204, _S205, _S206) * float4(v_1.z) ;
    uint _S208 = offset_1 + 48U;
    float _S209 = as_type<float>(_S190[(_S208)>>2]);
    float _S210 = as_type<float>(_S190[(_S208 + 4U)>>2]);
    float _S211 = as_type<float>(_S190[(_S208 + 8U)>>2]);
    float _S212 = as_type<float>(_S190[(_S208 + 12U)>>2]);
    return _S207 + float4(_S209, _S210, _S211, _S212) * float4(v_1.w) ;
}

float sun_shadow_0(const FrameData_0 thread* frame_0, float3 position_0, float3 normal_0, KernelContext_0 thread* kernelContext_5)
{
    int y_0;
    float texel_size_0;
    uint cascade_1;
    if((kernelContext_5->pc_0->extra0_0) == 4294967295U)
    {
        return 1.0f;
    }
    float _S213 = dot(position_0 - frame_0->camera_position_0.xyz, frame_0->camera_forward_0.xyz);
    for(;;)
    {
        for(;;)
        {
            for(;;)
            {
                if(_S213 < frame_0->cascade_splits_0.x)
                {
                    y_0 = int(0);
                    texel_size_0 = frame_0->cascade_texels_0.x;
                    break;
                }
                y_0 = int(2);
                break;
            }
            if(y_0 != int(2))
            {
                break;
            }
            y_0 = int(1);
            break;
        }
        if(y_0 != int(1))
        {
            cascade_1 = 0U;
            break;
        }
        for(;;)
        {
            for(;;)
            {
                if(_S213 < frame_0->cascade_splits_0.y)
                {
                    y_0 = int(0);
                    cascade_1 = 1U;
                    texel_size_0 = frame_0->cascade_texels_0.y;
                    break;
                }
                y_0 = int(2);
                cascade_1 = 0U;
                break;
            }
            if(y_0 != int(2))
            {
                break;
            }
            y_0 = int(1);
            break;
        }
        if(y_0 != int(1))
        {
            break;
        }
        for(;;)
        {
            for(;;)
            {
                if(_S213 < frame_0->cascade_splits_0.z)
                {
                    y_0 = int(0);
                    cascade_1 = 2U;
                    texel_size_0 = frame_0->cascade_texels_0.z;
                    break;
                }
                y_0 = int(2);
                break;
            }
            if(y_0 != int(2))
            {
                break;
            }
            y_0 = int(1);
            break;
        }
        if(y_0 != int(1))
        {
            break;
        }
        for(;;)
        {
            for(;;)
            {
                if(_S213 < frame_0->cascade_splits_0.w)
                {
                    y_0 = int(0);
                    cascade_1 = 3U;
                    texel_size_0 = frame_0->cascade_texels_0.w;
                    break;
                }
                y_0 = int(2);
                break;
            }
            if(y_0 != int(2))
            {
                break;
            }
            y_0 = int(1);
            break;
        }
        if(y_0 != int(1))
        {
            break;
        }
        cascade_1 = 4U;
        texel_size_0 = 0.0f;
        break;
    }
    if(cascade_1 == 4U)
    {
        return 1.0f;
    }
    float4 _S214 = frame_0->shadow_params_0;
    float4 _S215 = cascade_transform_0(cascade_1, float4(position_0 + normal_0 * float3((frame_0->shadow_params_0.z * texel_size_0)) , 1.0f), kernelContext_5);
    float3 ndc_0 = _S215.xyz / float3(_S215.w) ;
    float _S216 = ndc_0.z;
    if(_S216 >= 1.0f)
    {
        return 1.0f;
    }
    float _S217 = _S216 - _S214.y;
    float inv_size_0 = _S214.x;
    float2 _S218 = float2(0.25f) ;
    float _S219 = 2.0f * inv_size_0;
    float2 _S220 = float2(0.5f) ;
    texture2d<float, access::sample> _S221 = (&kernelContext_5->g_bindless_0->textures_0)->data_0[kernelContext_5->pc_0->extra0_0];
    sampler _S222 = (&kernelContext_5->g_bindless_0->samplers_0)->data_1[kernelContext_5->pc_0->extra1_0];
    float2 _S223 = float2(inv_size_0) ;
    float2 texel_0 = (clamp(float2(ndc_0.x, - ndc_0.y) * _S218 + _S218, float2(_S219) , float2((0.5f - _S219)) ) + float2(float(cascade_1 & 1U), float(cascade_1 >> 1U)) * _S220) / _S223 - _S220;
    float2 base_0 = floor(texel_0);
    float2 _S224 = texel_0 - base_0;
    y_0 = int(-1);
    float lit_0 = 0.0f;
    for(;;)
    {
        if(y_0 <= int(1))
        {
        }
        else
        {
            break;
        }
        int x_0 = int(-1);
        for(;;)
        {
            if(x_0 <= int(1))
            {
            }
            else
            {
                break;
            }
            float4 _S225 = ((_S221).gather((_S222), ((base_0 + float2(float(x_0), float(y_0)) + float2(1.0f) ) * _S223), int2(0), metal::component((int(0)))));
            float4 pass_0 = step(float4(_S217) , _S225);
            float _S226 = _S224.x;
            float lit_1 = lit_0 + mix(mix(pass_0.w, pass_0.z, _S226), mix(pass_0.x, pass_0.y, _S226), _S224.y);
            x_0 = x_0 + int(1);
            lit_0 = lit_1;
        }
        y_0 = y_0 + int(1);
    }
    return lit_0 / 9.0f;
}

float3 fresnel_schlick_0(float3 f0_0, float v_dot_h_0)
{
    return f0_0 + (float3(1.0f)  - f0_0) * float3(pow(1.0f - v_dot_h_0, 5.0f)) ;
}

float distribution_ggx_0(float n_dot_h_0, float alpha_0)
{
    float a2_0 = alpha_0 * alpha_0;
    float d_0 = n_dot_h_0 * n_dot_h_0 * (a2_0 - 1.0f) + 1.0f;
    return a2_0 / (3.14159274101257324f * d_0 * d_0);
}

float visibility_smith_0(float n_dot_l_0, float n_dot_v_0, float alpha_1)
{
    float a2_1 = alpha_1 * alpha_1;
    float _S227 = 1.0f - a2_1;
    return 0.5f / max(n_dot_l_0 * sqrt(n_dot_v_0 * n_dot_v_0 * _S227 + a2_1) + n_dot_v_0 * sqrt(n_dot_l_0 * n_dot_l_0 * _S227 + a2_1), 0.00000999999974738f);
}

float3 brdf_0(float3 n_0, float3 v_2, float3 l_0, float n_dot_v_1, float3 f0_1, float3 diffuse_color_0, float alpha_2)
{
    float n_dot_l_1 = saturate(dot(n_0, l_0));
    if(n_dot_l_1 <= 0.0f)
    {
        return float3(0.0f, 0.0f, 0.0f);
    }
    float3 h_0 = normalize(v_2 + l_0);
    float3 f_0 = fresnel_schlick_0(f0_1, saturate(dot(v_2, h_0)));
    return ((float3(1.0f)  - f_0) * diffuse_color_0 / float3(3.14159274101257324f)  + f_0 * float3(distribution_ggx_0(saturate(dot(n_0, h_0)), alpha_2))  * float3(visibility_smith_0(n_dot_l_1, n_dot_v_1, alpha_2)) ) * float3(n_dot_l_1) ;
}

uint cluster_index_0(const FrameData_0 thread* frame_1, float2 pixel_0, float view_depth_0)
{
    uint2 tile_0 = min(uint2(pixel_0 / frame_1->cluster_screen_0.xy * float2(16.0f, 9.0f)), uint2(15U, 8U));
    return (uint(clamp(floor(log(max(view_depth_0, 9.99999997475242708e-07f) / frame_1->cluster_params_0.w) * frame_1->cluster_params_0.z), 0.0f, 23.0f)) * 9U + tile_0.y) * 16U + tile_0.x;
}

struct Light_0
{
    float4 position_range_0;
    float4 radiance_0;
    float4 direction_scale_0;
    float4 view_position_offset_0;
};

Light_0 load_light_0(const FrameData_0 thread* frame_2, uint index_0, KernelContext_0 thread* kernelContext_6)
{
    uint32_t device* _S228 = (&kernelContext_6->g_bindless_0->buffers_0)->data_2[frame_2->cluster_info_0.x];
    uint _S229 = frame_2->cluster_info_0.y + index_0 * 64U;
    float _S230 = as_type<float>(_S228[(_S229)>>2]);
    float _S231 = as_type<float>(_S228[(_S229 + 4U)>>2]);
    float _S232 = as_type<float>(_S228[(_S229 + 8U)>>2]);
    float _S233 = as_type<float>(_S228[(_S229 + 12U)>>2]);
    float4 _S234 = float4(_S230, _S231, _S232, _S233);
    float _S235 = as_type<float>(_S228[(_S229 + 16U)>>2]);
    float _S236 = as_type<float>(_S228[(_S229 + 20U)>>2]);
    float _S237 = as_type<float>(_S228[(_S229 + 24U)>>2]);
    float _S238 = as_type<float>(_S228[(_S229 + 28U)>>2]);
    float4 _S239 = float4(_S235, _S236, _S237, _S238);
    float _S240 = as_type<float>(_S228[(_S229 + 32U)>>2]);
    float _S241 = as_type<float>(_S228[(_S229 + 36U)>>2]);
    float _S242 = as_type<float>(_S228[(_S229 + 40U)>>2]);
    float _S243 = as_type<float>(_S228[(_S229 + 44U)>>2]);
    float4 _S244 = float4(_S240, _S241, _S242, _S243);
    float _S245 = as_type<float>(_S228[(_S229 + 48U)>>2]);
    float _S246 = as_type<float>(_S228[(_S229 + 52U)>>2]);
    float _S247 = as_type<float>(_S228[(_S229 + 56U)>>2]);
    float _S248 = as_type<float>(_S228[(_S229 + 60U)>>2]);
    Light_0 _S249 = { _S234, _S239, _S244, float4(_S245, _S246, _S247, _S248) };
    return _S249;
}

float3 env_brdf_approx_0(float3 f0_2, float roughness_0, float n_dot_v_2)
{
    float4 r_0 = float4(roughness_0)  * float4(-1.0f, -0.02749999985098839f, -0.57200002670288086f, 0.02199999988079071f) + float4(1.0f, 0.04250000044703484f, 1.03999996185302734f, -0.03999999910593033f);
    float _S250 = r_0.x;
    float2 ab_0 = float2(-1.03999996185302734f, 1.03999996185302734f) * float2((min(_S250 * _S250, exp2(-9.27999973297119141f * n_dot_v_2)) * _S250 + r_0.y))  + r_0.zw;
    return f0_2 * float3(ab_0.x)  + float3(ab_0.y) ;
}

struct pixelOutput_0
{
    float4 output_0 [[color(0)]];
};

struct pixelInput_0
{
    float3 world_position_0 [[user(POSITION_1)]];
    float3 normal_1 [[user(NORMAL)]];
    float4 tangent_0 [[user(TANGENT)]];
    float2 uv_2 [[user(TEXCOORD)]];
};

[[fragment]] pixelOutput_0 fs_main(pixelInput_0 _S251 [[stage_in]], bool front_facing_0 [[front_facing]], float4 position_1 [[position]], Bindless_default_0 constant* g_bindless_1 [[buffer(0)]], Push_natural_0 constant* pc_1 [[buffer(1)]])
{
    thread KernelContext_0 kernelContext_7;
    (&kernelContext_7)->g_bindless_0 = g_bindless_1;
    (&kernelContext_7)->pc_0 = pc_1;
    FrameData_0 _S252 = frame_data_0(&kernelContext_7);
    Material_0 _S253 = material_0(&kernelContext_7);
    float4 _S254 = float4(1.0f, 1.0f, 1.0f, 1.0f);
    float4 _S255 = sample_or_0(_S253.textures0_0.x, _S251.uv_2, _S254, &kernelContext_7);
    float4 base_1 = _S253.base_color_0 * _S255;
    float _S256 = _S253.params_0.w;
    bool _S257;
    if(_S256 >= 0.0f)
    {
        _S257 = (base_1.w) < _S256;
    }
    else
    {
        _S257 = false;
    }
    if(_S257)
    {
        discard_fragment();
    }
    float4 _S258 = sample_or_0(_S253.textures0_0.y, _S251.uv_2, _S254, &kernelContext_7);
    float metallic_0 = saturate(_S253.params_0.x * _S258.z);
    float roughness_1 = clamp(_S253.params_0.y * _S258.y, 0.04500000178813934f, 1.0f);
    float4 _S259 = sample_or_0(_S253.textures0_0.w, _S251.uv_2, _S254, &kernelContext_7);
    float occlusion_0 = mix(1.0f, _S259.x, _S253.params_0.z);
    float3 _S260 = _S253.emissive_normal_scale_0.xyz;
    float4 _S261 = sample_or_0(_S253.textures1_0.x, _S251.uv_2, _S254, &kernelContext_7);
    float3 emissive_0 = _S260 * _S261.xyz;
    float3 n_1 = normalize(_S251.normal_1);
    float3 n_2;
    if(!front_facing_0)
    {
        n_2 = - n_1;
    }
    else
    {
        n_2 = n_1;
    }
    uint _S262 = _S253.textures0_0.z;
    float3 n_3;
    if(_S262 != 4294967295U)
    {
        float3 _S263 = _S251.tangent_0.xyz;
        float3 t_0 = normalize(_S263 - n_2 * float3(dot(n_2, _S263)) );
        float3 b_0 = cross(n_2, t_0) * float3(_S251.tangent_0.w) ;
        float4 _S264 = sample_texture_0(_S262, (&kernelContext_7)->pc_0->sampler_0, _S251.uv_2, &kernelContext_7);
        thread float3 tn_0;
        tn_0.xy = _S264.xy * float2(2.0f)  - float2(1.0f) ;
        tn_0.z = sqrt(saturate(1.0f - dot(tn_0.xy, tn_0.xy)));
        tn_0.xy = tn_0.xy * float2(_S253.emissive_normal_scale_0.w) ;
        n_3 = normalize(t_0 * float3(tn_0.x)  + b_0 * float3(tn_0.y)  + n_2 * float3(tn_0.z) );
    }
    else
    {
        n_3 = n_2;
    }
    float3 _S265 = _S252.camera_position_0.xyz;
    float3 v_3 = normalize(_S265 - _S251.world_position_0);
    float _S266 = max(dot(n_3, v_3), 0.00009999999747379f);
    float3 _S267 = base_1.xyz;
    float3 f0_3 = mix(float3(0.03999999910593033f, 0.03999999910593033f, 0.03999999910593033f), _S267, float3(metallic_0) );
    float3 diffuse_color_1 = _S267 * float3((1.0f - metallic_0)) ;
    float alpha_3 = roughness_1 * roughness_1;
    float3 sun_0 = _S252.sun_direction_0.xyz;
    float3 _S268 = float3(0.0f, 0.0f, 0.0f);
    float3 color_0;
    if((dot(n_3, sun_0)) > 0.0f)
    {
        thread FrameData_0 _S269 = _S252;
        float _S270 = sun_shadow_0(&_S269, _S251.world_position_0, n_2, &kernelContext_7);
        color_0 = brdf_0(n_3, v_3, sun_0, _S266, f0_3, diffuse_color_1, alpha_3) * _S252.sun_radiance_0.xyz * float3(_S270) ;
    }
    else
    {
        color_0 = _S268;
    }
    uint32_t device* _S271 = (&(&kernelContext_7)->g_bindless_0->buffers_0)->data_2[_S252.cluster_info_0.w];
    uint count_0;
    uint base_offset_0;
    if((_S252.cluster_info_0.z) > 0U)
    {
        float view_depth_1 = dot(_S251.world_position_0 - _S265, _S252.camera_forward_0.xyz);
        float2 _S272 = position_1.xy;
        thread FrameData_0 _S273 = _S252;
        uint _S274 = cluster_index_0(&_S273, _S272, view_depth_1);
        uint base_offset_1 = _S274 * 256U;
        uint _S275 = as_type<uint>(_S271[(uint(int(base_offset_1)))>>2]);
        count_0 = min(_S275, 63U);
        base_offset_0 = base_offset_1;
    }
    else
    {
        count_0 = 0U;
        base_offset_0 = 0U;
    }
    uint i_0 = 0U;
    for(;;)
    {
        if(i_0 < count_0)
        {
        }
        else
        {
            break;
        }
        uint _S276 = as_type<uint>(_S271[(uint(int(base_offset_0 + 4U + i_0 * 4U)))>>2]);
        thread FrameData_0 _S277 = _S252;
        Light_0 _S278 = load_light_0(&_S277, _S276, &kernelContext_7);
        float3 to_light_0 = _S278.position_range_0.xyz - _S251.world_position_0;
        float _S279 = max(dot(to_light_0, to_light_0), 0.00009999999747379f);
        float3 l_1 = to_light_0 * float3(rsqrt(_S279)) ;
        float _S280 = _S278.position_range_0.w;
        float ratio_0 = _S279 / (_S280 * _S280);
        float window_0 = saturate(1.0f - ratio_0 * ratio_0);
        float spot_0 = saturate(dot(- l_1, _S278.direction_scale_0.xyz) * _S278.direction_scale_0.w + _S278.view_position_offset_0.w);
        float attenuation_0 = window_0 * window_0 * spot_0 * spot_0 / _S279;
        if(attenuation_0 > 0.0f)
        {
            color_0 = color_0 + brdf_0(n_3, v_3, l_1, _S266, f0_3, diffuse_color_1, alpha_3) * _S278.radiance_0.xyz * float3(attenuation_0) ;
        }
        i_0 = i_0 + 1U;
    }
    pixelOutput_0 _S281 = { float4(color_0 + mix(_S252.ground_color_0.xyz, _S252.sky_color_0.xyz, float3((n_3.y * 0.5f + 0.5f)) ) * (diffuse_color_1 + env_brdf_approx_0(f0_3, roughness_1, _S266)) * float3(occlusion_0)  + emissive_0, base_1.w) };
    return _S281;
}

struct vs_main_Result_0
{
    float4 position_2 [[position]];
    float3 world_position_1 [[user(POSITION_1)]];
    float3 normal_2 [[user(NORMAL)]];
    float4 tangent_1 [[user(TANGENT)]];
    float2 uv_3 [[user(TEXCOORD)]];
};

struct vertexInput_0
{
    float3 position_3 [[attribute(0)]];
    float3 normal_3 [[attribute(1)]];
    float4 tangent_2 [[attribute(2)]];
    float2 uv_4 [[attribute(3)]];
};

struct VsOut_0
{
    float4 position_4;
    float3 world_position_2;
    float3 normal_4;
    float4 tangent_3;
    float2 uv_5;
};

[[vertex]] vs_main_Result_0 vs_main(vertexInput_0 _S282 [[stage_in]], Bindless_default_0 constant* g_bindless_2 [[buffer(0)]], Push_natural_0 constant* pc_2 [[buffer(1)]])
{
    thread KernelContext_0 kernelContext_8;
    (&kernelContext_8)->g_bindless_0 = g_bindless_2;
    (&kernelContext_8)->pc_0 = pc_2;
    FrameData_0 _S283 = frame_data_0(&kernelContext_8);
    float4 world_0 = (((float4(_S282.position_3, 1.0f)) * (matrix<float,int(4),int(4)> ((&kernelContext_8)->pc_0->model_0.data_4[int(0)][int(0)], (&kernelContext_8)->pc_0->model_0.data_4[int(1)][int(0)], (&kernelContext_8)->pc_0->model_0.data_4[int(2)][int(0)], (&kernelContext_8)->pc_0->model_0.data_4[int(3)][int(0)], (&kernelContext_8)->pc_0->model_0.data_4[int(0)][int(1)], (&kernelContext_8)->pc_0->model_0.data_4[int(1)][int(1)], (&kernelContext_8)->pc_0->model_0.data_4[int(2)][int(1)], (&kernelContext_8)->pc_0->model_0.data_4[int(3)][int(1)], (&kernelContext_8)->pc_0->model_0.data_4[int(0)][int(2)], (&kernelContext_8)->pc_0->model_0.data_4[int(1)][int(2)], (&kernelContext_8)->pc_0->model_0.data_4[int(2)][int(2)], (&kernelContext_8)->pc_0->model_0.data_4[int(3)][int(2)], (&kernelContext_8)->pc_0->model_0.data_4[int(0)][int(3)], (&kernelContext_8)->pc_0->model_0.data_4[int(1)][int(3)], (&kernelContext_8)->pc_0->model_0.data_4[int(2)][int(3)], (&kernelContext_8)->pc_0->model_0.data_4[int(3)][int(3)]))));
    float3 _S284 = float3((&(&kernelContext_8)->pc_0->model_0)->data_4[int(0)][int(0)], (&(&kernelContext_8)->pc_0->model_0)->data_4[int(1)][int(0)], (&(&kernelContext_8)->pc_0->model_0)->data_4[int(2)][int(0)]);
    float3 _S285 = float3((&(&kernelContext_8)->pc_0->model_0)->data_4[int(0)][int(1)], (&(&kernelContext_8)->pc_0->model_0)->data_4[int(1)][int(1)], (&(&kernelContext_8)->pc_0->model_0)->data_4[int(2)][int(1)]);
    float3 _S286 = float3((&(&kernelContext_8)->pc_0->model_0)->data_4[int(0)][int(2)], (&(&kernelContext_8)->pc_0->model_0)->data_4[int(1)][int(2)], (&(&kernelContext_8)->pc_0->model_0)->data_4[int(2)][int(2)]);
    matrix<float,int(3),int(3)>  linear_part_0 = matrix<float,int(3),int(3)> (_S284, _S285, _S286);
    matrix<float,int(3),int(3)>  cofactor_0 = matrix<float,int(3),int(3)> (cross(_S285, _S286), cross(_S286, _S284), cross(_S284, _S285));
    thread VsOut_0 output_1;
    thread array<float4, int(4)> _S287 = _S283.view_projection_0;
    float4 _S288 = transform_0(&_S287, world_0);
    (&output_1)->position_4 = _S288;
    (&output_1)->world_position_2 = world_0.xyz;
    (&output_1)->normal_4 = (((_S282.normal_3) * (cofactor_0)));
    (&output_1)->tangent_3 = float4((((_S282.tangent_2.xyz) * (linear_part_0))), _S282.tangent_2.w);
    (&output_1)->uv_5 = _S282.uv_4;
    thread vs_main_Result_0 _S289;
    (&_S289)->position_2 = output_1.position_4;
    (&_S289)->world_position_1 = output_1.world_position_2;
    (&_S289)->normal_2 = output_1.normal_4;
    (&_S289)->tangent_1 = output_1.tangent_3;
    (&_S289)->uv_3 = output_1.uv_5;
    return _S289;
}

