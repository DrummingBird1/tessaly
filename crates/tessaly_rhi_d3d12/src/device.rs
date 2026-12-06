//! The Direct3D 12 device.

use std::ffi::CString;
use std::mem::ManuallyDrop;
use std::sync::Arc;

use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawWindowHandle};
use tessaly_rhi::{
    Access, Buffer, BufferDesc, BufferUsage, ComputePipelineDesc, DeviceInfo, Error as RhiError,
    Format, Frame, FrontFace, GpuTiming, GraphicsPipelineDesc, HandlePool, MemoryLocation,
    Pipeline, Result, Sampler, SamplerDesc, ShaderCode, Texture, TextureDesc, TextureUsage,
    VertexStepMode, markers,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows::core::{HSTRING, Interface, PCSTR};

use crate::command::D3d12CommandList;
use crate::timing::{MAX_QUERIES, Regions};
use crate::{convert, debug, dxil};

/// Number of frames the CPU may record ahead of the GPU.
pub const FRAMES_IN_FLIGHT: u32 = 2;
const BACKBUFFER_COUNT: u32 = 3;

pub(crate) const MAX_TEXTURES: u32 = 16 * 1024;
pub(crate) const MAX_BUFFERS: u32 = 16 * 1024;
pub(crate) const MAX_SAMPLERS: u32 = 2048;
/// Where each bindless array starts in the shader-visible resource heap.
pub(crate) const BUFFER_SRV_BASE: u32 = MAX_TEXTURES;
pub(crate) const BUFFER_UAV_BASE: u32 = MAX_TEXTURES + MAX_BUFFERS;
pub(crate) const BUFFER_CBV_BASE: u32 = MAX_TEXTURES + 2 * MAX_BUFFERS;
const RESOURCE_HEAP_SIZE: u32 = MAX_TEXTURES + 3 * MAX_BUFFERS;
/// How much of a storage buffer its constant buffer view covers: the most
/// one view can.
const UNIFORM_WINDOW: u64 = 64 * 1024;

/// Root parameters, in order. They match `bindless.slang`'s registers.
pub(crate) const ROOT_CONSTANTS: u32 = 0;
pub(crate) const ROOT_TEXTURES: u32 = 1;
pub(crate) const ROOT_SAMPLERS: u32 = 2;
pub(crate) const ROOT_BUFFERS: u32 = 3;
pub(crate) const ROOT_RW_BUFFERS: u32 = 4;
pub(crate) const ROOT_UNIFORM_BUFFERS: u32 = 5;

/// A window the device can present to.
pub trait SurfaceTarget: HasDisplayHandle + HasWindowHandle + Send + Sync {}

impl<T: HasDisplayHandle + HasWindowHandle + Send + Sync> SurfaceTarget for T {}

/// Options for creating a [`D3d12Device`].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DeviceDesc {
    /// Enables the Direct3D 12 debug layer when it is installed.
    ///
    /// Defaults to `true` in debug builds and `false` in release builds.
    pub debug_layer: bool,
    /// Uses WARP, the software rasterizer that ships with Windows, instead
    /// of a GPU. Defaults to `false`, or `true` when the environment
    /// variable `TESSALY_D3D12_WARP` is `1`.
    pub software: bool,
}

impl Default for DeviceDesc {
    fn default() -> Self {
        Self {
            debug_layer: cfg!(debug_assertions),
            software: std::env::var("TESSALY_D3D12_WARP").is_ok_and(|value| value == "1"),
        }
    }
}

/// Maps a Windows error to an RHI error.
pub(crate) fn hr(err: windows::core::Error) -> RhiError {
    let code = err.code();
    if code == DXGI_ERROR_DEVICE_REMOVED || code == DXGI_ERROR_DEVICE_RESET {
        RhiError::DeviceLost
    } else if code == windows::Win32::Foundation::E_OUTOFMEMORY {
        RhiError::OutOfMemory(err.message())
    } else {
        RhiError::Backend(err.to_string())
    }
}

/// A non-owning copy of an interface pointer, for the fields of Direct3D
/// structures that hold one without a reference.
pub(crate) fn borrowed<T: Interface>(interface: &T) -> ManuallyDrop<Option<T>> {
    // SAFETY: `Option<T>` has the layout of `T` (a non-null pointer), and
    // `ManuallyDrop` keeps the copy from being released, so the reference
    // count stays balanced. The caller uses it only while `interface` lives.
    unsafe { std::mem::transmute_copy(interface) }
}

/// A pointer to mapped memory of a buffer.
pub(crate) struct Mapped(pub *mut u8);

// SAFETY: The pointer refers to memory of a committed resource that lives as
// long as the entry that holds it; writes go through `&mut` access to that
// entry.
unsafe impl Send for Mapped {}

pub(crate) struct BufferEntry {
    pub resource: ID3D12Resource,
    pub desc: BufferDesc,
    pub mapped: Option<Mapped>,
    pub state: D3D12_RESOURCE_STATES,
    /// Buffers in upload and read-back heaps cannot change state.
    pub fixed_state: bool,
}

pub(crate) struct TextureEntry {
    pub resource: ID3D12Resource,
    pub desc: TextureDesc,
    pub state: D3D12_RESOURCE_STATES,
    pub rtv: Option<D3D12_CPU_DESCRIPTOR_HANDLE>,
    pub dsv: Option<D3D12_CPU_DESCRIPTOR_HANDLE>,
}

pub(crate) enum PipelineEntry {
    Graphics {
        pso: ID3D12PipelineState,
        topology: D3D_PRIMITIVE_TOPOLOGY,
        strides: Vec<u32>,
    },
    Compute {
        pso: ID3D12PipelineState,
    },
}

enum Garbage {
    Buffer(Buffer),
    Texture(Texture),
    Sampler(Sampler),
    Pipeline(Pipeline),
    /// A buffer made by the command list for one copy, held only to be
    /// released once the GPU is done with it.
    Resource(#[expect(dead_code, reason = "dropping it releases it")] ID3D12Resource),
}

pub(crate) struct Queries {
    pub heap: ID3D12QueryHeap,
    readback: ID3D12Resource,
    pub regions: Regions,
}

pub(crate) struct FrameSlot {
    allocator: ID3D12CommandAllocator,
    pub list: ID3D12GraphicsCommandList,
    fence_value: u64,
    pub queries: Option<Queries>,
}

struct Immediate {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
}

struct Swapchain {
    swapchain: IDXGISwapChain3,
    backbuffers: Vec<Texture>,
    width: u32,
    height: u32,
}

/// A Direct3D 12 device that implements [`tessaly_rhi::Device`].
pub struct D3d12Device {
    info: DeviceInfo,
    pub(crate) device: ID3D12Device,
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    fence_value: u64,
    event: HANDLE,
    pub(crate) root_signature: ID3D12RootSignature,
    pub(crate) resource_heap: ID3D12DescriptorHeap,
    pub(crate) sampler_heap: ID3D12DescriptorHeap,
    resource_increment: u32,
    sampler_increment: u32,
    rtv_heap: ID3D12DescriptorHeap,
    dsv_heap: ID3D12DescriptorHeap,
    rtv_increment: u32,
    dsv_increment: u32,
    pub(crate) buffers: HandlePool<markers::Buffer, BufferEntry>,
    pub(crate) textures: HandlePool<markers::Texture, TextureEntry>,
    samplers: HandlePool<markers::Sampler, ()>,
    pub(crate) pipelines: HandlePool<markers::Pipeline, PipelineEntry>,
    factory: IDXGIFactory4,
    swapchain: Option<Swapchain>,
    window_extent: (u32, u32),
    swapchain_dirty: bool,
    pub(crate) frames: Vec<FrameSlot>,
    /// Number of frames submitted so far.
    frame_number: u64,
    /// Number of frames the GPU is known to have finished.
    completed_frames: u64,
    pub(crate) recording: Option<usize>,
    garbage: Vec<(u64, Garbage)>,
    gpu_timings: Vec<GpuTiming>,
    /// Nanoseconds per timestamp tick.
    timestamp_period: f32,
    immediate: Immediate,
    info_queue: Option<ID3D12InfoQueue>,
    _window: Option<Arc<dyn SurfaceTarget>>,
}

impl std::fmt::Debug for D3d12Device {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("D3d12Device")
            .field("info", &self.info)
            .field("buffers", &self.buffers.len())
            .field("textures", &self.textures.len())
            .finish_non_exhaustive()
    }
}

