//! The render graph (see ADR 0010).
//!
//! A [`RenderGraph`] describes one frame as a list of passes and the
//! resources each pass uses. Executing it:
//!
//! 1. **culls** passes whose results nothing uses: a pass is kept when it
//!    writes an imported resource, is marked with
//!    [`PassBuilder::side_effect`], or writes a transient texture that a kept
//!    pass reads later;
//! 2. **allocates transient textures**, letting textures with the same
//!    description share memory when their lifetimes within the frame do not
//!    overlap, and reusing them across frames through [`TransientTextures`];
//! 3. **inserts barriers** between the accesses of consecutive passes, and
//!    moves imported resources to their final access at the end;
//! 4. **records** each pass, opening dynamic rendering for its attachments.
//!
//! ```no_run
//! # use tessaly_render::graph::{RenderGraph, TransientTextures};
//! # use tessaly_rhi::*;
//! # fn frame<D: Device>(device: &mut D, transients: &mut TransientTextures,
//! #     backbuffer: Texture, pipeline: Pipeline) -> Result<()> {
//! let mut graph = RenderGraph::new();
//! let target = graph.import_texture("backbuffer", backbuffer, Access::Undefined, Some(Access::Present));
//! graph
//!     .add_pass("triangle")
//!     .color(target, LoadOp::Clear([0.0, 0.0, 0.0, 1.0]), StoreOp::Store)
//!     .execute(move |cmd, _| {
//!         cmd.bind_pipeline(pipeline);
//!         cmd.draw(0..3, 0..1);
//!     });
//! graph.execute(device, transients)
//! # }
//! ```

use std::collections::{HashMap, HashSet};

use tessaly_rhi::{
    Access, Buffer, BufferBarrier, ColorAttachment, CommandList, DepthAttachment, Device, Error,
    LoadOp, RenderingDesc, Result, StoreOp, Texture, TextureBarrier, TextureDesc, TextureUsage,
};

/// A texture used in a [`RenderGraph`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextureId(u32);

/// A buffer used in a [`RenderGraph`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BufferId(u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Resource {
    Texture(TextureId),
    Buffer(BufferId),
}

#[derive(Clone, Copy, Debug)]
enum TextureSource {
    Imported {
        texture: Texture,
        initial: Access,
        final_access: Option<Access>,
    },
    Transient(TextureDesc),
}

#[derive(Clone, Debug)]
struct VirtualTexture {
    name: String,
    source: TextureSource,
}

#[derive(Clone, Debug)]
struct VirtualBuffer {
    buffer: Buffer,
    initial: Access,
    final_access: Option<Access>,
}

type ExecuteFn<'a> = Box<dyn FnOnce(&mut dyn CommandList, &PassContext) + 'a>;

/// One use of a resource by a pass.
#[derive(Clone, Copy, Debug)]
struct Use {
    resource: Resource,
    access: Access,
    /// The pass depends on the previous contents.
    reads: bool,
    /// The pass changes the contents.
    writes: bool,
}

struct PassNode<'a> {
    name: String,
    color: Vec<(TextureId, LoadOp<[f32; 4]>, StoreOp)>,
    depth: Option<(TextureId, LoadOp<f32>, StoreOp, bool)>,
    uses: Vec<Use>,
    side_effect: bool,
    execute: Option<ExecuteFn<'a>>,
}

/// A description of one frame's passes and resources.
///
/// The `'a` lifetime bounds the pass closures, so they may borrow data that
/// outlives the graph's execution.
#[derive(Default)]
pub struct RenderGraph<'a> {
    textures: Vec<VirtualTexture>,
    buffers: Vec<VirtualBuffer>,
    passes: Vec<PassNode<'a>>,
}

impl std::fmt::Debug for RenderGraph<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenderGraph")
            .field("textures", &self.textures.len())
            .field("buffers", &self.buffers.len())
            .field("passes", &self.passes.len())
            .finish_non_exhaustive()
    }
}

