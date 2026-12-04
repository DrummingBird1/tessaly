//! Vulkan instance, surface, device and queue.

use std::ffi::{CStr, c_char};
use std::sync::Arc;

use ash::{ext, khr, vk};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::error::{Error, Result};
use crate::validation;

/// A window that a Vulkan surface can be created for.
///
/// It is implemented for every type that provides `raw-window-handle` 0.6
/// display and window handles, such as `winit::window::Window`.
pub trait SurfaceTarget: HasDisplayHandle + HasWindowHandle + Send + Sync {}

impl<T: HasDisplayHandle + HasWindowHandle + Send + Sync> SurfaceTarget for T {}

/// Options for creating a [`Context`].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ContextDesc {
    /// Application name reported to the driver.
    pub app_name: String,
    /// Enables the Khronos validation layer when it is installed.
    ///
    /// Defaults to `true` in debug builds and `false` in release builds.
    pub validation: bool,
}

impl Default for ContextDesc {
    fn default() -> Self {
        Self {
            app_name: "Tessaly".to_owned(),
            validation: cfg!(debug_assertions),
        }
    }
}

impl ContextDesc {
    /// The default options with the given application name.
    pub fn new(app_name: impl Into<String>) -> Self {
        Self {
            app_name: app_name.into(),
            ..Self::default()
        }
    }
}

struct DebugMessenger {
    loader: ext::debug_utils::Instance,
    messenger: vk::DebugUtilsMessengerEXT,
}

/// The core Vulkan objects: instance, window surface, logical device and one
/// graphics queue that can also present to the surface.
pub struct Context {
    entry: ash::Entry,
    instance: ash::Instance,
    debug: Option<DebugMessenger>,
    surface_loader: khr::surface::Instance,
    surface: Option<vk::SurfaceKHR>,
    physical_device: vk::PhysicalDevice,
    properties: vk::PhysicalDeviceProperties,
    descriptor_indexing: vk::PhysicalDeviceDescriptorIndexingProperties<'static>,
    device: ash::Device,
    debug_utils: Option<ext::debug_utils::Device>,
    queue_family: u32,
    timestamp_valid_bits: u32,
    queue: vk::Queue,
    device_name: String,
    compression: vk::PhysicalDeviceFeatures,
    // Declared last so the window outlives every Vulkan object, including the
    // surface, even though `Drop` destroys the Vulkan objects explicitly.
    _target: Option<Arc<dyn SurfaceTarget>>,
}

impl std::fmt::Debug for Context {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context")
            .field("physical_device", &self.physical_device)
            .field("queue_family", &self.queue_family)
            .finish_non_exhaustive()
    }
}

/// Portability extensions, needed when running on MoltenVK (macOS, iOS).
const PORTABILITY_ENUMERATION: &CStr = khr::portability_enumeration::NAME;
const PORTABILITY_SUBSET: &CStr = c"VK_KHR_portability_subset";

impl Context {
    /// Creates a Vulkan 1.3 context that renders to `target`.
    ///
    /// The context keeps `target` alive until it is dropped.
    pub fn new(target: Arc<dyn SurfaceTarget>, desc: &ContextDesc) -> Result<Self> {
        Self::create(Some(target), desc)
    }

    /// Creates a Vulkan 1.3 context without a window, for offscreen rendering
    /// and tests.
    pub fn new_headless(desc: &ContextDesc) -> Result<Self> {
        Self::create(None, desc)
    }

