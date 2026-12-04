//! Window swapchain.

use std::sync::Arc;

use ash::{khr, vk};

use crate::context::Context;
use crate::error::{Error, Result};

/// A swapchain image that was acquired for rendering.
#[derive(Clone, Copy, Debug)]
pub struct AcquiredImage {
    /// Index of the image in the swapchain.
    pub index: u32,
    /// The image itself.
    pub image: vk::Image,
    /// A color view of the whole image.
    pub view: vk::ImageView,
    /// Semaphore that rendering must signal before the image is presented.
    ///
    /// There is one per swapchain image, because a present may still be
    /// waiting on it while the next frame is recorded.
    pub render_finished: vk::Semaphore,
    /// The swapchain still works but no longer matches the surface exactly.
    /// Recreate it after presenting this image.
    pub suboptimal: bool,
}

/// The images that are presented to a window.
pub struct Swapchain {
    context: Arc<Context>,
    loader: khr::swapchain::Device,
    swapchain: vk::SwapchainKHR,
    images: Vec<vk::Image>,
    views: Vec<vk::ImageView>,
    render_finished: Vec<vk::Semaphore>,
    format: vk::SurfaceFormatKHR,
    extent: vk::Extent2D,
    ignore_suboptimal: bool,
}

impl std::fmt::Debug for Swapchain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Swapchain")
            .field("format", &self.format)
            .field("extent", &self.extent)
            .field("images", &self.images.len())
            .finish_non_exhaustive()
    }
}

impl Swapchain {
    /// Creates a swapchain for the context's surface.
    ///
    /// `extent` is the window's size in physical pixels. It is only used when
    /// the platform lets the application choose the size.
    pub fn new(context: Arc<Context>, extent: vk::Extent2D) -> Result<Self> {
        if context.surface().is_none() {
            return Err(Error::Headless);
        }
        let loader = khr::swapchain::Device::new(context.instance(), context.device());
        let mut swapchain = Self {
            context,
            loader,
            swapchain: vk::SwapchainKHR::null(),
            images: Vec::new(),
            views: Vec::new(),
            render_finished: Vec::new(),
            format: vk::SurfaceFormatKHR::default(),
            extent: vk::Extent2D::default(),
            ignore_suboptimal: false,
        };
        swapchain.recreate(extent)?;
        Ok(swapchain)
    }

    /// Rebuilds the swapchain, for example after the window was resized.
    ///
    /// Waits until the device is idle first, so no image is still in use.
    pub fn recreate(&mut self, extent: vk::Extent2D) -> Result<()> {
        let ctx = Arc::clone(&self.context);
        let device = ctx.device();
        let surface_loader = ctx.surface_loader();
        let physical = ctx.physical_device();
        let surface = ctx.surface().ok_or(Error::Headless)?;

        // SAFETY: Waiting for idle has no preconditions on a valid device.
        unsafe { device.device_wait_idle()? };

        // SAFETY: `surface` and `physical` belong to the same instance.
        let (caps, formats) = unsafe {
            (
                surface_loader.get_physical_device_surface_capabilities(physical, surface)?,
                surface_loader.get_physical_device_surface_formats(physical, surface)?,
            )
        };

        // An sRGB format, so shaders write linear colors. Desktop drivers
        // usually offer BGRA, Android drivers RGBA.
        let format = [vk::Format::B8G8R8A8_SRGB, vk::Format::R8G8B8A8_SRGB]
            .into_iter()
            .find_map(|wanted| {
                formats.iter().copied().find(|f| {
                    f.format == wanted && f.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR
                })
            })
            .or_else(|| formats.first().copied())
            .unwrap_or_default();

        // On Android, a rotated display reports a rotated `current_transform`.
        // The renderer does not pre-rotate its output yet, so the swapchain
        // keeps the window's orientation and the compositor rotates it. Drivers
        // differ in which orientation `current_extent` uses, so it is matched
        // to the window's orientation.
        let pre_transform = if caps
            .supported_transforms
            .contains(vk::SurfaceTransformFlagsKHR::IDENTITY)
        {
            vk::SurfaceTransformFlagsKHR::IDENTITY
        } else {
            caps.current_transform
        };
        let extent = if caps.current_extent.width == u32::MAX {
            vk::Extent2D {
                width: extent
                    .width
                    .clamp(caps.min_image_extent.width, caps.max_image_extent.width),
                height: extent
                    .height
                    .clamp(caps.min_image_extent.height, caps.max_image_extent.height),
            }
        } else if pre_transform != caps.current_transform
            && (caps.current_extent.width > caps.current_extent.height)
                != (extent.width > extent.height)
        {
            vk::Extent2D {
                width: caps.current_extent.height,
                height: caps.current_extent.width,
            }
        } else {
            caps.current_extent
        };
        // Presenting without the surface's transform makes Android report
        // every frame as suboptimal; that is expected and not a reason to
        // recreate the swapchain.
        self.ignore_suboptimal = pre_transform != caps.current_transform;
        log::debug!(
            "surface: current extent {}x{}, transform {:?}",
            caps.current_extent.width,
            caps.current_extent.height,
            caps.current_transform,
        );

        let mut image_count = caps.min_image_count + 1;
        if caps.max_image_count != 0 {
            image_count = image_count.min(caps.max_image_count);
        }

        let composite_alpha = [
            vk::CompositeAlphaFlagsKHR::OPAQUE,
            vk::CompositeAlphaFlagsKHR::INHERIT,
            vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
            vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED,
        ]
        .into_iter()
        .find(|mode| caps.supported_composite_alpha.contains(*mode))
        .unwrap_or(vk::CompositeAlphaFlagsKHR::OPAQUE);

        let old_swapchain = self.swapchain;
        let info = vk::SwapchainCreateInfoKHR::default()
            .surface(surface)
            .min_image_count(image_count)
            .image_format(format.format)
            .image_color_space(format.color_space)
            .image_extent(extent)
            .image_array_layers(1)
            .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_DST)
            .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
            .pre_transform(pre_transform)
            .composite_alpha(composite_alpha)
            // FIFO is the only present mode every implementation must support.
            .present_mode(vk::PresentModeKHR::FIFO)
            .clipped(true)
            .old_swapchain(old_swapchain);