impl<'a> RenderGraph<'a> {
    /// Creates an empty graph.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a texture that exists outside the graph, such as the window's
    /// backbuffer or a loaded asset.
    ///
    /// `initial` is its access when the frame starts. With `final_access`,
    /// the graph moves it there at the end; otherwise it stays in the access
    /// of its last use.
    pub fn import_texture(
        &mut self,
        name: &str,
        texture: Texture,
        initial: Access,
        final_access: Option<Access>,
    ) -> TextureId {
        self.add_texture(
            name,
            TextureSource::Imported {
                texture,
                initial,
                final_access,
            },
        )
    }

    /// Adds a texture that only lives during this frame. Its contents start
    /// undefined, and the graph allocates it only if a kept pass uses it.
    pub fn create_texture(&mut self, name: &str, desc: TextureDesc) -> TextureId {
        self.add_texture(name, TextureSource::Transient(desc))
    }

    fn add_texture(&mut self, name: &str, source: TextureSource) -> TextureId {
        let id = TextureId(self.textures.len() as u32);
        self.textures.push(VirtualTexture {
            name: name.to_owned(),
            source,
        });
        id
    }

    /// Adds a buffer that exists outside the graph.
    pub fn import_buffer(
        &mut self,
        buffer: Buffer,
        initial: Access,
        final_access: Option<Access>,
    ) -> BufferId {
        let id = BufferId(self.buffers.len() as u32);
        self.buffers.push(VirtualBuffer {
            buffer,
            initial,
            final_access,
        });
        id
    }

    /// Adds a pass. Passes execute in the order they are added.
    ///
    /// Unstable: the pass API may change in a minor release (RFC 0015).
    pub fn add_pass(&mut self, name: &str) -> PassBuilder<'_, 'a> {
        self.passes.push(PassNode {
            name: name.to_owned(),
            color: Vec::new(),
            depth: None,
            uses: Vec::new(),
            side_effect: false,
            execute: None,
        });
        let index = self.passes.len() - 1;
        PassBuilder { graph: self, index }
    }

    fn is_imported(&self, resource: Resource) -> bool {
        match resource {
            Resource::Texture(id) => matches!(
                self.textures[id.0 as usize].source,
                TextureSource::Imported { .. }
            ),
            Resource::Buffer(_) => true,
        }
    }

    fn initial_access(&self, resource: Resource) -> Access {
        match resource {
            Resource::Texture(id) => match self.textures[id.0 as usize].source {
                TextureSource::Imported { initial, .. } => initial,
                TextureSource::Transient(_) => Access::Undefined,
            },
            Resource::Buffer(id) => self.buffers[id.0 as usize].initial,
        }
    }