fn wide(text: &str) -> HSTRING {
    HSTRING::from(text)
}

fn create_list(
    device: &ID3D12Device,
) -> Result<(ID3D12CommandAllocator, ID3D12GraphicsCommandList)> {
    // SAFETY: Creating an allocator and a closed list on a live device.
    unsafe {
        let allocator: ID3D12CommandAllocator = device
            .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
            .map_err(hr)?;
        let list: ID3D12GraphicsCommandList = device
            .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
            .map_err(hr)?;
        list.Close().map_err(hr)?;
        Ok((allocator, list))
    }
}

fn pick_adapter(factory: &IDXGIFactory6, software: bool) -> Result<(IDXGIAdapter1, String)> {
    let name_of = |adapter: &IDXGIAdapter1| -> String {
        // SAFETY: GetDesc1 fills a plain struct.
        let desc = unsafe { adapter.GetDesc1() }.unwrap_or_default();
        let len = desc
            .Description
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(desc.Description.len());
        String::from_utf16_lossy(&desc.Description[..len])
    };
    let suitable = |adapter: &IDXGIAdapter1| -> bool {
        let mut device: Option<ID3D12Device> = None;
        // SAFETY: Creating a device only to check support; it is dropped.
        unsafe { D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_12_0, &mut device) }.is_ok()
    };
    if !software {
        let mut i = 0;
        // SAFETY: Enumerating adapters until DXGI reports there are no more.
        while let Ok(adapter) = unsafe {
            factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
                i,
                DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
            )
        } {
            i += 1;
            // SAFETY: GetDesc1 fills a plain struct.
            let desc = unsafe { adapter.GetDesc1() }.map_err(hr)?;
            if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                continue;
            }
            if suitable(&adapter) {
                let name = name_of(&adapter);
                return Ok((adapter, name));
            }
        }
    }
    // SAFETY: WARP is always present on Windows 10 and later.
    let warp: IDXGIAdapter1 = unsafe { factory.EnumWarpAdapter() }.map_err(hr)?;
    let name = name_of(&warp);
    if software {
        Ok((warp, name))
    } else {
        Err(RhiError::Backend(
            "no GPU supports Direct3D 12 feature level 12_0; set TESSALY_D3D12_WARP=1 to use \
             the software rasterizer"
                .to_owned(),
        ))
    }
}

fn check_features(device: &ID3D12Device) -> Result<()> {
    let mut model = D3D12_FEATURE_DATA_SHADER_MODEL {
        HighestShaderModel: D3D_SHADER_MODEL_6_6,
    };
    // SAFETY: The pointer and size describe `model`.
    let model_ok = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_SHADER_MODEL,
            (&raw mut model).cast(),
            size_of_val(&model) as u32,
        )
    }
    .is_ok()
        && model.HighestShaderModel.0 >= D3D_SHADER_MODEL_6_6.0;
    if !model_ok {
        return Err(RhiError::Backend(
            "the GPU does not support Shader Model 6.6".to_owned(),
        ));
    }
    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS::default();
    // SAFETY: The pointer and size describe `options`.
    unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS,
            (&raw mut options).cast(),
            size_of_val(&options) as u32,
        )
    }
    .map_err(hr)?;
    if options.ResourceBindingTier.0 < D3D12_RESOURCE_BINDING_TIER_3.0 {
        return Err(RhiError::Backend(
            "the GPU does not support resource binding tier 3".to_owned(),
        ));
    }
    Ok(())
}

fn create_root_signature(device: &ID3D12Device) -> Result<ID3D12RootSignature> {
    let range = |kind, space| D3D12_DESCRIPTOR_RANGE1 {
        RangeType: kind,
        NumDescriptors: u32::MAX,
        BaseShaderRegister: 0,
        RegisterSpace: space,
        Flags: D3D12_DESCRIPTOR_RANGE_FLAG_DESCRIPTORS_VOLATILE,
        OffsetInDescriptorsFromTableStart: 0,
    };
    let ranges = [
        range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 1),
        range(D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER, 2),
        range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 3),
        range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 4),
        range(D3D12_DESCRIPTOR_RANGE_TYPE_CBV, 5),
    ];
    let table = |range: &D3D12_DESCRIPTOR_RANGE1| D3D12_ROOT_PARAMETER1 {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
        Anonymous: D3D12_ROOT_PARAMETER1_0 {
            DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE1 {
                NumDescriptorRanges: 1,
                pDescriptorRanges: std::ptr::from_ref(range),
            },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    };
    let parameters = [
        D3D12_ROOT_PARAMETER1 {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            Anonymous: D3D12_ROOT_PARAMETER1_0 {
                Constants: D3D12_ROOT_CONSTANTS {
                    ShaderRegister: 0,
                    RegisterSpace: 0,
                    Num32BitValues: tessaly_rhi::PUSH_CONSTANT_SIZE / 4,
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        },
        table(&ranges[0]),
        table(&ranges[1]),
        table(&ranges[2]),
        table(&ranges[3]),
        table(&ranges[4]),
    ];
    let desc = D3D12_VERSIONED_ROOT_SIGNATURE_DESC {
        Version: D3D_ROOT_SIGNATURE_VERSION_1_1,
        Anonymous: D3D12_VERSIONED_ROOT_SIGNATURE_DESC_0 {
            Desc_1_1: D3D12_ROOT_SIGNATURE_DESC1 {
                NumParameters: parameters.len() as u32,
                pParameters: parameters.as_ptr(),
                NumStaticSamplers: 0,
                pStaticSamplers: std::ptr::null(),
                Flags: D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT,
            },
        },
    };
    let mut blob: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    // SAFETY: `desc` and the arrays it points to live until the call returns.
    let serialized =
        unsafe { D3D12SerializeVersionedRootSignature(&desc, &mut blob, Some(&mut errors)) };
    if let Err(err) = serialized {
        let detail = errors.map(|errors| blob_text(&errors)).unwrap_or_default();
        return Err(RhiError::Backend(format!(
            "serializing the root signature failed: {err} {detail}"
        )));
    }
    let blob = blob.ok_or_else(|| RhiError::Backend("no root signature blob".to_owned()))?;
    // SAFETY: The blob's pointer and size describe its contents.
    unsafe {
        let bytes =
            std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        device.CreateRootSignature(0, bytes).map_err(hr)
    }
}

fn blob_text(blob: &ID3DBlob) -> String {
    // SAFETY: The blob's pointer and size describe its contents.
    let bytes = unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
    };
    String::from_utf8_lossy(bytes)
        .trim_end_matches('\0')
        .to_owned()
}

fn create_heap(
    device: &ID3D12Device,
    kind: D3D12_DESCRIPTOR_HEAP_TYPE,
    count: u32,
    shader_visible: bool,
) -> Result<(ID3D12DescriptorHeap, u32)> {
    let desc = D3D12_DESCRIPTOR_HEAP_DESC {
        Type: kind,
        NumDescriptors: count,
        Flags: if shader_visible {
            D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE
        } else {
            D3D12_DESCRIPTOR_HEAP_FLAG_NONE
        },
        NodeMask: 0,
    };
    // SAFETY: Creating a descriptor heap from a valid description.
    unsafe {
        let heap: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&desc).map_err(hr)?;
        Ok((heap, device.GetDescriptorHandleIncrementSize(kind)))
    }
}