    fn create(target: Option<Arc<dyn SurfaceTarget>>, desc: &ContextDesc) -> Result<Self> {
        // SAFETY: Loading the system Vulkan loader runs its initialization
        // code. This is sound as long as the loader is a conforming
        // implementation, which is the documented requirement of `ash`.
        let entry = unsafe { ash::Entry::load()? };

        let handles = match &target {
            Some(target) => Some((
                target.display_handle()?.as_raw(),
                target.window_handle()?.as_raw(),
            )),
            None => None,
        };

        // SAFETY: `entry` holds a loaded Vulkan loader.
        let available_layers = unsafe { entry.enumerate_instance_layer_properties()? };
        let validation_enabled = desc.validation
            && available_layers.iter().any(|layer| {
                layer.layer_name_as_c_str().ok() == Some(validation::VALIDATION_LAYER)
            });
        if desc.validation && !validation_enabled {
            log::warn!("validation requested but VK_LAYER_KHRONOS_validation is not installed");
        }

        // SAFETY: `entry` holds a loaded Vulkan loader.
        let available_extensions = unsafe { entry.enumerate_instance_extension_properties(None)? };
        let has_instance_extension = |name: &CStr| {
            available_extensions
                .iter()
                .any(|ext| ext.extension_name_as_c_str().ok() == Some(name))
        };

        let mut extensions: Vec<*const c_char> = match handles {
            Some((display_handle, _)) => {
                ash_window::enumerate_required_extensions(display_handle)?.to_vec()
            }
            None => Vec::new(),
        };
        if validation_enabled {
            extensions.push(ext::debug_utils::NAME.as_ptr());
        }
        let mut instance_flags = vk::InstanceCreateFlags::empty();
        if has_instance_extension(PORTABILITY_ENUMERATION) {
            extensions.push(PORTABILITY_ENUMERATION.as_ptr());
            instance_flags |= vk::InstanceCreateFlags::ENUMERATE_PORTABILITY_KHR;
        }
        let layers: Vec<*const c_char> = if validation_enabled {
            vec![validation::VALIDATION_LAYER.as_ptr()]
        } else {
            Vec::new()
        };

        let app_name = std::ffi::CString::new(desc.app_name.replace('\0', ""))
            .unwrap_or_else(|_| c"Tessaly".to_owned());
        let app_info = vk::ApplicationInfo::default()
            .application_name(&app_name)
            .engine_name(c"Tessaly")
            .engine_version(vk::make_api_version(0, 0, 1, 0))
            .api_version(vk::API_VERSION_1_3);
        // Chained into instance creation so that errors during instance
        // creation and destruction are reported too.
        let mut messenger_info = validation::messenger_create_info();
        let mut instance_info = vk::InstanceCreateInfo::default()
            .flags(instance_flags)
            .application_info(&app_info)
            .enabled_layer_names(&layers)
            .enabled_extension_names(&extensions);
        if validation_enabled {
            instance_info = instance_info.push_next(&mut messenger_info);
        }
        // SAFETY: Every pointer in `instance_info` refers to data that lives
        // until the end of this call.
        let instance = unsafe { entry.create_instance(&instance_info, None)? };

        let debug = if validation_enabled {
            let loader = ext::debug_utils::Instance::new(&entry, &instance);
            // SAFETY: The debug-utils extension was enabled on `instance`.
            let messenger = unsafe {
                loader.create_debug_utils_messenger(&validation::messenger_create_info(), None)?
            };
            Some(DebugMessenger { loader, messenger })
        } else {
            None
        };

        let surface_loader = khr::surface::Instance::new(&entry, &instance);
        let surface = match handles {
            // SAFETY: The handles come from `target`, which `Context` keeps
            // alive for longer than the surface, and the instance was created
            // with the extensions that `ash_window` reported for this display.
            Some((display_handle, window_handle)) => Some(unsafe {
                ash_window::create_surface(&entry, &instance, display_handle, window_handle, None)?
            }),
            None => None,
        };

        let (physical_device, queue_family, device_name) =
            pick_physical_device(&instance, &surface_loader, surface)?;
        log::info!("using GPU: {device_name}");
        // SAFETY: `physical_device` was enumerated from `instance`, and
        // `queue_family` is one of its queue families.
        let timestamp_valid_bits =
            unsafe { instance.get_physical_device_queue_family_properties(physical_device) }
                [queue_family as usize]
                .timestamp_valid_bits;

        let mut descriptor_indexing = vk::PhysicalDeviceDescriptorIndexingProperties::default();
        let mut properties2 =
            vk::PhysicalDeviceProperties2::default().push_next(&mut descriptor_indexing);
        // SAFETY: `physical_device` was enumerated from `instance` and
        // supports Vulkan 1.3, which includes the descriptor-indexing struct.
        unsafe { instance.get_physical_device_properties2(physical_device, &mut properties2) };
        let properties = properties2.properties;
        let descriptor_indexing = vk::PhysicalDeviceDescriptorIndexingProperties {
            p_next: std::ptr::null_mut(),
            ..descriptor_indexing
        };

        // SAFETY: `physical_device` was enumerated from `instance`.
        let device_extensions =
            unsafe { instance.enumerate_device_extension_properties(physical_device)? };
        let mut enabled_device_extensions = Vec::new();
        if surface.is_some() {
            enabled_device_extensions.push(khr::swapchain::NAME.as_ptr());
        }
        if device_extensions
            .iter()
            .any(|ext| ext.extension_name_as_c_str().ok() == Some(PORTABILITY_SUBSET))
        {
            enabled_device_extensions.push(PORTABILITY_SUBSET.as_ptr());
        }

        let priorities = [1.0_f32];
        let queue_infos = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family)
            .queue_priorities(&priorities)];
        let mut features13 = vk::PhysicalDeviceVulkan13Features::default()
            .dynamic_rendering(true)
            .synchronization2(true);
        let mut features12 = required_features12();
        // Texture compression is optional: BC on desktop GPUs, ASTC on
        // mobile ones. Enable whatever the GPU has.
        // SAFETY: `physical_device` was enumerated from `instance`.
        let supported = unsafe { instance.get_physical_device_features(physical_device) };
        let compression = vk::PhysicalDeviceFeatures::default()
            .texture_compression_bc(supported.texture_compression_bc == vk::TRUE)
            .texture_compression_astc_ldr(supported.texture_compression_astc_ldr == vk::TRUE);
        let device_info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queue_infos)
            .enabled_features(&compression)
            .enabled_extension_names(&enabled_device_extensions)
            .push_next(&mut features12)
            .push_next(&mut features13);
        // SAFETY: `pick_physical_device` checked that the device supports
        // Vulkan 1.3, the requested features and, with a surface, the
        // swapchain extension.
        let device = unsafe { instance.create_device(physical_device, &device_info, None)? };
        // SAFETY: One queue was requested from `queue_family`.
        let queue = unsafe { device.get_device_queue(queue_family, 0) };
        let debug_utils = debug
            .is_some()
            .then(|| ext::debug_utils::Device::new(&instance, &device));

        Ok(Self {
            entry,
            instance,
            debug,
            surface_loader,
            surface,
            physical_device,
            properties,
            descriptor_indexing,
            device,
            debug_utils,
            queue_family,
            timestamp_valid_bits,
            queue,
            device_name,
            compression,
            _target: target,
        })
    }

    /// The loaded Vulkan entry points.
    pub fn entry(&self) -> &ash::Entry {
        &self.entry
    }

    /// The Vulkan instance.
    pub fn instance(&self) -> &ash::Instance {
        &self.instance
    }

    /// The logical device.
    pub fn device(&self) -> &ash::Device {
        &self.device
    }

    /// The physical device the context runs on.
    pub fn physical_device(&self) -> vk::PhysicalDevice {
        self.physical_device
    }

    /// The window surface, or `None` for a headless context.
    pub fn surface(&self) -> Option<vk::SurfaceKHR> {
        self.surface
    }

    /// Properties of the physical device, including its limits.
    pub fn properties(&self) -> &vk::PhysicalDeviceProperties {
        &self.properties
    }

    /// Descriptor-indexing limits, which size the bindless arrays.
    pub fn descriptor_indexing_properties(
        &self,
    ) -> &vk::PhysicalDeviceDescriptorIndexingProperties<'static> {
        &self.descriptor_indexing
    }

    /// Entry points of `VK_EXT_debug_utils` for object names and labels, when
    /// validation is enabled.
    pub fn debug_utils(&self) -> Option<&ext::debug_utils::Device> {
        self.debug_utils.as_ref()
    }

    /// Gives a Vulkan object a name that shows up in validation messages and
    /// GPU debuggers. Does nothing without validation.
    pub fn set_object_name<H: vk::Handle>(&self, handle: H, name: &str) {
        let Some(debug_utils) = &self.debug_utils else {
            return;
        };
        let Ok(name) = std::ffi::CString::new(name.replace('\0', "")) else {
            return;
        };
        let info = vk::DebugUtilsObjectNameInfoEXT::default()
            .object_handle(handle)
            .object_name(&name);
        // SAFETY: `handle` is an object of this device, and `info` points to
        // data that lives until the end of the call.
        if let Err(err) = unsafe { debug_utils.set_debug_utils_object_name(&info) } {
            log::debug!("failed to name a Vulkan object: {err}");
        }
    }

    /// Entry points of `VK_KHR_surface`.
    pub fn surface_loader(&self) -> &khr::surface::Instance {
        &self.surface_loader
    }

    /// The graphics queue, which can also present to the surface.
    pub fn queue(&self) -> vk::Queue {
        self.queue
    }

    /// Family index of [`Context::queue`].
    pub fn queue_family(&self) -> u32 {
        self.queue_family
    }

    /// Name of the GPU, as reported by the driver.
    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    /// Number of meaningful bits in timestamps written on the queue; zero if
    /// the queue cannot write timestamps.
    pub fn timestamp_valid_bits(&self) -> u32 {
        self.timestamp_valid_bits
    }

    /// Whether the BC texture formats are enabled.
    pub fn supports_bc(&self) -> bool {
        self.compression.texture_compression_bc == vk::TRUE
    }

    /// Whether the ASTC LDR texture formats are enabled.
    pub fn supports_astc(&self) -> bool {
        self.compression.texture_compression_astc_ldr == vk::TRUE
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: The objects are destroyed in reverse creation order, after
        // the device is idle. Objects created from the context (such as a
        // `Swapchain`) hold an `Arc` to it, so they are already gone.
        unsafe {
            if let Err(err) = self.device.device_wait_idle() {
                log::error!("device_wait_idle failed during shutdown: {err}");
            }
            self.device.destroy_device(None);
            if let Some(surface) = self.surface {
                self.surface_loader.destroy_surface(surface, None);
            }
            if let Some(debug) = self.debug.take() {
                debug
                    .loader
                    .destroy_debug_utils_messenger(debug.messenger, None);
            }
            self.instance.destroy_instance(None);
        }
    }
}

