//! The global bindless descriptor set and the pipeline layout every pipeline
//! shares.
//!
//! Set 0 holds three unbounded arrays, which shaders declare as:
//!
//! ```slang
//! [[vk::binding(0, 0)]] Texture2D g_textures[];
//! [[vk::binding(1, 0)]] SamplerState g_samplers[];
//! [[vk::binding(2, 0)]] ByteAddressBuffer g_buffers[];
//! ```
//!
//! An object's index in its array is the index of its RHI handle.

use ash::vk;

use crate::context::Context;
use crate::error::Result;

/// Binding of the sampled-texture array.
pub(crate) const TEXTURE_BINDING: u32 = 0;
/// Binding of the sampler array.
pub(crate) const SAMPLER_BINDING: u32 = 1;
/// Binding of the storage-buffer array.
pub(crate) const BUFFER_BINDING: u32 = 2;

const MAX_TEXTURES: u32 = 16 * 1024;
const MAX_SAMPLERS: u32 = 1024;
const MAX_BUFFERS: u32 = 16 * 1024;

pub(crate) struct Bindless {
    pub set_layout: vk::DescriptorSetLayout,
    pub pool: vk::DescriptorPool,
    pub set: vk::DescriptorSet,
    pub pipeline_layout: vk::PipelineLayout,
    pub texture_capacity: u32,
    pub sampler_capacity: u32,
    pub buffer_capacity: u32,
}

impl Bindless {
    pub fn new(context: &Context) -> Result<Self> {
        let limits = context.descriptor_indexing_properties();
        let per_stage = limits.max_per_stage_update_after_bind_resources;
        // Leave room in the per-stage budget for all three arrays.
        let share = (per_stage / 3).max(1);
        let texture_capacity = MAX_TEXTURES
            .min(limits.max_descriptor_set_update_after_bind_sampled_images)
            .min(limits.max_per_stage_descriptor_update_after_bind_sampled_images)
            .min(share);
        let sampler_capacity = MAX_SAMPLERS
            .min(limits.max_descriptor_set_update_after_bind_samplers)
            .min(limits.max_per_stage_descriptor_update_after_bind_samplers)
            .min(share);
        let buffer_capacity = MAX_BUFFERS
            .min(limits.max_descriptor_set_update_after_bind_storage_buffers)
            .min(limits.max_per_stage_descriptor_update_after_bind_storage_buffers)
            .min(share);
        log::debug!(
            "bindless capacity: {texture_capacity} textures, {sampler_capacity} samplers, \
             {buffer_capacity} storage buffers"
        );

        let bindings = [
            vk::DescriptorSetLayoutBinding::default()
                .binding(TEXTURE_BINDING)
                .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                .descriptor_count(texture_capacity)
                .stage_flags(vk::ShaderStageFlags::ALL),
            vk::DescriptorSetLayoutBinding::default()
                .binding(SAMPLER_BINDING)
                .descriptor_type(vk::DescriptorType::SAMPLER)
                .descriptor_count(sampler_capacity)
                .stage_flags(vk::ShaderStageFlags::ALL),
            vk::DescriptorSetLayoutBinding::default()
                .binding(BUFFER_BINDING)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count(buffer_capacity)
                .stage_flags(vk::ShaderStageFlags::ALL),
        ];
        let binding_flags = [vk::DescriptorBindingFlags::PARTIALLY_BOUND
            | vk::DescriptorBindingFlags::UPDATE_AFTER_BIND; 3];
        let mut flags_info =
            vk::DescriptorSetLayoutBindingFlagsCreateInfo::default().binding_flags(&binding_flags);
        let layout_info = vk::DescriptorSetLayoutCreateInfo::default()
            .flags(vk::DescriptorSetLayoutCreateFlags::UPDATE_AFTER_BIND_POOL)
            .bindings(&bindings)
            .push_next(&mut flags_info);

        let device = context.device();
        // SAFETY: The device enables descriptor indexing with update-after-bind
        // for sampled images and storage buffers (see `Context`), and the
        // counts are within the device limits queried above.
        let set_layout = unsafe { device.create_descriptor_set_layout(&layout_info, None)? };

        let pool_sizes = [
            vk::DescriptorPoolSize {
                ty: vk::DescriptorType::SAMPLED_IMAGE,
                descriptor_count: texture_capacity,
            },
            vk::DescriptorPoolSize {
                ty: vk::DescriptorType::SAMPLER,
                descriptor_count: sampler_capacity,
            },
            vk::DescriptorPoolSize {
                ty: vk::DescriptorType::STORAGE_BUFFER,
                descriptor_count: buffer_capacity,
            },
        ];
        let pool_info = vk::DescriptorPoolCreateInfo::default()
            .flags(vk::DescriptorPoolCreateFlags::UPDATE_AFTER_BIND)
            .max_sets(1)
            .pool_sizes(&pool_sizes);
        // SAFETY: `pool_info` is valid; the pool is destroyed in `destroy`.
        let pool = unsafe { device.create_descriptor_pool(&pool_info, None)? };

        let layouts = [set_layout];
        let alloc_info = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(pool)
            .set_layouts(&layouts);
        // SAFETY: The pool was sized for exactly one set of this layout.
        let set = unsafe { device.allocate_descriptor_sets(&alloc_info)? }[0];

        let push_constants = [vk::PushConstantRange {
            stage_flags: vk::ShaderStageFlags::ALL,
            offset: 0,
            size: tessaly_rhi::PUSH_CONSTANT_SIZE,
        }];
        let pipeline_layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&layouts)
            .push_constant_ranges(&push_constants);
        // SAFETY: 128 bytes of push constants are guaranteed by Vulkan.
        let pipeline_layout =
            unsafe { device.create_pipeline_layout(&pipeline_layout_info, None)? };

