//! GPU compositor: draws a list of layers (clip frames, text, stickers) with their effects into an
//! RGBA frame. The editor preview and the export both use it, so what you see is what you export.
use crate::media::Image;
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;

pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// One layer as the shader sees it. Positions and sizes are in output pixels.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Uni {
    pub xf: [f32; 4],
    pub xf2: [f32; 4],
    pub outp: [f32; 4],
    pub grade: [f32; 4],
    pub grade2: [f32; 4],
    pub mask: [f32; 4],
    pub face: [f32; 4],
    pub face2: [f32; 4],
    pub fx: [[f32; 4]; 32],
    /// Texture window x, y, w, h (w = 0: whole picture); crop and mirror.
    pub crop: [f32; 4],
    /// 3D: rotate X, rotate Y (radians), depth z (pixels), focal length (pixels; 0: flat).
    pub p3: [f32; 4],
    /// Camera: orbit X, orbit Y (radians), zoom (0: 1), roll (radians).
    pub cam: [f32; 4],
    /// Camera pan x, y and dolly (pixels); extra depth along the layer's own normal (extrusion).
    pub cam2: [f32; 4],
    /// Tint towards rgb by w (extruded sides).
    pub side: [f32; 4],
}
const STRIDE: u64 = 768; // size_of::<Uni>() = 720, rounded up to the 256-byte uniform offset alignment

#[derive(Clone)]
pub struct DrawLayer {
    pub tex: u64,
    /// Optional segmentation mask texture (red channel), threshold and softness.
    pub mask: Option<(u64, f32, f32)>,
    pub u: Uni,
}

impl DrawLayer {
    pub fn new(tex: u64) -> DrawLayer { DrawLayer { tex, mask: None, u: Uni::zeroed() } }
}

struct Slot { tex: wgpu::Texture, view: wgpu::TextureView, w: u32, h: u32, used: u64 }

pub struct Comp {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipe: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    ubuf: wgpu::Buffer,
    ucap: u64,
    slots: HashMap<u64, Slot>,
    white: Slot,
    target: Option<Slot>,
    frame: u64,
    /// Bumped whenever the output texture is recreated, so a cached bind group to it can be refreshed.
    pub generation: u64,
    #[cfg(target_os = "android")]
    zc: Option<crate::zerocopy::ZeroCopy>,
}

fn make_tex(device: &wgpu::Device, w: u32, h: u32, label: &str) -> Slot {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = tex.create_view(&Default::default());
    Slot { tex, view, w: w.max(1), h: h.max(1), used: 0 }
}