    /// Plans culling, barriers and transient allocation without a device.
    fn plan(&self) -> Result<Plan> {
        for pass in &self.passes {
            let mut seen = HashSet::new();
            for use_ in &pass.uses {
                if !seen.insert(use_.resource) {
                    return Err(Error::InvalidUsage(format!(
                        "pass `{}` uses {:?} more than once",
                        pass.name, use_.resource
                    )));
                }
            }
        }

        // 1. Culling, walking backwards from the outputs.
        let mut needed: HashSet<Resource> = HashSet::new();
        let mut keep = vec![false; self.passes.len()];
        for (i, pass) in self.passes.iter().enumerate().rev() {
            let kept = pass.side_effect
                || pass.uses.iter().any(|u| {
                    u.writes && (self.is_imported(u.resource) || needed.contains(&u.resource))
                });
            if !kept {
                continue;
            }
            keep[i] = true;
            for u in &pass.uses {
                if u.writes && !u.reads {
                    needed.remove(&u.resource);
                }
            }
            for u in &pass.uses {
                if u.reads {
                    needed.insert(u.resource);
                }
            }
        }
        let kept: Vec<usize> = (0..self.passes.len()).filter(|&i| keep[i]).collect();

        // 2. Transient lifetimes and aliasing.
        let mut lifetimes: HashMap<TextureId, (usize, usize)> = HashMap::new();
        for (position, &i) in kept.iter().enumerate() {
            for u in &self.passes[i].uses {
                if let Resource::Texture(id) = u.resource
                    && matches!(
                        self.textures[id.0 as usize].source,
                        TextureSource::Transient(_)
                    )
                {
                    lifetimes
                        .entry(id)
                        .and_modify(|(_, last)| *last = position)
                        .or_insert((position, position));
                }
            }
        }
        let mut order: Vec<(TextureId, (usize, usize))> = lifetimes.into_iter().collect();
        order.sort_by_key(|(id, (first, _))| (*first, id.0));
        let mut slots: Vec<(TextureDesc, usize)> = Vec::new();
        let mut slot_of = vec![None; self.textures.len()];
        for (id, (first, last)) in order {
            let TextureSource::Transient(desc) = self.textures[id.0 as usize].source else {
                continue;
            };
            let reuse = slots
                .iter()
                .position(|(slot_desc, slot_last)| *slot_desc == desc && *slot_last < first);
            let slot = match reuse {
                Some(slot) => {
                    slots[slot].1 = last;
                    slot
                }
                None => {
                    slots.push((desc, last));
                    slots.len() - 1
                }
            };
            slot_of[id.0 as usize] = Some(slot);
        }

        // 3. Barriers.
        let mut state: HashMap<Resource, Access> = HashMap::new();
        let mut planned = Vec::with_capacity(kept.len());
        for &i in &kept {
            let mut barriers = Vec::new();
            for u in &self.passes[i].uses {
                let before = *state
                    .get(&u.resource)
                    .unwrap_or(&self.initial_access(u.resource));
                if u.access.needs_barrier_after(before) {
                    barriers.push((u.resource, before, u.access));
                }
                state.insert(u.resource, u.access);
            }
            planned.push(PlannedPass { index: i, barriers });
        }
        let mut final_barriers = Vec::new();
        for (index, texture) in self.textures.iter().enumerate() {
            if let TextureSource::Imported {
                initial,
                final_access: Some(final_access),
                ..
            } = texture.source
            {
                let resource = Resource::Texture(TextureId(index as u32));
                let current = *state.get(&resource).unwrap_or(&initial);
                if current != final_access {
                    final_barriers.push((resource, current, final_access));
                }
            }
        }
        for (index, buffer) in self.buffers.iter().enumerate() {
            if let Some(final_access) = buffer.final_access {
                let resource = Resource::Buffer(BufferId(index as u32));
                let current = *state.get(&resource).unwrap_or(&buffer.initial);
                if current != final_access {
                    final_barriers.push((resource, current, final_access));
                }
            }
        }

        Ok(Plan {
            passes: planned,
            final_barriers,
            slots: slots.into_iter().map(|(desc, _)| desc).collect(),
            slot_of,
        })
    }