        context.set_object_name(set_layout, "bindless set layout");
        context.set_object_name(set, "bindless set");
        context.set_object_name(pipeline_layout, "bindless pipeline layout");

        Ok(Self {
            set_layout,
            pool,
            set,
            pipeline_layout,
            texture_capacity,
            sampler_capacity,
            buffer_capacity,
        })
    }

    pub fn write_texture(&self, context: &Context, index: u32, view: vk::ImageView) {
        let image_info = [vk::DescriptorImageInfo::default()
            .image_view(view)
            .image_layout(vk::ImageLayout::READ_ONLY_OPTIMAL)];
        let write = vk::WriteDescriptorSet::default()
            .dst_set(self.set)
            .dst_binding(TEXTURE_BINDING)
            .dst_array_element(index)
            .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
            .image_info(&image_info);
        // SAFETY: `index` is below the capacity (checked by the caller), and
        // update-after-bind allows writing slots that pending command buffers
        // do not use. Slots are only reused after the GPU finished every
        // frame that could use them.
        unsafe { context.device().update_descriptor_sets(&[write], &[]) };
    }

    pub fn write_sampler(&self, context: &Context, index: u32, sampler: vk::Sampler) {
        let image_info = [vk::DescriptorImageInfo::default().sampler(sampler)];
        let write = vk::WriteDescriptorSet::default()
            .dst_set(self.set)
            .dst_binding(SAMPLER_BINDING)
            .dst_array_element(index)
            .descriptor_type(vk::DescriptorType::SAMPLER)
            .image_info(&image_info);
        // SAFETY: As in `write_texture`.
        unsafe { context.device().update_descriptor_sets(&[write], &[]) };
    }

    pub fn write_buffer(&self, context: &Context, index: u32, buffer: vk::Buffer) {
        let buffer_info = [vk::DescriptorBufferInfo::default()
            .buffer(buffer)
            .offset(0)
            .range(vk::WHOLE_SIZE)];
        let write = vk::WriteDescriptorSet::default()
            .dst_set(self.set)
            .dst_binding(BUFFER_BINDING)
            .dst_array_element(index)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
            .buffer_info(&buffer_info);
        // SAFETY: As in `write_texture`.
        unsafe { context.device().update_descriptor_sets(&[write], &[]) };
    }

    /// Destroys the Vulkan objects. The device must be idle.
    pub fn destroy(&mut self, context: &Context) {
        let device = context.device();
        // SAFETY: The device is idle, so nothing uses these objects, and the
        // set is freed together with its pool.
        unsafe {
            device.destroy_pipeline_layout(self.pipeline_layout, None);
            device.destroy_descriptor_pool(self.pool, None);
            device.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}
