// Clustered light culling: one thread per cluster finds the lights whose
// range reaches the cluster's box in view space, and writes their indices
// into the cluster buffer. See `tessaly_render::lights`.

#include "scene_common.slang"

[shader("compute")]
[numthreads(64, 1, 1)]
void cs_main(uint3 id : SV_DispatchThreadID)
{
    uint cluster = id.x;
    if (cluster >= CLUSTER_COUNT)
        return;
    FrameData frame = frame_data();
    uint3 cell = uint3(cluster % CLUSTERS_X, (cluster / CLUSTERS_X) % CLUSTERS_Y,
                       cluster / (CLUSTERS_X * CLUSTERS_Y));

    // The cluster's depth range; slices grow exponentially with distance.
    float near = frame.cluster_params.w;
    float slices = frame.cluster_params.z;
    float depth0 = near * exp(float(cell.z) / slices);
    float depth1 = near * exp(float(cell.z + 1) / slices);
    // The tile in normalized device coordinates; tile row 0 is the top.
    float2 ndc0 = float2(-1.0 + 2.0 * float(cell.x) / CLUSTERS_X, 1.0 - 2.0 * float(cell.y + 1) / CLUSTERS_Y);
    float2 ndc1 = float2(-1.0 + 2.0 * float(cell.x + 1) / CLUSTERS_X, 1.0 - 2.0 * float(cell.y) / CLUSTERS_Y);
    // A view-space point at depth d projects to ndc = xy * scale / d, so the
    // box spans the tile's corners at both depths.
    float2 scale = frame.cluster_params.xy;
    float2 a0 = ndc0 * depth0 / scale;
    float2 a1 = ndc1 * depth0 / scale;
    float2 b0 = ndc0 * depth1 / scale;
    float2 b1 = ndc1 * depth1 / scale;
    float3 box_min = float3(min(min(a0, a1), min(b0, b1)), depth0);
    float3 box_max = float3(max(max(a0, a1), max(b0, b1)), depth1);

    RWByteAddressBuffer clusters = g_rw_buffers[NonUniformResourceIndex(frame.cluster_info.w)];
    uint base = cluster * CLUSTER_STRIDE;
    uint count = 0;
    for (uint i = 0; i < frame.cluster_info.z && count < MAX_LIGHTS_PER_CLUSTER; i++)
    {
        Light light = load_light(frame, i);
        float3 center = light.view_position_offset.xyz;
        float range = light.position_range.w;
        float3 outside = max(box_min - center, 0.0) + max(center - box_max, 0.0);
        if (dot(outside, outside) <= range * range)
        {
            clusters.Store(base + 4 + count * 4, i);
            count++;
        }
    }
    clusters.Store(base, count);
}