    /// Records the graph into the device's current frame.
    ///
    /// Must be called between [`Device::begin_frame`] and
    /// [`Device::end_frame`].
    pub fn execute<D: Device>(
        mut self,
        device: &mut D,
        transients: &mut TransientTextures,
    ) -> Result<()> {
        tessaly_core::profile_scope!("render graph");
        let plan = self.plan()?;

        let physical = transients.acquire_frame(device, &plan.slots)?;
        let mut resolved = Vec::with_capacity(self.textures.len());
        for (index, texture) in self.textures.iter().enumerate() {
            resolved.push(match texture.source {
                TextureSource::Imported { texture, .. } => Some(texture),
                TextureSource::Transient(_) => plan.slot_of[index].map(|slot| physical[slot]),
            });
        }
        let mut indices = Vec::with_capacity(resolved.len());
        for texture in &resolved {
            let index = texture.and_then(|texture| {
                device
                    .texture_desc(texture)
                    .filter(|desc| desc.usage.contains(TextureUsage::SAMPLED))
                    .map(|_| device.texture_index(texture))
            });
            indices.push(index);
        }
        let context = PassContext {
            names: self.textures.iter().map(|t| t.name.clone()).collect(),
            textures: resolved,
            texture_indices: indices,
            buffers: self.buffers.iter().map(|b| b.buffer).collect(),
        };

        let mut cmd = device.command_list();
        let cmd: &mut dyn CommandList = &mut cmd;
        for planned in &plan.passes {
            let pass = &mut self.passes[planned.index];
            tessaly_core::profile_scope!(&pass.name);
            cmd.begin_debug_label(&pass.name);
            record_barriers(cmd, &context, &planned.barriers);

            let rendering = !pass.color.is_empty() || pass.depth.is_some();
            if rendering {
                let color: Vec<ColorAttachment> = pass
                    .color
                    .iter()
                    .map(|&(id, load, store)| {
                        ColorAttachment::new(context.texture(id), load, store)
                    })
                    .collect();
                let depth = pass.depth.map(|(id, load, store, _)| {
                    DepthAttachment::new(context.texture(id), load, store)
                });
                cmd.begin_rendering(&RenderingDesc::new(&color, depth));
            }
            if let Some(execute) = pass.execute.take() {
                execute(cmd, &context);
            }
            if rendering {
                cmd.end_rendering();
            }
            cmd.end_debug_label();
        }
        record_barriers(cmd, &context, &plan.final_barriers);
        Ok(())
    }
}

fn record_barriers(
    cmd: &mut dyn CommandList,
    context: &PassContext,
    barriers: &[(Resource, Access, Access)],
) {
    let mut textures = Vec::new();
    let mut buffers = Vec::new();
    for &(resource, before, after) in barriers {
        match resource {
            Resource::Texture(id) => textures.push(TextureBarrier {
                texture: context.texture(id),
                before,
                after,
            }),
            Resource::Buffer(id) => buffers.push(BufferBarrier {
                buffer: context.buffer(id),
                before,
                after,
            }),
        }
    }
    cmd.barriers(&textures, &buffers);
}

struct PlannedPass {
    index: usize,
    barriers: Vec<(Resource, Access, Access)>,
}

struct Plan {
    passes: Vec<PlannedPass>,
    final_barriers: Vec<(Resource, Access, Access)>,
    /// Physical transient textures needed this frame.
    slots: Vec<TextureDesc>,
    /// Physical slot of each virtual texture, for kept transients.
    slot_of: Vec<Option<usize>>,
}

/// Declares the resources of one pass. Created by [`RenderGraph::add_pass`].
///
/// Unstable: the pass API may change in a minor release (RFC 0015).
pub struct PassBuilder<'g, 'a> {
    graph: &'g mut RenderGraph<'a>,
    index: usize,
}

impl std::fmt::Debug for PassBuilder<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PassBuilder")
            .field("pass", &self.index)
            .finish_non_exhaustive()
    }
}