        // SAFETY: `info` describes a swapchain within the surface's reported
        // capabilities, and `old_swapchain` (if any) belongs to this surface.
        let swapchain = unsafe { self.loader.create_swapchain(&info, None)? };
        self.destroy_resources();
        if old_swapchain != vk::SwapchainKHR::null() {
            // SAFETY: The device is idle, so the old swapchain is unused.
            unsafe { self.loader.destroy_swapchain(old_swapchain, None) };
        }
        self.swapchain = swapchain;
        self.format = format;
        self.extent = extent;

        // SAFETY: `swapchain` was just created by this loader.
        self.images = unsafe { self.loader.get_swapchain_images(swapchain)? };
        for &image in &self.images {
            let view_info = vk::ImageViewCreateInfo::default()
                .image(image)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(format.format)
                .subresource_range(color_subresource_range());
            // SAFETY: `image` is a 2D color image of the swapchain with `format`.
            let view = unsafe { device.create_image_view(&view_info, None)? };
            self.views.push(view);
            // SAFETY: Creating a binary semaphore has no preconditions.
            let semaphore =
                unsafe { device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)? };
            self.render_finished.push(semaphore);
        }
        log::debug!(
            "swapchain: {}x{}, {} images, {:?}",
            extent.width,
            extent.height,
            self.images.len(),
            format.format
        );
        Ok(())
    }

    /// Acquires the next image to render to. `signal` is signaled when the
    /// image is ready to be written.
    ///
    /// Returns `None` when the swapchain is out of date and must be recreated.
    pub fn acquire(&self, signal: vk::Semaphore) -> Result<Option<AcquiredImage>> {
        // SAFETY: `signal` is an unsignaled binary semaphore owned by the caller.
        let result = unsafe {
            self.loader
                .acquire_next_image(self.swapchain, u64::MAX, signal, vk::Fence::null())
        };
        match result {
            Ok((index, suboptimal)) => {
                let i = index as usize;
                Ok(Some(AcquiredImage {
                    index,
                    image: self.images[i],
                    view: self.views[i],
                    render_finished: self.render_finished[i],
                    suboptimal: suboptimal && !self.ignore_suboptimal,
                }))
            }
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    /// Presents an acquired image after its `render_finished` semaphore is
    /// signaled.
    ///
    /// Returns `true` when the swapchain should be recreated.
    pub fn present(&self, image: &AcquiredImage) -> Result<bool> {
        let wait = [image.render_finished];
        let swapchains = [self.swapchain];
        let indices = [image.index];
        let info = vk::PresentInfoKHR::default()
            .wait_semaphores(&wait)
            .swapchains(&swapchains)
            .image_indices(&indices);
        // SAFETY: `image` was acquired from this swapchain, and the queue
        // supports presentation to its surface.
        match unsafe { self.loader.queue_present(self.context.queue(), &info) } {
            Ok(suboptimal) => Ok((suboptimal && !self.ignore_suboptimal) || image.suboptimal),
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => Ok(true),
            Err(err) => Err(err.into()),
        }
    }

    /// Size of the swapchain images.
    pub fn extent(&self) -> vk::Extent2D {
        self.extent
    }

    /// Pixel format and color space of the swapchain images.
    pub fn format(&self) -> vk::SurfaceFormatKHR {
        self.format
    }

    /// Number of images in the swapchain.
    pub fn image_count(&self) -> usize {
        self.images.len()
    }

    /// The swapchain images and their color views, in image-index order.
    ///
    /// They change when the swapchain is recreated.
    pub fn images(&self) -> impl Iterator<Item = (vk::Image, vk::ImageView)> + '_ {
        self.images.iter().copied().zip(self.views.iter().copied())
    }

    fn destroy_resources(&mut self) {
        let device = self.context.device();
        // SAFETY: Callers ensure the device is idle, so none of these objects
        // is still in use.
        unsafe {
            for view in self.views.drain(..) {
                device.destroy_image_view(view, None);
            }
            for semaphore in self.render_finished.drain(..) {
                device.destroy_semaphore(semaphore, None);
            }
        }
        self.images.clear();
    }
}

impl Drop for Swapchain {
    fn drop(&mut self) {
        // SAFETY: Waiting for idle has no preconditions on a valid device.
        if let Err(err) = unsafe { self.context.device().device_wait_idle() } {
            log::error!("device_wait_idle failed while dropping the swapchain: {err}");
        }
        self.destroy_resources();
        // SAFETY: The device is idle and the swapchain is not used anymore.
        unsafe { self.loader.destroy_swapchain(self.swapchain, None) };
    }
}

/// Subresource range covering the single mip level and layer of a color image.
fn color_subresource_range() -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        base_mip_level: 0,
        level_count: 1,
        base_array_layer: 0,
        layer_count: 1,
    }
}
