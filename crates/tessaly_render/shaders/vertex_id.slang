// `VERTEX_ID` is the semantic of the raw vertex index, so full-screen
// triangles need no draw-parameters capability on Vulkan. `tessaly_shader`
// defines `TESSALY_TARGET_SPIRV` or `TESSALY_TARGET_DXIL`.
#ifdef TESSALY_TARGET_SPIRV
#define VERTEX_ID SV_VulkanVertexID
#else
#define VERTEX_ID SV_VertexID
#endif
