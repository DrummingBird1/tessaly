//! Opens a window and clears it to a slowly changing color with Vulkan 1.3
//! (dynamic rendering and synchronization2).
//!
//! Run:
//!
//! ```text
//! cargo run -p tessaly_rhi_vulkan --example clear_screen
//! cargo run -p tessaly_rhi_vulkan --example clear_screen -- --frames 300
//! ```
//!
//! With `--frames N` the example exits after N frames. It exits with code 1 if
//! the validation layers reported any error, so it can be used as a smoke test.

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use tessaly_rhi_vulkan::ash::vk;
use tessaly_rhi_vulkan::{Context, ContextDesc, Swapchain, validation_error_count};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

const FRAMES_IN_FLIGHT: usize = 2;

struct Frame {
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    image_available: vk::Semaphore,
    in_flight: vk::Fence,
}

struct Renderer {
    // Field order matters: the swapchain must drop before the context.
    swapchain: Swapchain,
    frames: Vec<Frame>,
    frame_index: usize,
    needs_recreate: bool,
    context: Arc<Context>,
}

impl Renderer {
    fn new(window: Arc<Window>) -> tessaly_rhi_vulkan::Result<Self> {
        let size = window.inner_size();
        let desc = ContextDesc {
            app_name: "clear_screen".to_owned(),
            ..ContextDesc::default()
        };
        let context = Arc::new(Context::new(window, &desc)?);
        let swapchain = Swapchain::new(
            Arc::clone(&context),
            vk::Extent2D {
                width: size.width,
                height: size.height,
            },
        )?;

        let device = context.device();
        let mut frames = Vec::with_capacity(FRAMES_IN_FLIGHT);
        for _ in 0..FRAMES_IN_FLIGHT {
            let pool_info =
                vk::CommandPoolCreateInfo::default().queue_family_index(context.queue_family());
            // SAFETY: The queue family index comes from the context.
            let pool = unsafe { device.create_command_pool(&pool_info, None)? };
            let alloc_info = vk::CommandBufferAllocateInfo::default()
                .command_pool(pool)
                .level(vk::CommandBufferLevel::PRIMARY)
                .command_buffer_count(1);
            // SAFETY: `pool` was just created on this device.
            let cmd = unsafe { device.allocate_command_buffers(&alloc_info)? }[0];
            // SAFETY: Creating synchronization objects has no preconditions.
            let (image_available, in_flight) = unsafe {
                (
                    device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?,
                    device.create_fence(
                        &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                        None,
                    )?,
                )
            };
            frames.push(Frame {
                pool,
                cmd,
                image_available,
                in_flight,
            });
        }

        Ok(Self {
            swapchain,
            frames,
            frame_index: 0,
            needs_recreate: false,
            context,
        })
    }

    fn draw(&mut self, window: &Window, time: f32) -> tessaly_rhi_vulkan::Result<()> {
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            // Minimized: there is nothing to present to.
            return Ok(());
        }
        let extent = vk::Extent2D {
            width: size.width,
            height: size.height,
        };
        if self.needs_recreate {
            self.swapchain.recreate(extent)?;
            self.needs_recreate = false;
        }

        let device = self.context.device();
        let frame = &self.frames[self.frame_index];

        // SAFETY: The fence belongs to this device. Waiting on it guarantees
        // that the GPU finished the previous use of this frame's resources.
        unsafe {
            device.wait_for_fences(&[frame.in_flight], true, u64::MAX)?;
        }

        let Some(image) = self.swapchain.acquire(frame.image_available)? else {
            self.needs_recreate = true;
            return Ok(());
        };

        // SAFETY: The fence is signaled and not used by a pending submission,
        // and the pool's command buffer finished executing (see the wait above).
        unsafe {
            device.reset_fences(&[frame.in_flight])?;
            device.reset_command_pool(frame.pool, vk::CommandPoolResetFlags::empty())?;
        }