#[allow(
    clippy::return_self_not_must_use,
    reason = "each call records into the graph at once, so dropping the builder is fine"
)]
impl<'a> PassBuilder<'_, 'a> {
    fn pass(&mut self) -> &mut PassNode<'a> {
        &mut self.graph.passes[self.index]
    }

    fn add_use(&mut self, resource: Resource, access: Access, reads: bool, writes: bool) {
        self.pass().uses.push(Use {
            resource,
            access,
            reads,
            writes,
        });
    }

    /// Renders to `texture` as the next color attachment.
    pub fn color(mut self, texture: TextureId, load: LoadOp<[f32; 4]>, store: StoreOp) -> Self {
        let reads = load == LoadOp::Load;
        self.add_use(
            Resource::Texture(texture),
            Access::ColorAttachment,
            reads,
            true,
        );
        self.pass().color.push((texture, load, store));
        self
    }

    /// Tests against and writes `texture` as the depth attachment.
    pub fn depth(mut self, texture: TextureId, load: LoadOp<f32>, store: StoreOp) -> Self {
        let reads = load == LoadOp::Load;
        self.add_use(
            Resource::Texture(texture),
            Access::DepthAttachment,
            reads,
            true,
        );
        self.pass().depth = Some((texture, load, store, false));
        self
    }

    /// Tests against `texture` as a read-only depth attachment.
    pub fn depth_read(mut self, texture: TextureId) -> Self {
        self.add_use(Resource::Texture(texture), Access::DepthRead, true, false);
        self.pass().depth = Some((texture, LoadOp::Load, StoreOp::Store, true));
        self
    }

    /// Samples `texture` in shaders.
    pub fn read_texture(mut self, texture: TextureId) -> Self {
        self.add_use(Resource::Texture(texture), Access::ShaderRead, true, false);
        self
    }

    /// Uses `texture` with any other access, such as a storage image
    /// ([`Access::ShaderWrite`]) or a copy.
    pub fn texture_access(mut self, texture: TextureId, access: Access) -> Self {
        let writes = access.is_write();
        // A write that is not a full overwrite keeps the previous contents.
        self.add_use(Resource::Texture(texture), access, true, writes);
        self
    }

    /// Uses `buffer` with `access`.
    pub fn buffer_access(mut self, buffer: BufferId, access: Access) -> Self {
        let writes = access.is_write();
        self.add_use(Resource::Buffer(buffer), access, true, writes);
        self
    }

    /// Keeps the pass even if nothing in the graph uses its results, for
    /// example a readback or a GPU timer.
    pub fn side_effect(mut self) -> Self {
        self.pass().side_effect = true;
        self
    }

    /// Sets the function that records the pass. Inside a rendering pass, the
    /// attachments are already bound and the viewport covers them.
    pub fn execute(mut self, f: impl FnOnce(&mut dyn CommandList, &PassContext) + 'a) {
        self.pass().execute = Some(Box::new(f));
    }
}

/// Resolves graph resources while a pass is recorded.
///
/// Unstable: the pass API may change in a minor release (RFC 0015).
pub struct PassContext {
    names: Vec<String>,
    textures: Vec<Option<Texture>>,
    texture_indices: Vec<Option<u32>>,
    buffers: Vec<Buffer>,
}

impl std::fmt::Debug for PassContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PassContext")
            .field("names", &self.names)
            .finish_non_exhaustive()
    }
}

impl PassContext {
    /// The texture behind `id`.
    ///
    /// # Panics
    ///
    /// If `id` is a transient texture that no kept pass uses.
    pub fn texture(&self, id: TextureId) -> Texture {
        self.textures[id.0 as usize].unwrap_or_else(|| {
            panic!(
                "texture `{}` is not used by any pass that runs",
                self.names[id.0 as usize]
            )
        })
    }

    /// The bindless index of `id`, which must have
    /// [`TextureUsage::SAMPLED`].
    pub fn texture_index(&self, id: TextureId) -> u32 {
        self.texture_indices[id.0 as usize].unwrap_or_else(|| {
            panic!(
                "texture `{}` is not sampled or not used",
                self.names[id.0 as usize]
            )
        })
    }

    /// The buffer behind `id`.
    pub fn buffer(&self, id: BufferId) -> Buffer {
        self.buffers[id.0 as usize]
    }
}

/// Transient textures kept across frames, so that a graph does not create
/// and destroy its textures every frame.
///
/// A texture unused for [`TransientTextures::KEEP_FRAMES`] frames is
/// destroyed.
#[derive(Default)]
pub struct TransientTextures {
    entries: Vec<TransientEntry>,
    frame: u64,
}

impl std::fmt::Debug for TransientTextures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TransientTextures")
            .field("textures", &self.entries.len())
            .field("frame", &self.frame)
            .finish_non_exhaustive()
    }
}

struct TransientEntry {
    desc: TextureDesc,
    texture: Texture,
    last_used: u64,
}

impl TransientTextures {
    /// Frames a texture may stay unused before it is destroyed.
    pub const KEEP_FRAMES: u64 = 3;