impl Comp {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Comp {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("comp"), source: wgpu::ShaderSource::Wgsl(include_str!("shaders/comp.wgsl").into()) });
        let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("comp"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true, min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<Uni>() as u64) },
                    count: None,
                },
                tex_entry(1),
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                tex_entry(3),
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
        let blend = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
        };
        let pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("comp"),
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format: FORMAT, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })] }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let white = make_tex(device, 1, 1, "white");
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &white.tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &[255; 4],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) },
            wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        );
        let ucap = STRIDE * 8;
        let ubuf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("comp layers"), size: ucap, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        Comp { device: device.clone(), queue: queue.clone(), pipe, bgl, sampler, ubuf, ucap, slots: HashMap::new(), white, target: None, frame: 0, generation: 0, #[cfg(target_os = "android")] zc: None }
    }

    pub fn max_side(&self) -> u32 { self.device.limits().max_texture_dimension_2d.min(4096) }

    /// Stores `img` under `key` (replacing what was there).
    pub fn put(&mut self, key: u64, img: &Image) {
        let max = self.max_side();
        if img.w == 0 || img.h == 0 || img.w > max || img.h > max || img.rgba.len() < (img.w * img.h * 4) as usize { return; }
        if !self.slots.get(&key).is_some_and(|s| s.w == img.w && s.h == img.h) {
            self.slots.insert(key, make_tex(&self.device, img.w, img.h, "layer"));
        }
        let s = self.slots.get_mut(&key).unwrap();
        s.used = self.frame;
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &s.tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &img.rgba[..(img.w * img.h * 4) as usize],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(img.w * 4), rows_per_image: Some(img.h) },
            wgpu::Extent3d { width: img.w, height: img.h, depth_or_array_layers: 1 },
        );
    }

    /// Lets preview video frames skip the CPU (Android, Vulkan with the needed extensions). Preview only:
    /// export keeps the CPU path.
    pub fn enable_zero_copy(&mut self) {
        #[cfg(target_os = "android")]
        {
            self.zc = crate::zerocopy::ZeroCopy::new(&self.device);
            crate::media::ZERO_COPY.store(self.zc.is_some(), std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Stores a GPU video frame under `key`. On failure zero-copy turns off for good and the slot is
    /// dropped, so the editor asks again and gets a CPU frame.
    pub fn put_hw(&mut self, key: u64, f: &crate::media::HwFrame) {
        #[cfg(target_os = "android")]
        {
            // The decoder was replaced while this frame was on its way: its buffer is gone, not broken.
            if f.img.hardware_buffer().is_err() { self.slots.remove(&key); return; }
        }
        #[cfg(target_os = "android")]
        if let Some(tex) = self.zc.as_mut().and_then(|z| z.import(f)) {
            let view = tex.create_view(&Default::default());
            self.slots.insert(key, Slot { tex, view, w: f.w.max(1), h: f.h.max(1), used: self.frame });
            return;
        }
        let _ = f;
        log::warn!("video: zero-copy frame failed, back to the CPU path");
        crate::media::ZERO_COPY.store(false, std::sync::atomic::Ordering::Relaxed);
        self.slots.remove(&key);
    }

    pub fn has(&self, key: u64) -> bool { self.slots.contains_key(&key) }
    pub fn keys(&self) -> std::collections::HashSet<u64> { self.slots.keys().copied().collect() }
    pub fn size(&self, key: u64) -> Option<(u32, u32)> { self.slots.get(&key).map(|s| (s.w, s.h)) }

    /// Drops textures not used for a while, to keep GPU memory low.
    fn evict(&mut self) {
        let now = self.frame;
        self.slots.retain(|_, s| now.saturating_sub(s.used) < 90);
    }

    /// Renders `layers` over black into a `w` x `h` frame.
    pub fn render(&mut self, w: u32, h: u32, layers: &[DrawLayer]) {
        self.frame += 1;
        if !self.target.as_ref().is_some_and(|t| t.w == w && t.h == h) {
            self.target = Some(make_tex(&self.device, w, h, "comp out"));
            self.generation += 1;
        }
        let need = STRIDE * layers.len().max(1) as u64;
        if need > self.ucap {
            self.ucap = need.next_power_of_two();
            self.ubuf = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some("comp layers"), size: self.ucap, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        }
        let mut bytes = vec![0u8; need as usize];
        for (i, l) in layers.iter().enumerate() {
            let o = i * STRIDE as usize;
            bytes[o..o + std::mem::size_of::<Uni>()].copy_from_slice(bytemuck::bytes_of(&l.u));
        }
        self.queue.write_buffer(&self.ubuf, 0, &bytes);
        let frame = self.frame;
        let mut groups = Vec::new();
        for (i, l) in layers.iter().enumerate() {
            let Some(s) = self.slots.get_mut(&l.tex) else { continue };
            s.used = frame;
            if let Some((mk, _, _)) = l.mask { if let Some(m) = self.slots.get_mut(&mk) { m.used = frame; } }
            let s = &self.slots[&l.tex];
            let mview = l.mask.and_then(|(k, _, _)| self.slots.get(&k)).map(|m| &m.view).unwrap_or(&self.white.view);
            let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &self.ubuf, offset: 0, size: wgpu::BufferSize::new(std::mem::size_of::<Uni>() as u64) }) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&s.view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(mview) },
                ],
            });
            groups.push((i, bg));
        }
        let t = self.target.as_ref().unwrap();
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("comp"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &t.view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            p.set_pipeline(&self.pipe);
            for (i, bg) in &groups {
                p.set_bind_group(0, bg, &[(*i as u64 * STRIDE) as u32]);
                p.draw(0..6, 0..1);
            }
        }
        self.queue.submit([enc.finish()]);
        if self.frame % 30 == 0 { self.evict(); }
    }

    pub fn view(&self) -> Option<&wgpu::TextureView> { self.target.as_ref().map(|t| &t.view) }

    /// Reads the last rendered frame back as RGBA8.
    pub fn read(&self) -> Option<Image> {
        let t = self.target.as_ref()?;
        let row = (t.w * 4).div_ceil(256) * 256;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * t.h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &t.tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(t.h) } },
            wgpu::Extent3d { width: t.w, height: t.h, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        let data = buf.slice(..).get_mapped_range().ok()?;
        let mut out = Vec::with_capacity((t.w * t.h * 4) as usize);
        for y in 0..t.h { out.extend_from_slice(&data[(y * row) as usize..(y * row + t.w * 4) as usize]); }
        Some(Image { w: t.w, h: t.h, rgba: out })
    }
}