fn cpu_handle(
    heap: &ID3D12DescriptorHeap,
    increment: u32,
    index: u32,
) -> D3D12_CPU_DESCRIPTOR_HANDLE {
    // SAFETY: Reading the start of a live heap.
    let start = unsafe { heap.GetCPUDescriptorHandleForHeapStart() };
    D3D12_CPU_DESCRIPTOR_HANDLE {
        ptr: start.ptr + (increment * index) as usize,
    }
}

pub(crate) fn gpu_handle(
    heap: &ID3D12DescriptorHeap,
    increment: u32,
    index: u32,
) -> D3D12_GPU_DESCRIPTOR_HANDLE {
    // SAFETY: Reading the start of a live shader-visible heap.
    let start = unsafe { heap.GetGPUDescriptorHandleForHeapStart() };
    D3D12_GPU_DESCRIPTOR_HANDLE {
        ptr: start.ptr + u64::from(increment * index),
    }
}

/// A buffer description in Direct3D 12 terms.
pub(crate) fn buffer_resource_desc(size: u64, flags: D3D12_RESOURCE_FLAGS) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Alignment: 0,
        // Constant buffer views need whole multiples of 256 bytes.
        Width: size
            .max(4)
            .next_multiple_of(u64::from(D3D12_CONSTANT_BUFFER_DATA_PLACEMENT_ALIGNMENT)),
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_UNKNOWN,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: flags,
    }
}

/// The copy layout of one mip level of a texture: its footprint, number of
/// rows, the tightly packed size of a row, and the total size.
pub(crate) struct Footprint {
    pub layout: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    pub rows: u32,
    pub row_size: u64,
    pub total: u64,
}

impl D3d12Device {
    /// Creates a device that renders to `window`, whose size in physical
    /// pixels is `width` by `height`.
    pub fn new(
        window: Arc<dyn SurfaceTarget>,
        width: u32,
        height: u32,
        desc: &DeviceDesc,
    ) -> Result<Self> {
        let hwnd = match window
            .window_handle()
            .map_err(|err| RhiError::Backend(err.to_string()))?
            .as_raw()
        {
            RawWindowHandle::Win32(handle) => HWND(handle.hwnd.get() as *mut _),
            other => {
                return Err(RhiError::InvalidUsage(format!(
                    "Direct3D 12 needs a Win32 window, not {other:?}"
                )));
            }
        };
        let mut device = Self::create(desc, Some(window))?;
        device.create_swapchain(hwnd, width, height)?;
        Ok(device)
    }

    /// Creates a device without a window, for offscreen rendering and tests.
    /// Its frames have no backbuffer.
    pub fn new_headless(desc: &DeviceDesc) -> Result<Self> {
        Self::create(desc, None)
    }

    fn create(desc: &DeviceDesc, window: Option<Arc<dyn SurfaceTarget>>) -> Result<Self> {
        let debug_layer = desc.debug_layer && debug::enable_debug_layer();
        let flags = if debug_layer {
            DXGI_CREATE_FACTORY_DEBUG
        } else {
            DXGI_CREATE_FACTORY_FLAGS(0)
        };
        // SAFETY: Creating a DXGI factory has no preconditions.
        let factory: IDXGIFactory6 = unsafe { CreateDXGIFactory2(flags) }.map_err(hr)?;
        let (adapter, name) = pick_adapter(&factory, desc.software)?;
        let mut device: Option<ID3D12Device> = None;
        // SAFETY: `adapter` supports feature level 12_0, checked above.
        unsafe { D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device) }.map_err(hr)?;
        let device = device.ok_or_else(|| RhiError::Backend("no device".to_owned()))?;
        check_features(&device)?;
        log::info!("Direct3D 12 device: {name}");

        let info_queue = if debug_layer {
            device.cast::<ID3D12InfoQueue>().ok()
        } else {
            None
        };
        if let Some(queue) = &info_queue {
            debug::filter_messages(queue);
        }

