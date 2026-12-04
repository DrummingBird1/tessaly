// Skinning: one thread per vertex blends the matrices of up to four joints
// and writes the moved vertex, in the scene's vertex layout, to the buffer
// that the scene and shadow passes then draw. See `tessaly_render::scene`.

#include "bindless.slang"

// Matches `SKIN_PUSH_SIZE` in scene.rs.
struct SkinPush
{
    uint source;         // vertex buffer of the mesh
    uint weights;        // skin buffer: four u16 joints, four f32 weights
    uint joints;         // joint matrix buffer
    uint joint_offset;   // byte offset of this instance's matrices
    uint joint_count;
    uint target;         // skinned vertex buffer
    uint target_offset;  // byte offset of this instance's vertices
    uint vertex_count;
};
[[vk::push_constant]] ConstantBuffer<SkinPush> pc;

static const uint VERTEX_SIZE = 48;
static const uint WEIGHTS_SIZE = 24;

float4x4 joint_matrix(ByteAddressBuffer joints, uint joint)
{
    uint offset = pc.joint_offset + min(joint, pc.joint_count - 1) * 64;
    // Stored as four columns.
    float4 c0 = joints.Load<float4>(offset);
    float4 c1 = joints.Load<float4>(offset + 16);
    float4 c2 = joints.Load<float4>(offset + 32);
    float4 c3 = joints.Load<float4>(offset + 48);
    return float4x4(c0.x, c1.x, c2.x, c3.x,
                    c0.y, c1.y, c2.y, c3.y,
                    c0.z, c1.z, c2.z, c3.z,
                    c0.w, c1.w, c2.w, c3.w);
}

[shader("compute")]
[numthreads(64, 1, 1)]
void cs_main(uint3 id : SV_DispatchThreadID)
{
    uint v = id.x;
    if (v >= pc.vertex_count)
        return;
    ByteAddressBuffer source = g_buffers[NonUniformResourceIndex(pc.source)];
    ByteAddressBuffer weights = g_buffers[NonUniformResourceIndex(pc.weights)];
    ByteAddressBuffer joints = g_buffers[NonUniformResourceIndex(pc.joints)];

    uint base = v * VERTEX_SIZE;
    float3 position = source.Load<float3>(base);
    float3 normal = source.Load<float3>(base + 12);
    float4 tangent = source.Load<float4>(base + 24);
    float2 uv = source.Load<float2>(base + 40);

    uint2 packed = weights.Load<uint2>(v * WEIGHTS_SIZE);
    uint4 joint = uint4(packed.x & 0xffff, packed.x >> 16, packed.y & 0xffff, packed.y >> 16);
    float4 weight = weights.Load<float4>(v * WEIGHTS_SIZE + 8);
    float4x4 m = joint_matrix(joints, joint.x) * weight.x
        + joint_matrix(joints, joint.y) * weight.y
        + joint_matrix(joints, joint.z) * weight.z
        + joint_matrix(joints, joint.w) * weight.w;

    float3 p = mul(m, float4(position, 1.0)).xyz;
    // Tangents lie in the surface, so the matrix moves them as it moves
    // positions. Normals need the inverse transpose, or a joint with a
    // non-uniform scale tilts them: the cofactor matrix (rows are cross
    // products of the rows) is det * inverse-transpose and needs no
    // division. The sign of det keeps a mirroring joint from flipping
    // normals inward, and normalizing removes the rest of det, as the PBR
    // vertex shader does for the model matrix.
    float3 r0 = m[0].xyz;
    float3 r1 = m[1].xyz;
    float3 r2 = m[2].xyz;
    float3x3 cofactor = float3x3(cross(r1, r2), cross(r2, r0), cross(r0, r1));
    float det = dot(r0, cross(r1, r2));
    float3 n = normalize(mul(cofactor, normal) * (det < 0.0 ? -1.0 : 1.0));
    float3 t = normalize(mul(m, float4(tangent.xyz, 0.0)).xyz);

    RWByteAddressBuffer target = g_rw_buffers[NonUniformResourceIndex(pc.target)];
    uint out_base = pc.target_offset + base;
    target.Store<float3>(out_base, p);
    target.Store<float3>(out_base + 12, n);
    target.Store<float4>(out_base + 24, float4(t, tangent.w));
    target.Store<float2>(out_base + 40, uv);
}