/// The Vulkan 1.2 features the engine needs: timeline semaphores and the
/// descriptor-indexing features behind bindless resources.
fn required_features12() -> vk::PhysicalDeviceVulkan12Features<'static> {
    vk::PhysicalDeviceVulkan12Features::default()
        .timeline_semaphore(true)
        .descriptor_indexing(true)
        .runtime_descriptor_array(true)
        .descriptor_binding_partially_bound(true)
        .descriptor_binding_sampled_image_update_after_bind(true)
        .descriptor_binding_storage_buffer_update_after_bind(true)
        .shader_sampled_image_array_non_uniform_indexing(true)
        .shader_storage_buffer_array_non_uniform_indexing(true)
}

fn supports_features12(features: &vk::PhysicalDeviceVulkan12Features<'_>) -> bool {
    [
        features.timeline_semaphore,
        features.descriptor_indexing,
        features.runtime_descriptor_array,
        features.descriptor_binding_partially_bound,
        features.descriptor_binding_sampled_image_update_after_bind,
        features.descriptor_binding_storage_buffer_update_after_bind,
        features.shader_sampled_image_array_non_uniform_indexing,
        features.shader_storage_buffer_array_non_uniform_indexing,
    ]
    .iter()
    .all(|&supported| supported == vk::TRUE)
}