        // SAFETY: Creating the queue, fence and event from valid descriptions.
        let (queue, fence, event) = unsafe {
            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                    Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                    ..Default::default()
                })
                .map_err(hr)?;
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(hr)?;
            let event = CreateEventW(None, false, false, None).map_err(hr)?;
            (queue, fence, event)
        };
        // SAFETY: Reading the queue's timestamp frequency.
        let frequency = unsafe { queue.GetTimestampFrequency() }.unwrap_or(0);
        let timestamp_period = if frequency == 0 {
            0.0
        } else {
            (1e9 / frequency as f64) as f32
        };

        let root_signature = create_root_signature(&device)?;
        let (resource_heap, resource_increment) = create_heap(
            &device,
            D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            RESOURCE_HEAP_SIZE,
            true,
        )?;
        let (sampler_heap, sampler_increment) = create_heap(
            &device,
            D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER,
            MAX_SAMPLERS,
            true,
        )?;
        let (rtv_heap, rtv_increment) =
            create_heap(&device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV, MAX_TEXTURES, false)?;
        let (dsv_heap, dsv_increment) =
            create_heap(&device, D3D12_DESCRIPTOR_HEAP_TYPE_DSV, MAX_TEXTURES, false)?;

        let mut frames = Vec::new();
        for _ in 0..FRAMES_IN_FLIGHT {
            let (allocator, list) = create_list(&device)?;
            let queries = if timestamp_period > 0.0 {
                Some(Self::create_queries(&device)?)
            } else {
                None
            };
            frames.push(FrameSlot {
                allocator,
                list,
                fence_value: 0,
                queries,
            });
        }
        let (allocator, list) = create_list(&device)?;

        Ok(Self {
            info: {
                let mut info = DeviceInfo::new(name, "Direct3D 12", FRAMES_IN_FLIGHT);
                info.supports_bc = true;
                info.supports_astc = false;
                info
            },
            device,
            queue,
            fence,
            fence_value: 0,
            event,
            root_signature,
            resource_heap,
            sampler_heap,
            resource_increment,
            sampler_increment,
            rtv_heap,
            dsv_heap,
            rtv_increment,
            dsv_increment,
            buffers: HandlePool::new(),
            textures: HandlePool::new(),
            samplers: HandlePool::new(),
            pipelines: HandlePool::new(),
            factory: factory.cast().map_err(hr)?,
            swapchain: None,
            window_extent: (0, 0),
            swapchain_dirty: false,
            frames,
            frame_number: 0,
            completed_frames: 0,
            recording: None,
            garbage: Vec::new(),
            gpu_timings: Vec::new(),
            timestamp_period,
            immediate: Immediate { allocator, list },
            info_queue,
            _window: window,
        })
    }

    fn create_queries(device: &ID3D12Device) -> Result<Queries> {
        let desc = D3D12_QUERY_HEAP_DESC {
            Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
            Count: MAX_QUERIES,
            NodeMask: 0,
        };
        let mut heap: Option<ID3D12QueryHeap> = None;
        // SAFETY: Creating a query heap from a valid description.
        unsafe { device.CreateQueryHeap(&desc, &mut heap) }.map_err(hr)?;
        let readback = Self::committed_buffer(
            device,
            u64::from(MAX_QUERIES) * 8,
            D3D12_HEAP_TYPE_READBACK,
            D3D12_RESOURCE_FLAG_NONE,
            D3D12_RESOURCE_STATE_COPY_DEST,
        )?;
        Ok(Queries {
            heap: heap.ok_or_else(|| RhiError::Backend("no query heap".to_owned()))?,
            readback,
            regions: Regions::default(),
        })
    }

    pub(crate) fn committed_buffer(
        device: &ID3D12Device,
        size: u64,
        heap: D3D12_HEAP_TYPE,
        flags: D3D12_RESOURCE_FLAGS,
        state: D3D12_RESOURCE_STATES,
    ) -> Result<ID3D12Resource> {
        let properties = D3D12_HEAP_PROPERTIES {
            Type: heap,
            ..Default::default()
        };
        let desc = buffer_resource_desc(size, flags);
        let mut resource: Option<ID3D12Resource> = None;
        // SAFETY: The heap properties and description are valid for a buffer.
        unsafe {
            device.CreateCommittedResource(
                &properties,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                state,
                None,
                &mut resource,
            )
        }
        .map_err(hr)?;
        resource.ok_or_else(|| RhiError::Backend("no resource".to_owned()))
    }

    /// The Direct3D 12 device, for tools that need raw access.
    pub fn raw(&self) -> &ID3D12Device {
        &self.device
    }

    fn create_swapchain(&mut self, hwnd: HWND, width: u32, height: u32) -> Result<()> {
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width.max(1),
            Height: height.max(1),
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: BACKBUFFER_COUNT,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_UNSPECIFIED,
            Flags: 0,
        };
        // SAFETY: The queue and window are live, and the description valid.
        let swapchain: IDXGISwapChain3 = unsafe {
            let swapchain = self
                .factory
                .CreateSwapChainForHwnd(&self.queue, hwnd, &desc, None, None)
                .map_err(hr)?;
            let _ = self
                .factory
                .MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER);
            swapchain.cast().map_err(hr)?
        };
        self.swapchain = Some(Swapchain {
            swapchain,
            backbuffers: Vec::new(),
            width: desc.Width,
            height: desc.Height,
        });
        self.window_extent = (width, height);
        self.register_backbuffers()
    }

    fn register_backbuffers(&mut self) -> Result<()> {
        let Some(swapchain) = &mut self.swapchain else {
            return Ok(());
        };
        let mut images = Vec::new();
        for i in 0..BACKBUFFER_COUNT {
            // SAFETY: `i` is below the swap chain's buffer count.
            let resource: ID3D12Resource =
                unsafe { swapchain.swapchain.GetBuffer(i) }.map_err(hr)?;
            // SAFETY: Naming a live resource.
            let _ = unsafe { resource.SetName(&wide(&format!("swapchain image {i}"))) };
            images.push(resource);
        }
        let desc = TextureDesc::new_2d(
            swapchain.width,
            swapchain.height,
            Format::Bgra8Srgb,
            TextureUsage::COLOR_ATTACHMENT | TextureUsage::TRANSFER_DST,
        );
        let mut handles = Vec::new();
        for resource in images {
            let index = self.textures.next_index();
            let rtv = cpu_handle(&self.rtv_heap, self.rtv_increment, index);
            let view = D3D12_RENDER_TARGET_VIEW_DESC {
                Format: DXGI_FORMAT_B8G8R8A8_UNORM_SRGB,
                ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            // SAFETY: The descriptor slot belongs to the texture being added.
            unsafe {
                self.device
                    .CreateRenderTargetView(&resource, Some(&view), rtv);
            }
            handles.push(self.textures.insert(TextureEntry {
                resource,
                desc,
                state: D3D12_RESOURCE_STATE_PRESENT,
                rtv: Some(rtv),
                dsv: None,
            }));
        }
        if let Some(swapchain) = &mut self.swapchain {
            swapchain.backbuffers = handles;
        }
        Ok(())
    }

    fn recreate_swapchain(&mut self) -> Result<()> {
        self.wait_for_gpu()?;
        let (width, height) = self.window_extent;
        let Some(swapchain) = &mut self.swapchain else {
            return Ok(());
        };
        for texture in std::mem::take(&mut swapchain.backbuffers) {
            self.textures.remove(texture);
        }
        let Some(swapchain) = &mut self.swapchain else {
            return Ok(());
        };
        // SAFETY: Every reference to the old buffers was released above, and
        // the GPU is idle.
        unsafe {
            swapchain
                .swapchain
                .ResizeBuffers(
                    0,
                    width,
                    height,
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )
                .map_err(hr)?;
        }
        swapchain.width = width;
        swapchain.height = height;
        self.swapchain_dirty = false;
        self.register_backbuffers()
    }

    fn signal(&mut self) -> Result<u64> {
        self.fence_value += 1;
        // SAFETY: Signaling a fence of this device on its queue.
        unsafe { self.queue.Signal(&self.fence, self.fence_value) }.map_err(hr)?;
        Ok(self.fence_value)
    }

    fn wait_fence(&self, value: u64) -> Result<()> {
        // SAFETY: The fence and event are live; waiting on our own event.
        unsafe {
            if self.fence.GetCompletedValue() >= value {
                return Ok(());
            }
            self.fence
                .SetEventOnCompletion(value, self.event)
                .map_err(hr)?;
            WaitForSingleObject(self.event, INFINITE);
        }
        Ok(())
    }

    fn wait_for_gpu(&mut self) -> Result<()> {
        let value = self.signal()?;
        self.wait_fence(value)?;
        self.completed_frames = self.frame_number;
        Ok(())
    }

    fn drain_debug_messages(&self) {
        if let Some(queue) = &self.info_queue {
            debug::drain_messages(queue);
        }
    }

    fn defer(&mut self, garbage: Garbage) {
        self.garbage.push((self.frame_number, garbage));
    }

    pub(crate) fn defer_resource(&mut self, resource: ID3D12Resource) {
        self.defer(Garbage::Resource(resource));
    }

    fn retire_garbage(&mut self) {
        let completed = self.completed_frames;
        let (done, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.garbage)
            .into_iter()
            .partition(|(frame, _)| *frame < completed);
        self.garbage = kept;
        for (_, garbage) in done {
            match garbage {
                Garbage::Buffer(buffer) => {
                    self.buffers.remove(buffer);
                }
                Garbage::Texture(texture) => {
                    self.textures.remove(texture);
                }
                Garbage::Sampler(sampler) => {
                    self.samplers.remove(sampler);
                }
                Garbage::Pipeline(pipeline) => {
                    self.pipelines.remove(pipeline);
                }
                Garbage::Resource(_) => {}
            }
        }
    }

    /// Binds the heaps, the root signature and the bindless tables.
    pub(crate) fn prepare_list(&self, list: &ID3D12GraphicsCommandList) {
        let tables = [
            (
                ROOT_TEXTURES,
                &self.resource_heap,
                self.resource_increment,
                0,
            ),
            (ROOT_SAMPLERS, &self.sampler_heap, self.sampler_increment, 0),
            (
                ROOT_BUFFERS,
                &self.resource_heap,
                self.resource_increment,
                BUFFER_SRV_BASE,
            ),
            (
                ROOT_RW_BUFFERS,
                &self.resource_heap,
                self.resource_increment,
                BUFFER_UAV_BASE,
            ),
            (
                ROOT_UNIFORM_BUFFERS,
                &self.resource_heap,
                self.resource_increment,
                BUFFER_CBV_BASE,
            ),
        ];
        // SAFETY: The heaps and root signature belong to this device, and the
        // list is open for recording.
        unsafe {
            list.SetDescriptorHeaps(&[
                Some(self.resource_heap.clone()),
                Some(self.sampler_heap.clone()),
            ]);
            list.SetGraphicsRootSignature(&self.root_signature);
            list.SetComputeRootSignature(&self.root_signature);
            for (parameter, heap, increment, base) in tables {
                let handle = gpu_handle(heap, increment, base);
                list.SetGraphicsRootDescriptorTable(parameter, handle);
                list.SetComputeRootDescriptorTable(parameter, handle);
            }
        }
    }

    /// Records commands with `record`, submits them and waits for them.
    fn immediate(&mut self, record: impl FnOnce(&mut D3d12CommandList<'_>)) -> Result<()> {
        let Immediate { allocator, list } = &self.immediate;
        let (allocator, list) = (allocator.clone(), list.clone());
        // SAFETY: The previous immediate submission was waited for, so the
        // allocator is not in use.
        unsafe {
            allocator.Reset().map_err(hr)?;
            list.Reset(&allocator, None).map_err(hr)?;
        }
        self.prepare_list(&list);
        {
            let mut cmd = D3d12CommandList::new(self, list.clone(), None);
            record(&mut cmd);
        }
        // SAFETY: The list was fully recorded and only uses live resources.
        unsafe {
            list.Close().map_err(hr)?;
            self.queue
                .ExecuteCommandLists(&[Some(list.cast::<ID3D12CommandList>().map_err(hr)?)]);
        }
        let value = self.signal()?;
        self.wait_fence(value)?;
        self.drain_debug_messages();
        Ok(())
    }

    fn resolve_timings(&mut self, slot: usize) {
        let period = self.timestamp_period;
        let Some(queries) = &mut self.frames[slot].queries else {
            return;
        };
        let count = queries.regions.query_count() as usize;
        if count == 0 {
            return;
        }
        let mut timestamps = vec![0u64; count];
        let range = D3D12_RANGE {
            Begin: 0,
            End: count * 8,
        };
        let mut data = std::ptr::null_mut();
        // SAFETY: The GPU finished the frame that resolved these queries, and
        // the copy stays within the mapped range.
        unsafe {
            if queries
                .readback
                .Map(0, Some(&range), Some(&mut data))
                .is_ok()
            {
                std::ptr::copy_nonoverlapping(data.cast::<u64>(), timestamps.as_mut_ptr(), count);
                queries.readback.Unmap(0, Some(&D3D12_RANGE::default()));
            }
        }
        self.gpu_timings = queries.regions.resolve(&timestamps, period, 64);
    }

    pub(crate) fn texture_entry(&self, texture: Texture) -> &TextureEntry {
        self.textures
            .get(texture)
            .unwrap_or_else(|| panic!("unknown texture {texture:?}"))
    }

    pub(crate) fn buffer_entry(&self, buffer: Buffer) -> &BufferEntry {
        self.buffers
            .get(buffer)
            .unwrap_or_else(|| panic!("unknown buffer {buffer:?}"))
    }

    /// The copy layout of mip `mip` of a texture, placed at `offset`.
    pub(crate) fn footprint(&self, desc: &D3D12_RESOURCE_DESC, mip: u32, offset: u64) -> Footprint {
        let mut layout = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let mut rows = 0u32;
        let mut row_size = 0u64;
        let mut total = 0u64;
        // SAFETY: Every out pointer refers to one local value, matching the
        // one subresource asked for.
        unsafe {
            self.device.GetCopyableFootprints(
                desc,
                mip,
                1,
                offset,
                Some(&mut layout),
                Some(&mut rows),
                Some(&mut row_size),
                Some(&mut total),
            );
        }
        Footprint {
            layout,
            rows,
            row_size,
            total,
        }
    }

    fn create_raw_buffer(&mut self, desc: &BufferDesc, label: &str) -> Result<BufferEntry> {
        let (heap, state, fixed) = match desc.memory {
            MemoryLocation::GpuOnly => {
                (D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_COMMON, false)
            }
            MemoryLocation::CpuToGpu => (
                D3D12_HEAP_TYPE_UPLOAD,
                D3D12_RESOURCE_STATE_GENERIC_READ,
                true,
            ),
            MemoryLocation::GpuToCpu => (
                D3D12_HEAP_TYPE_READBACK,
                D3D12_RESOURCE_STATE_COPY_DEST,
                true,
            ),
        };
        let flags = if desc.usage.contains(BufferUsage::STORAGE) && !fixed {
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
        } else {
            D3D12_RESOURCE_FLAG_NONE
        };
        let resource = Self::committed_buffer(&self.device, desc.size, heap, flags, state)?;
        // SAFETY: Naming a live resource.
        let _ = unsafe { resource.SetName(&wide(label)) };
        let mapped = if fixed {
            let mut data = std::ptr::null_mut();
            // SAFETY: Upload and read-back buffers can stay mapped for their
            // whole life.
            unsafe { resource.Map(0, None, Some(&mut data)) }.map_err(hr)?;
            Some(Mapped(data.cast()))
        } else {
            None
        };
        Ok(BufferEntry {
            resource,
            desc: *desc,
            mapped,
            state,
            fixed_state: fixed,
        })
    }

    fn texture_resource_desc(desc: &TextureDesc) -> Result<D3D12_RESOURCE_DESC> {
        let format = convert::resource_format(desc.format).ok_or_else(|| {
            RhiError::InvalidUsage(format!("{:?} is not supported by Direct3D 12", desc.format))
        })?;
        let mut flags = D3D12_RESOURCE_FLAG_NONE;
        if desc.usage.contains(TextureUsage::COLOR_ATTACHMENT) {
            flags |= D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
        }
        if desc.usage.contains(TextureUsage::DEPTH_ATTACHMENT) {
            flags |= D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
            if !desc.usage.contains(TextureUsage::SAMPLED) {
                flags |= D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE;
            }
        }
        if desc.usage.contains(TextureUsage::STORAGE) {
            flags |= D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        }
        Ok(D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Alignment: 0,
            Width: u64::from(desc.width),
            Height: desc.height,
            DepthOrArraySize: 1,
            MipLevels: desc.mip_levels as u16,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: flags,
        })
    }

    fn shader<'a>(code: &ShaderCode<'a>, label: &str) -> Result<&'a [u8]> {
        code.module.dxil(code.entry_point).ok_or_else(|| {
            RhiError::InvalidUsage(format!(
                "`{label}`: the shader module has no DXIL for `{}`; rebuild the shaders with \
                 tessaly-shaderc",
                code.entry_point
            ))
        })
    }
}