    /// Creates an empty pool.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of textures in the pool.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the pool is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn acquire_frame<D: Device>(
        &mut self,
        device: &mut D,
        slots: &[TextureDesc],
    ) -> Result<Vec<Texture>> {
        self.frame += 1;
        let frame = self.frame;
        let mut taken = vec![false; self.entries.len()];
        let mut textures = Vec::with_capacity(slots.len());
        for desc in slots {
            let found = self
                .entries
                .iter()
                .enumerate()
                .position(|(i, entry)| !taken[i] && entry.desc == *desc);
            let texture = match found {
                Some(i) => {
                    taken[i] = true;
                    self.entries[i].last_used = frame;
                    self.entries[i].texture
                }
                None => {
                    let texture = device.create_texture(desc, "transient")?;
                    self.entries.push(TransientEntry {
                        desc: *desc,
                        texture,
                        last_used: frame,
                    });
                    taken.push(true);
                    texture
                }
            };
            textures.push(texture);
        }
        self.entries.retain(|entry| {
            let keep = frame - entry.last_used <= Self::KEEP_FRAMES;
            if !keep {
                device.destroy_texture(entry.texture);
            }
            keep
        });
        Ok(textures)
    }

    /// Destroys every texture in the pool.
    pub fn clear<D: Device>(&mut self, device: &mut D) {
        for entry in self.entries.drain(..) {
            device.destroy_texture(entry.texture);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tessaly_rhi::{Format, Handle};

    fn color_desc() -> TextureDesc {
        TextureDesc::new_2d(
            64,
            64,
            Format::Rgba8Unorm,
            TextureUsage::COLOR_ATTACHMENT | TextureUsage::SAMPLED,
        )
    }

    fn tex(id: TextureId) -> Resource {
        Resource::Texture(id)
    }

    const CLEAR: LoadOp<[f32; 4]> = LoadOp::Clear([0.0; 4]);

    #[test]
    fn unused_passes_are_culled() {
        let mut graph = RenderGraph::new();
        let back = graph.import_texture(
            "back",
            Handle::from_raw(0, 0),
            Access::Undefined,
            Some(Access::Present),
        );
        let unused = graph.create_texture("unused", color_desc());
        graph
            .add_pass("dead")
            .color(unused, CLEAR, StoreOp::Store)
            .execute(|_, _| {});
        graph
            .add_pass("main")
            .color(back, CLEAR, StoreOp::Store)
            .execute(|_, _| {});
        let plan = graph.plan().unwrap();
        let kept: Vec<_> = plan.passes.iter().map(|p| p.index).collect();
        assert_eq!(kept, vec![1]);
        assert!(plan.slots.is_empty(), "the culled texture is not allocated");
        assert_eq!(
            plan.final_barriers,
            vec![(tex(back), Access::ColorAttachment, Access::Present)]
        );
    }

    #[test]
    fn producers_of_read_textures_are_kept_with_barriers() {
        let mut graph = RenderGraph::new();
        let back = graph.import_texture(
            "back",
            Handle::from_raw(0, 0),
            Access::Undefined,
            Some(Access::Present),
        );
        let scene = graph.create_texture("scene", color_desc());
        graph
            .add_pass("scene")
            .color(scene, CLEAR, StoreOp::Store)
            .execute(|_, _| {});
        graph
            .add_pass("post")
            .read_texture(scene)
            .color(back, LoadOp::DontCare, StoreOp::Store)
            .execute(|_, _| {});
        let plan = graph.plan().unwrap();
        assert_eq!(plan.passes.len(), 2);
        assert_eq!(
            plan.passes[0].barriers,
            vec![(tex(scene), Access::Undefined, Access::ColorAttachment)]
        );
        assert_eq!(
            plan.passes[1].barriers,
            vec![
                (tex(scene), Access::ColorAttachment, Access::ShaderRead),
                (tex(back), Access::Undefined, Access::ColorAttachment),
            ]
        );
    }

    #[test]
    fn transients_alias_when_lifetimes_do_not_overlap() {
        let mut graph = RenderGraph::new();
        let back = graph.import_texture("back", Handle::from_raw(0, 0), Access::Undefined, None);
        let a = graph.create_texture("a", color_desc());
        let b = graph.create_texture("b", color_desc());
        let c = graph.create_texture("c", color_desc());
        graph.add_pass("write a").color(a, CLEAR, StoreOp::Store);
        graph
            .add_pass("a to b")
            .read_texture(a)
            .color(b, CLEAR, StoreOp::Store);
        graph
            .add_pass("b to c")
            .read_texture(b)
            .color(c, CLEAR, StoreOp::Store);
        graph
            .add_pass("c to back")
            .read_texture(c)
            .color(back, CLEAR, StoreOp::Store);
        let plan = graph.plan().unwrap();
        assert_eq!(plan.passes.len(), 4);
        // `a` dies before `c` is born, so they share one texture; `b`
        // overlaps both and gets its own.
        assert_eq!(plan.slots.len(), 2);
        assert_eq!(plan.slot_of[a.0 as usize], plan.slot_of[c.0 as usize]);
        assert_ne!(plan.slot_of[a.0 as usize], plan.slot_of[b.0 as usize]);
    }

    #[test]
    fn repeated_reads_need_no_barrier_but_writes_do() {
        let mut graph = RenderGraph::new();
        let back = graph.import_texture("back", Handle::from_raw(0, 0), Access::Undefined, None);
        let shadow =
            graph.import_texture("shadow", Handle::from_raw(1, 0), Access::ShaderRead, None);
        graph
            .add_pass("first")
            .read_texture(shadow)
            .color(back, CLEAR, StoreOp::Store);
        graph
            .add_pass("second")
            .read_texture(shadow)
            .color(back, LoadOp::Load, StoreOp::Store);
        let plan = graph.plan().unwrap();
        assert_eq!(
            plan.passes[0].barriers,
            vec![(tex(back), Access::Undefined, Access::ColorAttachment)]
        );
        assert_eq!(
            plan.passes[1].barriers,
            vec![(tex(back), Access::ColorAttachment, Access::ColorAttachment)],
            "the shadow map stays readable; the attachment needs write ordering"
        );
    }

    #[test]
    fn a_clear_hides_earlier_writes() {
        let mut graph = RenderGraph::new();
        let back = graph.import_texture("back", Handle::from_raw(0, 0), Access::Undefined, None);
        let scratch = graph.create_texture("scratch", color_desc());
        graph
            .add_pass("overwritten")
            .color(scratch, CLEAR, StoreOp::Store);
        graph
            .add_pass("clears again")
            .color(scratch, CLEAR, StoreOp::Store);
        graph
            .add_pass("reads")
            .read_texture(scratch)
            .color(back, CLEAR, StoreOp::Store);
        let kept: Vec<_> = graph
            .plan()
            .unwrap()
            .passes
            .iter()
            .map(|p| p.index)
            .collect();
        assert_eq!(kept, vec![1, 2]);
    }

    #[test]
    fn side_effects_and_buffers() {
        let mut graph = RenderGraph::new();
        let readback = graph.import_buffer(Handle::from_raw(0, 0), Access::Undefined, None);
        let tex = graph.import_texture("t", Handle::from_raw(0, 0), Access::ShaderRead, None);
        graph
            .add_pass("copy")
            .texture_access(tex, Access::TransferSrc)
            .buffer_access(readback, Access::TransferDst)
            .side_effect();
        let plan = graph.plan().unwrap();
        assert_eq!(plan.passes.len(), 1);
        assert_eq!(plan.passes[0].barriers.len(), 2);
    }

    #[test]
    fn using_a_resource_twice_in_one_pass_is_an_error() {
        let mut graph = RenderGraph::new();
        let t = graph.create_texture("t", color_desc());
        graph
            .add_pass("bad")
            .read_texture(t)
            .color(t, CLEAR, StoreOp::Store)
            .side_effect();
        assert!(matches!(graph.plan(), Err(Error::InvalidUsage(_))));
    }
}