fn pick_physical_device(
    instance: &ash::Instance,
    surface_loader: &khr::surface::Instance,
    surface: Option<vk::SurfaceKHR>,
) -> Result<(vk::PhysicalDevice, u32, String)> {
    // SAFETY: `instance` is a valid instance.
    let devices = unsafe { instance.enumerate_physical_devices()? };
    let mut rejected = Vec::new();
    let mut best: Option<(u32, vk::PhysicalDevice, u32, String)> = None;

    for device in devices {
        // SAFETY: `device` was enumerated from `instance`.
        let props = unsafe { instance.get_physical_device_properties(device) };
        let name = props
            .device_name_as_c_str()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "unknown GPU".to_owned());

        if props.api_version < vk::API_VERSION_1_3 {
            rejected.push(format!("{name}: Vulkan 1.3 not supported"));
            continue;
        }

        let mut features13 = vk::PhysicalDeviceVulkan13Features::default();
        let mut features12 = vk::PhysicalDeviceVulkan12Features::default();
        let mut features = vk::PhysicalDeviceFeatures2::default()
            .push_next(&mut features12)
            .push_next(&mut features13);
        // SAFETY: `device` supports Vulkan 1.3, so the 1.2 and 1.3 feature
        // structs are valid.
        unsafe { instance.get_physical_device_features2(device, &mut features) };
        if features13.dynamic_rendering == vk::FALSE || features13.synchronization2 == vk::FALSE {
            rejected.push(format!(
                "{name}: dynamic rendering or synchronization2 missing"
            ));
            continue;
        }
        if !supports_features12(&features12) {
            rejected.push(format!(
                "{name}: timeline semaphores or descriptor indexing missing"
            ));
            continue;
        }

        if surface.is_some() {
            // SAFETY: `device` was enumerated from `instance`.
            let extensions = unsafe { instance.enumerate_device_extension_properties(device)? };
            if !extensions
                .iter()
                .any(|ext| ext.extension_name_as_c_str().ok() == Some(khr::swapchain::NAME))
            {
                rejected.push(format!("{name}: VK_KHR_swapchain missing"));
                continue;
            }
        }

        // SAFETY: `device` was enumerated from `instance`.
        let families = unsafe { instance.get_physical_device_queue_family_properties(device) };
        let mut queue_family = None;
        for (index, family) in (0u32..).zip(families.iter()) {
            if !family.queue_flags.contains(vk::QueueFlags::GRAPHICS) {
                continue;
            }
            let presents = match surface {
                // SAFETY: `index` is a valid queue family index of `device`,
                // and `surface` was created from the same instance.
                Some(surface) => unsafe {
                    surface_loader.get_physical_device_surface_support(device, index, surface)?
                },
                None => true,
            };
            if presents {
                queue_family = Some(index);
                break;
            }
        }
        let Some(queue_family) = queue_family else {
            rejected.push(format!("{name}: no queue can both draw and present"));
            continue;
        };

        let score = match props.device_type {
            vk::PhysicalDeviceType::DISCRETE_GPU => 3,
            vk::PhysicalDeviceType::INTEGRATED_GPU => 2,
            vk::PhysicalDeviceType::VIRTUAL_GPU => 1,
            _ => 0,
        };
        if best
            .as_ref()
            .is_none_or(|(best_score, ..)| score > *best_score)
        {
            best = Some((score, device, queue_family, name));
        }
    }

    best.map(|(_, device, family, name)| (device, family, name))
        .ok_or_else(|| Error::NoSuitableDevice(rejected.join("; ")))
}