fn bytecode(code: &[u8]) -> D3D12_SHADER_BYTECODE {
    D3D12_SHADER_BYTECODE {
        pShaderBytecode: code.as_ptr().cast(),
        BytecodeLength: code.len(),
    }
}

impl tessaly_rhi::Device for D3d12Device {
    type CommandList<'a> = D3d12CommandList<'a>;

    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn gpu_timings(&self) -> &[GpuTiming] {
        &self.gpu_timings
    }

    fn create_buffer(&mut self, desc: &BufferDesc, label: &str) -> Result<Buffer> {
        let index = self.buffers.next_index();
        if desc.usage.contains(BufferUsage::STORAGE) && index >= MAX_BUFFERS {
            return Err(RhiError::InvalidUsage(format!(
                "more than {MAX_BUFFERS} storage buffers"
            )));
        }
        let entry = self.create_raw_buffer(desc, label)?;
        if desc.usage.contains(BufferUsage::STORAGE) {
            let elements = (desc.size.max(4) / 4) as u32;
            let srv = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_R32_TYPELESS,
                ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_SRV {
                        FirstElement: 0,
                        NumElements: elements,
                        StructureByteStride: 0,
                        Flags: D3D12_BUFFER_SRV_FLAG_RAW,
                    },
                },
            };
            // SAFETY: The descriptor slots belong to the buffer being added.
            unsafe {
                self.device.CreateShaderResourceView(
                    &entry.resource,
                    Some(&srv),
                    cpu_handle(
                        &self.resource_heap,
                        self.resource_increment,
                        BUFFER_SRV_BASE + index,
                    ),
                );
                // The shaders read data that is the same for a whole draw
                // through this view: on NVIDIA's driver that is much faster
                // than through the raw view above.
                let cbv = D3D12_CONSTANT_BUFFER_VIEW_DESC {
                    BufferLocation: entry.resource.GetGPUVirtualAddress(),
                    SizeInBytes: buffer_resource_desc(desc.size, D3D12_RESOURCE_FLAG_NONE)
                        .Width
                        .min(UNIFORM_WINDOW) as u32,
                };
                self.device.CreateConstantBufferView(
                    Some(&cbv),
                    cpu_handle(
                        &self.resource_heap,
                        self.resource_increment,
                        BUFFER_CBV_BASE + index,
                    ),
                );
                if !entry.fixed_state {
                    let uav = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                        Format: DXGI_FORMAT_R32_TYPELESS,
                        ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
                        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                            Buffer: D3D12_BUFFER_UAV {
                                FirstElement: 0,
                                NumElements: elements,
                                StructureByteStride: 0,
                                CounterOffsetInBytes: 0,
                                Flags: D3D12_BUFFER_UAV_FLAG_RAW,
                            },
                        },
                    };
                    self.device.CreateUnorderedAccessView(
                        &entry.resource,
                        None,
                        Some(&uav),
                        cpu_handle(
                            &self.resource_heap,
                            self.resource_increment,
                            BUFFER_UAV_BASE + index,
                        ),
                    );
                }
            }
        }
        Ok(self.buffers.insert(entry))
    }

    fn create_texture(&mut self, desc: &TextureDesc, label: &str) -> Result<Texture> {
        let index = self.textures.next_index();
        if index >= MAX_TEXTURES {
            return Err(RhiError::InvalidUsage(format!(
                "more than {MAX_TEXTURES} textures"
            )));
        }
        let resource_desc = Self::texture_resource_desc(desc)?;
        let properties = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let mut resource: Option<ID3D12Resource> = None;
        // SAFETY: The description was validated above.
        unsafe {
            self.device.CreateCommittedResource(
                &properties,
                D3D12_HEAP_FLAG_NONE,
                &resource_desc,
                D3D12_RESOURCE_STATE_COMMON,
                None,
                &mut resource,
            )
        }
        .map_err(hr)?;
        let resource = resource.ok_or_else(|| RhiError::Backend("no resource".to_owned()))?;
        // SAFETY: Naming a live resource.
        let _ = unsafe { resource.SetName(&wide(label)) };
        let view_format = convert::view_format(desc.format).unwrap_or(DXGI_FORMAT_UNKNOWN);
        let mut rtv = None;
        let mut dsv = None;
        // SAFETY: The descriptor slots belong to the texture being added, and
        // the views match the resource's format and usage.
        unsafe {
            if desc.usage.contains(TextureUsage::SAMPLED) {
                let srv = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: view_format,
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                        Texture2D: D3D12_TEX2D_SRV {
                            MostDetailedMip: 0,
                            MipLevels: desc.mip_levels,
                            PlaneSlice: 0,
                            ResourceMinLODClamp: 0.0,
                        },
                    },
                };
                self.device.CreateShaderResourceView(
                    &resource,
                    Some(&srv),
                    cpu_handle(&self.resource_heap, self.resource_increment, index),
                );
            }
            if desc.usage.contains(TextureUsage::COLOR_ATTACHMENT) {
                let handle = cpu_handle(&self.rtv_heap, self.rtv_increment, index);
                let view = D3D12_RENDER_TARGET_VIEW_DESC {
                    Format: view_format,
                    ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                };
                self.device
                    .CreateRenderTargetView(&resource, Some(&view), handle);
                rtv = Some(handle);
            }
            if desc.usage.contains(TextureUsage::DEPTH_ATTACHMENT) {
                let handle = cpu_handle(&self.dsv_heap, self.dsv_increment, index);
                let view = D3D12_DEPTH_STENCIL_VIEW_DESC {
                    Format: convert::depth_format(desc.format),
                    ViewDimension: D3D12_DSV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                };
                self.device
                    .CreateDepthStencilView(&resource, Some(&view), handle);
                dsv = Some(handle);
            }
        }
        Ok(self.textures.insert(TextureEntry {
            resource,
            desc: *desc,
            state: D3D12_RESOURCE_STATE_COMMON,
            rtv,
            dsv,
        }))
    }

    fn create_sampler(&mut self, desc: &SamplerDesc) -> Result<Sampler> {
        let index = self.samplers.next_index();
        if index >= MAX_SAMPLERS {
            return Err(RhiError::InvalidUsage(format!(
                "more than {MAX_SAMPLERS} samplers"
            )));
        }
        // SAFETY: The descriptor slot belongs to the sampler being added.
        unsafe {
            self.device.CreateSampler(
                &convert::sampler(desc),
                cpu_handle(&self.sampler_heap, self.sampler_increment, index),
            );
        }
        Ok(self.samplers.insert(()))
    }

    fn create_graphics_pipeline(&mut self, desc: &GraphicsPipelineDesc<'_>) -> Result<Pipeline> {
        let vs = Self::shader(&desc.vertex, desc.label)?;
        let ps = desc
            .fragment
            .as_ref()
            .map(|code| Self::shader(code, desc.label))
            .transpose()?;
        let signature = dxil::input_signature(vs).unwrap_or_default();
        let mut names = Vec::new();
        let mut elements = Vec::new();
        let mut strides = Vec::new();
        for (slot, layout) in (0u32..).zip(desc.vertex_buffers) {
            strides.push(layout.stride);
            for attribute in layout.attributes {
                let Some(input) = dxil::input_for_location(&signature, attribute.location) else {
                    continue; // The shader does not read this attribute.
                };
                let name = CString::new(input.name.as_str())
                    .map_err(|_| RhiError::InvalidUsage("semantic contains NUL".to_owned()))?;
                names.push(name);
                let (class, rate) = match layout.step_mode {
                    VertexStepMode::Vertex => (D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0),
                    VertexStepMode::Instance => (D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA, 1),
                };
                elements.push((input.index, attribute, slot, class, rate));
            }
        }
        let input_elements: Vec<_> = elements
            .iter()
            .zip(&names)
            .map(
                |(&(index, attribute, slot, class, rate), name)| D3D12_INPUT_ELEMENT_DESC {
                    SemanticName: PCSTR(name.as_ptr().cast()),
                    SemanticIndex: index,
                    Format: convert::vertex_format(attribute.format),
                    InputSlot: slot,
                    AlignedByteOffset: attribute.offset,
                    InputSlotClass: class,
                    InstanceDataStepRate: rate,
                },
            )
            .collect();

        let mut blend = D3D12_BLEND_DESC {
            AlphaToCoverageEnable: false.into(),
            IndependentBlendEnable: true.into(),
            RenderTarget: [convert::blend(None); 8],
        };
        let mut rtv_formats = [DXGI_FORMAT_UNKNOWN; 8];
        for (i, target) in desc.color_targets.iter().enumerate().take(8) {
            blend.RenderTarget[i] = convert::blend(target.blend);
            rtv_formats[i] = convert::view_format(target.format).unwrap_or(DXGI_FORMAT_UNKNOWN);
        }
        let depth = desc.depth;
        let pso_desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: borrowed(&self.root_signature),
            VS: bytecode(vs),
            PS: ps.map(bytecode).unwrap_or_default(),
            BlendState: blend,
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC {
                FillMode: D3D12_FILL_MODE_SOLID,
                CullMode: convert::cull_mode(desc.cull_mode),
                FrontCounterClockwise: (desc.front_face == FrontFace::CounterClockwise).into(),
                DepthClipEnable: true.into(),
                ..Default::default()
            },
            DepthStencilState: D3D12_DEPTH_STENCIL_DESC {
                DepthEnable: depth.is_some().into(),
                DepthWriteMask: if depth.is_some_and(|depth| depth.write) {
                    D3D12_DEPTH_WRITE_MASK_ALL
                } else {
                    D3D12_DEPTH_WRITE_MASK_ZERO
                },
                DepthFunc: depth.map_or(D3D12_COMPARISON_FUNC_ALWAYS, |depth| {
                    convert::compare_op(depth.compare)
                }),
                ..Default::default()
            },
            InputLayout: D3D12_INPUT_LAYOUT_DESC {
                pInputElementDescs: input_elements.as_ptr(),
                NumElements: input_elements.len() as u32,
            },
            PrimitiveTopologyType: convert::topology_type(desc.topology),
            NumRenderTargets: desc.color_targets.len().min(8) as u32,
            RTVFormats: rtv_formats,
            DSVFormat: depth.map_or(DXGI_FORMAT_UNKNOWN, |depth| {
                convert::depth_format(depth.format)
            }),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            ..Default::default()
        };
        // SAFETY: Every pointer in `pso_desc` refers to data that lives until
        // the call returns, and the root signature is the device's.
        let pso: ID3D12PipelineState =
            unsafe { self.device.CreateGraphicsPipelineState(&pso_desc) }.map_err(|err| {
                self.drain_debug_messages();
                RhiError::InvalidUsage(format!("`{}`: {err}", desc.label))
            })?;
        // SAFETY: Naming a live object.
        let _ = unsafe { pso.SetName(&wide(desc.label)) };
        Ok(self.pipelines.insert(PipelineEntry::Graphics {
            pso,
            topology: convert::topology(desc.topology),
            strides,
        }))
    }

    fn create_compute_pipeline(&mut self, desc: &ComputePipelineDesc<'_>) -> Result<Pipeline> {
        let cs = Self::shader(&desc.shader, desc.label)?;
        let pso_desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: borrowed(&self.root_signature),
            CS: bytecode(cs),
            ..Default::default()
        };
        // SAFETY: The shader code lives until the call returns, and the root
        // signature is the device's.
        let pso: ID3D12PipelineState = unsafe { self.device.CreateComputePipelineState(&pso_desc) }
            .map_err(|err| {
                self.drain_debug_messages();
                RhiError::InvalidUsage(format!("`{}`: {err}", desc.label))
            })?;
        // SAFETY: Naming a live object.
        let _ = unsafe { pso.SetName(&wide(desc.label)) };
        Ok(self.pipelines.insert(PipelineEntry::Compute { pso }))
    }

    fn destroy_buffer(&mut self, buffer: Buffer) {
        self.defer(Garbage::Buffer(buffer));
    }

    fn destroy_texture(&mut self, texture: Texture) {
        self.defer(Garbage::Texture(texture));
    }

    fn destroy_sampler(&mut self, sampler: Sampler) {
        self.defer(Garbage::Sampler(sampler));
    }

    fn destroy_pipeline(&mut self, pipeline: Pipeline) {
        self.defer(Garbage::Pipeline(pipeline));
    }

    fn texture_desc(&self, texture: Texture) -> Option<TextureDesc> {
        self.textures.get(texture).map(|entry| entry.desc)
    }

    fn texture_index(&self, texture: Texture) -> u32 {
        let entry = self.texture_entry(texture);
        assert!(
            entry.desc.usage.contains(TextureUsage::SAMPLED),
            "{texture:?} was not created with TextureUsage::SAMPLED"
        );
        texture.index()
    }

    fn sampler_index(&self, sampler: Sampler) -> u32 {
        assert!(
            self.samplers.get(sampler).is_some(),
            "unknown sampler {sampler:?}"
        );
        sampler.index()
    }

    fn buffer_index(&self, buffer: Buffer) -> u32 {
        let entry = self.buffer_entry(buffer);
        assert!(
            entry.desc.usage.contains(BufferUsage::STORAGE),
            "{buffer:?} was not created with BufferUsage::STORAGE"
        );
        buffer.index()
    }

    fn write_buffer(&mut self, buffer: Buffer, offset: u64, data: &[u8]) -> Result<()> {
        let entry = self
            .buffers
            .get_mut(buffer)
            .ok_or_else(|| RhiError::InvalidUsage(format!("unknown buffer {buffer:?}")))?;
        if offset + data.len() as u64 > entry.desc.size {
            return Err(RhiError::InvalidUsage(format!(
                "write of {} bytes at {offset} exceeds {buffer:?} ({} bytes)",
                data.len(),
                entry.desc.size
            )));
        }
        let mapped = entry
            .mapped
            .as_ref()
            .filter(|_| entry.desc.memory == MemoryLocation::CpuToGpu)
            .ok_or_else(|| {
                RhiError::InvalidUsage(format!("{buffer:?} is not mapped (use CpuToGpu memory)"))
            })?;
        // SAFETY: The range was checked against the buffer's size, and the
        // mapping covers the whole buffer.
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), mapped.0.add(offset as usize), data.len());
        }
        Ok(())
    }

    fn upload_buffer(&mut self, buffer: Buffer, offset: u64, data: &[u8]) -> Result<()> {
        let size = self.buffer_entry(buffer).desc.size;
        if offset + data.len() as u64 > size {
            return Err(RhiError::InvalidUsage(format!(
                "upload of {} bytes at {offset} exceeds {buffer:?}",
                data.len()
            )));
        }
        if data.is_empty() {
            return Ok(());
        }
        let staging = self.create_buffer(
            &BufferDesc::new(
                data.len() as u64,
                BufferUsage::TRANSFER_SRC,
                MemoryLocation::CpuToGpu,
            ),
            "upload staging",
        )?;
        let result = self.write_buffer(staging, 0, data).and_then(|()| {
            self.immediate(|cmd| {
                cmd.transition_buffer(buffer, D3D12_RESOURCE_STATE_COPY_DEST);
                cmd.raw_copy_buffer(staging, 0, buffer, offset, data.len() as u64);
            })
        });
        self.buffers.remove(staging);
        result
    }

    fn upload_texture(
        &mut self,
        texture: Texture,
        data: &[u8],
        final_access: Access,
    ) -> Result<()> {
        let entry = self.texture_entry(texture);
        let desc = entry.desc;
        // SAFETY: Reading the description of a live resource.
        let resource_desc = unsafe { entry.resource.GetDesc() };
        let mut total = 0u64;
        for mip in 0..desc.mip_levels {
            total += desc
                .format
                .level_size((desc.width >> mip).max(1), (desc.height >> mip).max(1));
        }
        if data.len() as u64 != total {
            return Err(RhiError::InvalidUsage(format!(
                "texture upload has {} bytes, {texture:?} needs {total}",
                data.len()
            )));
        }
        // Lay the mips out as Direct3D 12 wants them: rows 256-byte aligned,
        // levels 512-byte aligned.
        let mut footprints = Vec::new();
        let mut staging_size = 0u64;
        for mip in 0..desc.mip_levels {
            let offset = staging_size.next_multiple_of(512);
            let footprint = self.footprint(&resource_desc, mip, offset);
            staging_size = offset + footprint.total;
            footprints.push(footprint);
        }
        let staging = self.create_buffer(
            &BufferDesc::new(
                staging_size,
                BufferUsage::TRANSFER_SRC,
                MemoryLocation::CpuToGpu,
            ),
            "texture staging",
        )?;
        {
            let mapped = self.buffer_entry(staging).mapped.as_ref().map(|m| m.0);
            let Some(mapped) = mapped else {
                return Err(RhiError::Backend("staging buffer is not mapped".to_owned()));
            };
            let mut source = 0usize;
            for footprint in &footprints {
                let pitch = footprint.layout.Footprint.RowPitch as usize;
                for row in 0..footprint.rows as usize {
                    let len = footprint.row_size as usize;
                    // SAFETY: The source range lies in `data`, whose size was
                    // checked, and the destination in the staging buffer,
                    // which is as large as the footprints.
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            data.as_ptr().add(source),
                            mapped.add(footprint.layout.Offset as usize + row * pitch),
                            len,
                        );
                    }
                    source += len;
                }
            }
        }
        let result = self.immediate(|cmd| {
            cmd.transition_texture(texture, D3D12_RESOURCE_STATE_COPY_DEST);
            for (mip, footprint) in (0u32..).zip(&footprints) {
                cmd.raw_copy_to_texture(staging, footprint.layout, texture, mip);
            }
            if let Some(state) = convert::state(final_access, true) {
                cmd.transition_texture(texture, state);
            }
        });
        self.buffers.remove(staging);
        result
    }

    fn read_texture(&mut self, texture: Texture, current: Access) -> Result<Vec<u8>> {
        if current == Access::Undefined {
            return Err(RhiError::InvalidUsage(
                "cannot read a texture whose contents are undefined".to_owned(),
            ));
        }
        let entry = self.texture_entry(texture);
        // SAFETY: Reading the description of a live resource.
        let resource_desc = unsafe { entry.resource.GetDesc() };
        let footprint = self.footprint(&resource_desc, 0, 0);
        let readback = self.create_buffer(
            &BufferDesc::new(
                footprint.total,
                BufferUsage::TRANSFER_DST,
                MemoryLocation::GpuToCpu,
            ),
            "texture read-back",
        )?;
        let layout = footprint.layout;
        let result = self.immediate(|cmd| {
            if let Some(state) = convert::state(current, true) {
                cmd.set_texture_state(texture, state);
            }
            let before = cmd.texture_state(texture);
            cmd.transition_texture(texture, D3D12_RESOURCE_STATE_COPY_SOURCE);
            cmd.raw_copy_from_texture(texture, 0, readback, layout);
            cmd.transition_texture(texture, before);
        });
        let pixels = result.map(|()| {
            let mapped = self
                .buffer_entry(readback)
                .mapped
                .as_ref()
                .map(|m| m.0.cast_const());
            let mut pixels = Vec::new();
            if let Some(mapped) = mapped {
                let pitch = layout.Footprint.RowPitch as usize;
                for row in 0..footprint.rows as usize {
                    // SAFETY: The rows lie inside the read-back buffer, which
                    // is as large as the footprint, and the GPU finished.
                    let bytes = unsafe {
                        std::slice::from_raw_parts(
                            mapped.add(row * pitch),
                            footprint.row_size as usize,
                        )
                    };
                    pixels.extend_from_slice(bytes);
                }
            }
            pixels
        });
        self.buffers.remove(readback);
        pixels
    }

    fn read_buffer(
        &mut self,
        buffer: Buffer,
        offset: u64,
        size: u64,
        current: Access,
    ) -> Result<Vec<u8>> {
        if offset + size > self.buffer_entry(buffer).desc.size {
            return Err(RhiError::InvalidUsage(format!(
                "read of {size} bytes at {offset} exceeds {buffer:?}"
            )));
        }
        let readback = self.create_buffer(
            &BufferDesc::new(
                size.max(4),
                BufferUsage::TRANSFER_DST,
                MemoryLocation::GpuToCpu,
            ),
            "buffer read-back",
        )?;
        let result = self.immediate(|cmd| {
            if let Some(state) = convert::state(current, false) {
                cmd.set_buffer_state(buffer, state);
            }
            let before = cmd.buffer_state(buffer);
            cmd.transition_buffer(buffer, D3D12_RESOURCE_STATE_COPY_SOURCE);
            cmd.raw_copy_buffer(buffer, offset, readback, 0, size);
            cmd.transition_buffer(buffer, before);
        });
        let bytes = result.map(|()| {
            self.buffer_entry(readback)
                .mapped
                .as_ref()
                .map(|mapped| {
                    // SAFETY: The read-back buffer holds `size` bytes and the
                    // GPU finished writing them.
                    unsafe { std::slice::from_raw_parts(mapped.0, size as usize) }.to_vec()
                })
                .unwrap_or_default()
        });
        self.buffers.remove(readback);
        bytes
    }

    fn run_now(&mut self, record: &mut dyn FnMut(&mut dyn tessaly_rhi::CommandList)) -> Result<()> {
        self.immediate(|cmd| record(cmd))
    }

    fn begin_frame(&mut self) -> Result<Option<Frame>> {
        assert!(
            self.recording.is_none(),
            "begin_frame called while a frame is being recorded"
        );
        if self.swapchain.is_some() && (self.window_extent.0 == 0 || self.window_extent.1 == 0) {
            return Ok(None);
        }
        let n = u64::from(FRAMES_IN_FLIGHT);
        let slot = (self.frame_number % n) as usize;
        self.wait_fence(self.frames[slot].fence_value)?;
        if self.frame_number >= n {
            self.completed_frames = self.completed_frames.max(self.frame_number + 1 - n);
        }
        self.drain_debug_messages();
        self.retire_garbage();
        self.resolve_timings(slot);
        if self.swapchain_dirty {
            self.recreate_swapchain()?;
        }

        let backbuffer = self.swapchain.as_ref().map(|swapchain| {
            // SAFETY: Reading the index of the buffer to render next.
            let index = unsafe { swapchain.swapchain.GetCurrentBackBufferIndex() };
            swapchain.backbuffers[index as usize]
        });

        let FrameSlot {
            allocator, list, ..
        } = &self.frames[slot];
        // SAFETY: The fence wait above guarantees that the GPU finished the
        // previous use of this slot's allocator.
        unsafe {
            allocator.Reset().map_err(hr)?;
            list.Reset(allocator, None).map_err(hr)?;
        }
        let list = list.clone();
        self.prepare_list(&list);
        if let Some(queries) = &mut self.frames[slot].queries
            && let Some(query) = queries.regions.begin("frame")
        {
            // SAFETY: The query index is within the heap.
            unsafe { list.EndQuery(&queries.heap, D3D12_QUERY_TYPE_TIMESTAMP, query) };
        }
        self.recording = Some(slot);
        // A backbuffer starts every frame in `Access::Undefined`.
        if let Some(texture) = backbuffer
            && let Some(entry) = self.textures.get_mut(texture)
        {
            entry.state = D3D12_RESOURCE_STATE_PRESENT;
        }
        Ok(Some(Frame {
            number: self.frame_number,
            backbuffer,
        }))
    }

    fn command_list(&mut self) -> D3d12CommandList<'_> {
        let slot = self
            .recording
            .expect("command_list called outside begin_frame/end_frame");
        let list = self.frames[slot].list.clone();
        D3d12CommandList::new(self, list, Some(slot))
    }

    fn end_frame(&mut self) -> Result<()> {
        let slot = self
            .recording
            .take()
            .expect("end_frame called without begin_frame");
        let list = self.frames[slot].list.clone();
        if let Some(queries) = &mut self.frames[slot].queries {
            // Close the frame and any region left open.
            while let Some(query) = queries.regions.end() {
                // SAFETY: The query index is within the heap.
                unsafe { list.EndQuery(&queries.heap, D3D12_QUERY_TYPE_TIMESTAMP, query) };
            }
            let count = queries.regions.query_count();
            // SAFETY: The queries were written in this frame and the read-back
            // buffer holds MAX_QUERIES timestamps.
            unsafe {
                list.ResolveQueryData(
                    &queries.heap,
                    D3D12_QUERY_TYPE_TIMESTAMP,
                    0,
                    count,
                    &queries.readback,
                    0,
                );
            }
        }
        // SAFETY: The list was recorded in this frame and only uses live
        // resources of this device.
        unsafe {
            list.Close().map_err(hr)?;
            self.queue
                .ExecuteCommandLists(&[Some(list.cast::<ID3D12CommandList>().map_err(hr)?)]);
        }
        self.frames[slot].fence_value = self.signal()?;
        self.frame_number += 1;
        if let Some(swapchain) = &self.swapchain {
            // SAFETY: Presenting the buffer this frame rendered to.
            let result = unsafe { swapchain.swapchain.Present(1, DXGI_PRESENT(0)) };
            if result == DXGI_ERROR_DEVICE_REMOVED || result == DXGI_ERROR_DEVICE_RESET {
                return Err(RhiError::DeviceLost);
            }
            result.ok().map_err(hr)?;
        }
        self.drain_debug_messages();
        Ok(())
    }

    fn resize(&mut self, width: u32, height: u32) {
        if (width, height) != self.window_extent {
            self.window_extent = (width, height);
            self.swapchain_dirty = width > 0 && height > 0;
        }
    }

    fn wait_idle(&mut self) -> Result<()> {
        self.wait_for_gpu()
    }
}

impl Drop for D3d12Device {
    fn drop(&mut self) {
        if let Err(err) = self.wait_for_gpu() {
            log::error!("waiting for the GPU failed: {err}");
        }
        self.drain_debug_messages();
        self.garbage.clear();
        // SAFETY: The event was created by this device and is not used again.
        unsafe {
            let _ = CloseHandle(self.event);
        }
    }
}