        let color = [
            0.5 + 0.5 * (time * 0.7).sin(),
            0.5 + 0.5 * (time * 0.7 + 2.1).sin(),
            0.5 + 0.5 * (time * 0.7 + 4.2).sin(),
            1.0,
        ];
        let range = vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
        };
        let to_attachment = [vk::ImageMemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
            .src_access_mask(vk::AccessFlags2::NONE)
            .dst_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
            .dst_access_mask(vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
            .old_layout(vk::ImageLayout::UNDEFINED)
            .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .image(image.image)
            .subresource_range(range)];
        let to_present = [vk::ImageMemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
            .src_access_mask(vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::NONE)
            .dst_access_mask(vk::AccessFlags2::NONE)
            .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .new_layout(vk::ImageLayout::PRESENT_SRC_KHR)
            .image(image.image)
            .subresource_range(range)];
        let attachments = [vk::RenderingAttachmentInfo::default()
            .image_view(image.view)
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .clear_value(vk::ClearValue {
                color: vk::ClearColorValue { float32: color },
            })];
        let rendering = vk::RenderingInfo::default()
            .render_area(vk::Rect2D {
                offset: vk::Offset2D::default(),
                extent: self.swapchain.extent(),
            })
            .layer_count(1)
            .color_attachments(&attachments);

        // SAFETY: The command buffer is in the initial state (its pool was
        // reset), and every handle recorded belongs to this device. The
        // barriers move the image from UNDEFINED to the attachment layout and
        // then to the present layout.
        unsafe {
            device.begin_command_buffer(
                frame.cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            device.cmd_pipeline_barrier2(
                frame.cmd,
                &vk::DependencyInfo::default().image_memory_barriers(&to_attachment),
            );
            device.cmd_begin_rendering(frame.cmd, &rendering);
            device.cmd_end_rendering(frame.cmd);
            device.cmd_pipeline_barrier2(
                frame.cmd,
                &vk::DependencyInfo::default().image_memory_barriers(&to_present),
            );
            device.end_command_buffer(frame.cmd)?;
        }

        let wait = [vk::SemaphoreSubmitInfo::default()
            .semaphore(frame.image_available)
            .stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)];
        let signal = [vk::SemaphoreSubmitInfo::default()
            .semaphore(image.render_finished)
            .stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)];
        let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(frame.cmd)];
        let submit = vk::SubmitInfo2::default()
            .wait_semaphore_infos(&wait)
            .command_buffer_infos(&cmds)
            .signal_semaphore_infos(&signal);
        // SAFETY: The command buffer was fully recorded, and the fence was reset.
        unsafe {
            device.queue_submit2(self.context.queue(), &[submit], frame.in_flight)?;
        }

        if self.swapchain.present(&image)? {
            self.needs_recreate = true;
        }
        self.frame_index = (self.frame_index + 1) % FRAMES_IN_FLIGHT;
        Ok(())
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        let device = self.context.device();
        // SAFETY: After `device_wait_idle` no frame resource is in use.
        unsafe {
            if let Err(err) = device.device_wait_idle() {
                log::error!("device_wait_idle failed: {err}");
            }
            for frame in self.frames.drain(..) {
                device.destroy_fence(frame.in_flight, None);
                device.destroy_semaphore(frame.image_available, None);
                device.destroy_command_pool(frame.pool, None);
            }
        }
    }
}

struct App {
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    start: Instant,
    frames_drawn: u64,
    frame_limit: Option<u64>,
    failed: bool,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("Tessaly: clear_screen")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(err) => {
                log::error!("failed to create window: {err}");
                self.failed = true;
                event_loop.exit();
                return;
            }
        };
        match Renderer::new(Arc::clone(&window)) {
            Ok(renderer) => {
                log::info!("rendering on {}", renderer.context.device_name());
                self.renderer = Some(renderer);
            }
            Err(err) => {
                log::error!("failed to initialize Vulkan: {err}");
                self.failed = true;
                event_loop.exit();
                return;
            }
        }
        window.request_redraw();
        self.window = Some(window);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(_) => {
                if let Some(renderer) = &mut self.renderer {
                    renderer.needs_recreate = true;
                }
            }
            WindowEvent::RedrawRequested => {
                let (Some(window), Some(renderer)) = (&self.window, &mut self.renderer) else {
                    return;
                };
                if let Err(err) = renderer.draw(window, self.start.elapsed().as_secs_f32()) {
                    log::error!("frame failed: {err}");
                    self.failed = true;
                    event_loop.exit();
                    return;
                }
                self.frames_drawn += 1;
                if self
                    .frame_limit
                    .is_some_and(|limit| self.frames_drawn >= limit)
                {
                    event_loop.exit();
                    return;
                }
                window.request_redraw();
            }
            _ => {}
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        // Vulkan objects must be destroyed before the window.
        self.renderer = None;
    }
}

fn parse_frame_limit() -> Result<Option<u64>, String> {
    let mut args = std::env::args().skip(1);
    let mut limit = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--frames" => {
                let value = args.next().ok_or("--frames needs a number")?;
                limit = Some(
                    value
                        .parse()
                        .map_err(|_| format!("invalid frame count: {value}"))?,
                );
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(limit)
}

fn main() -> ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let frame_limit = match parse_frame_limit() {
        Ok(limit) => limit,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };

    let event_loop = match EventLoop::new() {
        Ok(event_loop) => event_loop,
        Err(err) => {
            log::error!("failed to create the event loop: {err}");
            return ExitCode::FAILURE;
        }
    };
    let mut app = App {
        window: None,
        renderer: None,
        start: Instant::now(),
        frames_drawn: 0,
        frame_limit,
        failed: false,
    };
    if let Err(err) = event_loop.run_app(&mut app) {
        log::error!("event loop error: {err}");
        return ExitCode::FAILURE;
    }
    drop(app.renderer.take());

    let errors = validation_error_count();
    log::info!(
        "frames drawn: {}, validation errors: {errors}",
        app.frames_drawn
    );
    if app.failed || errors > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
