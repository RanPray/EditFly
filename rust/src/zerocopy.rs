//! Zero-copy video preview on Android (Vulkan only).
//!
//! The decoder renders into an `AImageReader` of GPU-only buffers (AHardwareBuffer). Each frame is
//! imported into Vulkan with `VK_ANDROID_external_memory_android_hardware_buffer`, sampled through a
//! YCbCr conversion (the phone's own colour conversion, whatever vendor format the decoder uses) and
//! drawn into a fresh RGBA image that is handed to wgpu with `create_texture_from_hal`. No pixel
//! ever goes through the CPU.
//!
//! The work runs on a second Vulkan queue of wgpu's queue family, so it never races the export
//! thread, which submits on wgpu's queue. Anything missing (GL backend, no extension, a single queue,
//! a failed import) leaves the CPU path in charge: see `media::ZERO_COPY`.
use ash::vk;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use wgpu::hal::api::Vulkan;

/// Set when the device was opened with the extensions and second queue this module needs.
static DEVICE_READY: AtomicBool = AtomicBool::new(false);
static PRIO: [f32; 2] = [1.0, 1.0];
const FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;

/// A decoded frame still in GPU memory, shown at `w` x `h`: `crop` (l, t, r, b) of the buffer, rotated by `rot`.
pub struct HwFrame { pub img: ndk::media::image_reader::Image, pub w: u32, pub h: u32, pub crop: (i32, i32, i32, i32), pub rot: i32 }
// SAFETY: an AImage may be used and deleted from any thread; we only move it between threads.
unsafe impl Send for HwFrame {}


/// Opens the wgpu device with zero-copy support, or None to let the caller open it normally.
pub fn open(adapter: &wgpu::Adapter, desc: &wgpu::DeviceDescriptor<'_>) -> Option<(wgpu::Device, wgpu::Queue)> {
    DEVICE_READY.store(false, Ordering::Relaxed);
    let ahb = ash::android::external_memory_android_hardware_buffer::NAME;
    let foreign = ash::ext::queue_family_foreign::NAME;
    let open = {
        let hal = unsafe { adapter.as_hal::<Vulkan>() }?;
        let shared = hal.shared_instance();
        let (inst, pd) = (shared.raw_instance(), hal.raw_physical_device());
        if shared.instance_api_version() < vk::API_VERSION_1_1 { return None; }
        let props = unsafe { inst.get_physical_device_properties(pd) };
        if props.api_version < vk::API_VERSION_1_1 { return None; }
        let exts = unsafe { inst.enumerate_device_extension_properties(pd) }.ok()?;
        let has = |n: &std::ffi::CStr| exts.iter().any(|e| e.extension_name_as_c_str().ok() == Some(n));
        if !has(ahb) || !has(foreign) { return None; }
        // wgpu uses family 0; we need a second queue in it.
        let fams = unsafe { inst.get_physical_device_queue_family_properties(pd) };
        if fams.first().is_none_or(|f| f.queue_count < 2 || !f.queue_flags.contains(vk::QueueFlags::GRAPHICS)) { return None; }
        let mut yf = vk::PhysicalDeviceSamplerYcbcrConversionFeatures::default();
        let mut f2 = vk::PhysicalDeviceFeatures2::default().push_next(&mut yf);
        unsafe { inst.get_physical_device_features2(pd, &mut f2) };
        if yf.sampler_ycbcr_conversion != vk::TRUE { return None; }
        let mut want = vk::PhysicalDeviceSamplerYcbcrConversionFeatures::default().sampler_ycbcr_conversion(true);
        let want = &mut want;
        let cb: Box<wgpu::hal::vulkan::CreateDeviceCallback<'_>> = Box::new(move |a| {
            a.extensions.push(ahb);
            a.extensions.push(foreign);
            if let Some(q) = a.queue_create_infos.first_mut() { *q = vk::DeviceQueueCreateInfo::default().queue_family_index(0).queue_priorities(&PRIO); }
            *a.create_info = std::mem::take(a.create_info).push_next(want);
        });
        unsafe { hal.open_with_callback(desc.required_features, &desc.required_limits, &desc.memory_hints, Some(cb)) }.ok()?
    };
    let (d, q) = unsafe { adapter.create_device_from_hal(open, desc) }.ok()?;
    DEVICE_READY.store(true, Ordering::Relaxed);
    log::info!("video: zero-copy preview on");
    Some((d, q))
}

struct Pipe { conv: vk::SamplerYcbcrConversion, sampler: vk::Sampler, dsl: vk::DescriptorSetLayout, layout: vk::PipelineLayout, pipe: vk::Pipeline }

/// Imports decoder frames into wgpu textures. Lives on the UI thread with the preview compositor.
pub struct ZeroCopy {
    device: wgpu::Device,
    d: ash::Device,
    ahb: ash::android::external_memory_android_hardware_buffer::Device,
    mem: vk::PhysicalDeviceMemoryProperties,
    queue: vk::Queue,
    qfi: u32,
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    fence: vk::Fence,
    dpool: vk::DescriptorPool,
    pass: vk::RenderPass,
    vs: vk::ShaderModule,
    fs: vk::ShaderModule,
    pipes: HashMap<(i32, u64, i32, i32), Pipe>,
}

fn spv(b: &[u8]) -> Vec<u32> { ash::util::read_spv(&mut std::io::Cursor::new(b)).unwrap_or_default() }

impl ZeroCopy {
    pub fn new(device: &wgpu::Device) -> Option<ZeroCopy> {
        if !DEVICE_READY.load(Ordering::Relaxed) { return None; }
        let hal = unsafe { device.as_hal::<Vulkan>() }?;
        let (d, qfi) = (hal.raw_device().clone(), hal.queue_family_index());
        let inst = hal.shared_instance().raw_instance();
        let ahb = ash::android::external_memory_android_hardware_buffer::Device::new(inst, &d);
        let mem = unsafe { inst.get_physical_device_memory_properties(hal.raw_physical_device()) };
        unsafe {
            let queue = d.get_device_queue(qfi, 1);
            let pool = d.create_command_pool(&vk::CommandPoolCreateInfo::default().queue_family_index(qfi).flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER), None).ok()?;
            let cmd = d.allocate_command_buffers(&vk::CommandBufferAllocateInfo::default().command_pool(pool).level(vk::CommandBufferLevel::PRIMARY).command_buffer_count(1)).ok()?[0];
            let fence = d.create_fence(&vk::FenceCreateInfo::default(), None).ok()?;
            let sizes = [vk::DescriptorPoolSize { ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER, descriptor_count: 1 }];
            let dpool = d.create_descriptor_pool(&vk::DescriptorPoolCreateInfo::default().max_sets(1).pool_sizes(&sizes), None).ok()?;
            let att = [vk::AttachmentDescription::default().format(FORMAT).samples(vk::SampleCountFlags::TYPE_1)
                .load_op(vk::AttachmentLoadOp::DONT_CARE).store_op(vk::AttachmentStoreOp::STORE)
                .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE).stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
                .initial_layout(vk::ImageLayout::UNDEFINED).final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
            let refs = [vk::AttachmentReference { attachment: 0, layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL }];
            let sub = [vk::SubpassDescription::default().pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS).color_attachments(&refs)];
            let dep = [vk::SubpassDependency::default().src_subpass(0).dst_subpass(vk::SUBPASS_EXTERNAL)
                .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT).src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                .dst_stage_mask(vk::PipelineStageFlags::FRAGMENT_SHADER).dst_access_mask(vk::AccessFlags::SHADER_READ)];
            let pass = d.create_render_pass(&vk::RenderPassCreateInfo::default().attachments(&att).subpasses(&sub).dependencies(&dep), None).ok()?;
            let (vw, fw) = (spv(include_bytes!("../assets/shaders/zc_vs.spv")), spv(include_bytes!("../assets/shaders/zc_fs.spv")));
            let vs = d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&vw), None).ok()?;
            let fs = d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&fw), None).ok()?;
            drop(hal);
            Some(ZeroCopy { device: device.clone(), d, ahb, mem, queue, qfi, pool, cmd, fence, dpool, pass, vs, fs, pipes: HashMap::new() })
        }
    }

    fn mem_type(&self, bits: u32, want: vk::MemoryPropertyFlags) -> Option<u32> {
        (0..self.mem.memory_type_count).find(|&i| bits & (1 << i) != 0 && self.mem.memory_types[i as usize].property_flags.contains(want))
    }

    /// The conversion, sampler and pipeline for one decoder buffer format (made once per format).
    unsafe fn pipe(&mut self, f: &vk::AndroidHardwareBufferFormatPropertiesANDROID<'_>) -> Option<&Pipe> {
        let key = (f.format.as_raw(), f.external_format, f.suggested_ycbcr_model.as_raw(), f.suggested_ycbcr_range.as_raw());
        if !self.pipes.contains_key(&key) {
            let d = &self.d;
            let linear = f.format_features.contains(vk::FormatFeatureFlags::SAMPLED_IMAGE_YCBCR_CONVERSION_LINEAR_FILTER);
            let filt = if linear { vk::Filter::LINEAR } else { vk::Filter::NEAREST };
            let mut exf = vk::ExternalFormatANDROID::default().external_format(f.external_format);
            let mut ci = vk::SamplerYcbcrConversionCreateInfo::default().format(f.format)
                .ycbcr_model(f.suggested_ycbcr_model).ycbcr_range(f.suggested_ycbcr_range)
                .components(f.sampler_ycbcr_conversion_components)
                .x_chroma_offset(f.suggested_x_chroma_offset).y_chroma_offset(f.suggested_y_chroma_offset)
                .chroma_filter(filt);
            if f.format == vk::Format::UNDEFINED { ci = ci.push_next(&mut exf); }
            let conv = d.create_sampler_ycbcr_conversion(&ci, None).ok()?;
            let mut cinfo = vk::SamplerYcbcrConversionInfo::default().conversion(conv);
            let sampler = d.create_sampler(&vk::SamplerCreateInfo::default().mag_filter(filt).min_filter(filt)
                .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
                .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE).address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE).address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .push_next(&mut cinfo), None).ok()?;
            let imm = [sampler];
            let b = [vk::DescriptorSetLayoutBinding::default().binding(0).descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1).stage_flags(vk::ShaderStageFlags::FRAGMENT).immutable_samplers(&imm)];
            let dsl = d.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&b), None).ok()?;
            let pc = [vk::PushConstantRange { stage_flags: vk::ShaderStageFlags::VERTEX, offset: 0, size: 32 }];
            let sets = [dsl];
            let layout = d.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&sets).push_constant_ranges(&pc), None).ok()?;
            let st = [
                vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::VERTEX).module(self.vs).name(c"main"),
                vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::FRAGMENT).module(self.fs).name(c"main"),
            ];
            let vi = vk::PipelineVertexInputStateCreateInfo::default();
            let ia = vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
            let vp = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
            let rs = vk::PipelineRasterizationStateCreateInfo::default().polygon_mode(vk::PolygonMode::FILL).cull_mode(vk::CullModeFlags::NONE).line_width(1.0);
            let ms = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1);
            let ba = [vk::PipelineColorBlendAttachmentState::default().color_write_mask(vk::ColorComponentFlags::RGBA)];
            let cb = vk::PipelineColorBlendStateCreateInfo::default().attachments(&ba);
            let dyns = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
            let ds = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dyns);
            let gp = [vk::GraphicsPipelineCreateInfo::default().stages(&st).vertex_input_state(&vi).input_assembly_state(&ia)
                .viewport_state(&vp).rasterization_state(&rs).multisample_state(&ms).color_blend_state(&cb).dynamic_state(&ds)
                .layout(layout).render_pass(self.pass).subpass(0)];
            let pipe = d.create_graphics_pipelines(vk::PipelineCache::null(), &gp, None).ok()?[0];
            self.pipes.insert(key, Pipe { conv, sampler, dsl, layout, pipe });
        }
        self.pipes.get(&key)
    }

    /// Converts `f` into a new RGBA texture of `f.w` x `f.h`, or None (the caller then falls back to the CPU).
    pub fn import(&mut self, f: &HwFrame) -> Option<wgpu::Texture> {
        let buf = f.img.hardware_buffer().ok()?;
        let ptr = buf.as_ptr() as *mut vk::AHardwareBuffer;
        let hd = buf.describe();
        let (w, h) = (f.w.max(1), f.h.max(1));
        unsafe {
            let mut fp = vk::AndroidHardwareBufferFormatPropertiesANDROID::default();
            let mut props = vk::AndroidHardwareBufferPropertiesANDROID::default().push_next(&mut fp);
            self.ahb.get_android_hardware_buffer_properties(ptr, &mut props).ok()?;
            let (alloc, bits) = (props.allocation_size, props.memory_type_bits);
            if bits == 0 { return None; }
            let fmt = fp.format;
            let fp_copy = vk::AndroidHardwareBufferFormatPropertiesANDROID { p_next: std::ptr::null_mut(), ..fp };
            let p = self.pipe(&fp_copy)?;
            let (conv, layout, pipe, dsl) = (p.conv, p.layout, p.pipe, p.dsl);
            let d = self.d.clone();
            // Objects made below, destroyed on every exit except the output image and its memory.
            let mut junk = Junk { d: Some(d.clone()), ..Default::default() };

            // Source: the decoder's buffer as a sampled image.
            let mut em = vk::ExternalMemoryImageCreateInfo::default().handle_types(vk::ExternalMemoryHandleTypeFlags::ANDROID_HARDWARE_BUFFER_ANDROID);
            let mut exf = vk::ExternalFormatANDROID::default().external_format(fp.external_format);
            let mut ici = vk::ImageCreateInfo::default().image_type(vk::ImageType::TYPE_2D).format(fmt)
                .extent(vk::Extent3D { width: hd.width, height: hd.height, depth: 1 }).mip_levels(1).array_layers(1)
                .samples(vk::SampleCountFlags::TYPE_1).tiling(vk::ImageTiling::OPTIMAL).usage(vk::ImageUsageFlags::SAMPLED)
                .sharing_mode(vk::SharingMode::EXCLUSIVE).initial_layout(vk::ImageLayout::UNDEFINED).push_next(&mut em);
            if fmt == vk::Format::UNDEFINED { ici = ici.push_next(&mut exf); }
            junk.src = d.create_image(&ici, None).ok()?;
            let mut imp = vk::ImportAndroidHardwareBufferInfoANDROID::default().buffer(ptr);
            let mut ded = vk::MemoryDedicatedAllocateInfo::default().image(junk.src);
            let mai = vk::MemoryAllocateInfo::default().allocation_size(alloc).memory_type_index(bits.trailing_zeros()).push_next(&mut imp).push_next(&mut ded);
            junk.smem = d.allocate_memory(&mai, None).ok()?;
            d.bind_image_memory(junk.src, junk.smem, 0).ok()?;
            let mut ci = vk::SamplerYcbcrConversionInfo::default().conversion(conv);
            let range = vk::ImageSubresourceRange { aspect_mask: vk::ImageAspectFlags::COLOR, base_mip_level: 0, level_count: 1, base_array_layer: 0, layer_count: 1 };
            junk.sview = d.create_image_view(&vk::ImageViewCreateInfo::default().image(junk.src).view_type(vk::ImageViewType::TYPE_2D)
                .format(fmt).subresource_range(range).push_next(&mut ci), None).ok()?;

            // Output: an RGBA image wgpu will own.
            let usage = vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_SRC | vk::ImageUsageFlags::TRANSFER_DST;
            junk.dst = d.create_image(&vk::ImageCreateInfo::default().image_type(vk::ImageType::TYPE_2D).format(FORMAT)
                .extent(vk::Extent3D { width: w, height: h, depth: 1 }).mip_levels(1).array_layers(1)
                .samples(vk::SampleCountFlags::TYPE_1).tiling(vk::ImageTiling::OPTIMAL).usage(usage)
                .sharing_mode(vk::SharingMode::EXCLUSIVE).initial_layout(vk::ImageLayout::UNDEFINED), None).ok()?;
            let req = d.get_image_memory_requirements(junk.dst);
            let ti = self.mem_type(req.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL).or_else(|| self.mem_type(req.memory_type_bits, vk::MemoryPropertyFlags::empty()))?;
            junk.dmem = d.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(ti), None).ok()?;
            d.bind_image_memory(junk.dst, junk.dmem, 0).ok()?;
            junk.dview = d.create_image_view(&vk::ImageViewCreateInfo::default().image(junk.dst).view_type(vk::ImageViewType::TYPE_2D).format(FORMAT).subresource_range(range), None).ok()?;
            let atts = [junk.dview];
            junk.fb = d.create_framebuffer(&vk::FramebufferCreateInfo::default().render_pass(self.pass).attachments(&atts).width(w).height(h).layers(1), None).ok()?;

            d.reset_descriptor_pool(self.dpool, vk::DescriptorPoolResetFlags::empty()).ok()?;
            let sl = [dsl];
            let set = d.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(self.dpool).set_layouts(&sl)).ok()?[0];
            let ii = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: junk.sview, image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL }];
            d.update_descriptor_sets(&[vk::WriteDescriptorSet::default().dst_set(set).dst_binding(0).descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER).image_info(&ii)], &[]);

            let c = self.cmd;
            d.reset_command_buffer(c, vk::CommandBufferResetFlags::empty()).ok()?;
            d.begin_command_buffer(c, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT)).ok()?;
            // Take the buffer over from the decoder (a foreign queue).
            let acquire = vk::ImageMemoryBarrier::default().image(junk.src).subresource_range(range)
                .old_layout(vk::ImageLayout::UNDEFINED).new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_FOREIGN_EXT).dst_queue_family_index(self.qfi)
                .dst_access_mask(vk::AccessFlags::SHADER_READ);
            d.cmd_pipeline_barrier(c, vk::PipelineStageFlags::TOP_OF_PIPE, vk::PipelineStageFlags::FRAGMENT_SHADER, vk::DependencyFlags::empty(), &[], &[], &[acquire]);
            let area = vk::Rect2D { offset: vk::Offset2D::default(), extent: vk::Extent2D { width: w, height: h } };
            d.cmd_begin_render_pass(c, &vk::RenderPassBeginInfo::default().render_pass(self.pass).framebuffer(junk.fb).render_area(area), vk::SubpassContents::INLINE);
            d.cmd_bind_pipeline(c, vk::PipelineBindPoint::GRAPHICS, pipe);
            d.cmd_set_viewport(c, 0, &[vk::Viewport { x: 0.0, y: 0.0, width: w as f32, height: h as f32, min_depth: 0.0, max_depth: 1.0 }]);
            d.cmd_set_scissor(c, 0, &[area]);
            d.cmd_bind_descriptor_sets(c, vk::PipelineBindPoint::GRAPHICS, layout, 0, &[set], &[]);
            let u = crate::media::uv_map(hd.width, hd.height, f.crop, f.rot);
            let pc: [f32; 8] = [u[0], u[1], u[2], u[3], u[4], u[5], 0.0, 0.0];
            let bytes: Vec<u8> = pc.iter().flat_map(|v| v.to_le_bytes()).collect();
            d.cmd_push_constants(c, layout, vk::ShaderStageFlags::VERTEX, 0, &bytes);
            d.cmd_draw(c, 3, 1, 0, 0);
            d.cmd_end_render_pass(c);
            d.end_command_buffer(c).ok()?;
            let cbs = [c];
            d.queue_submit(self.queue, &[vk::SubmitInfo::default().command_buffers(&cbs)], self.fence).ok()?;
            let done = d.wait_for_fences(&[self.fence], true, 500_000_000);
            let _ = d.reset_fences(&[self.fence]);
            if done.is_err() {
                // The GPU still holds these objects: leak them rather than destroy them in use.
                std::mem::forget(junk);
                return None;
            }

            // Hand the output to wgpu; it frees the image once the GPU is done with it.
            let (dst, dmem) = (std::mem::take(&mut junk.dst), std::mem::take(&mut junk.dmem));
            drop(junk);
            let wdesc = wgpu::TextureDescriptor {
                label: Some("video frame"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: crate::comp::FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            };
            let hdesc = wgpu::hal::TextureDescriptor {
                label: Some("video frame"),
                size: wdesc.size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: crate::comp::FORMAT,
                usage: wgpu::TextureUses::COLOR_TARGET | wgpu::TextureUses::RESOURCE | wgpu::TextureUses::COPY_SRC | wgpu::TextureUses::COPY_DST,
                memory_flags: wgpu::hal::MemoryFlags::empty(),
                view_formats: Vec::new(),
                texture_binding_view_dimension: None,
            };
            let dd = d.clone();
            let free: wgpu::hal::DropCallback = Box::new(move || { dd.destroy_image(dst, None); dd.free_memory(dmem, None); });
            let hal = self.device.as_hal::<Vulkan>()?;
            let ht = hal.texture_from_raw(dst, &hdesc, Some(free), wgpu::hal::vulkan::TextureMemory::External);
            drop(hal);
            Some(self.device.create_texture_from_hal::<Vulkan>(ht, &wdesc, wgpu::TextureUses::RESOURCE, true))
        }
    }
}

/// Per-frame Vulkan objects, destroyed when dropped (null handles are skipped).
#[derive(Default)]
struct Junk { d: Option<ash::Device>, src: vk::Image, smem: vk::DeviceMemory, sview: vk::ImageView, dst: vk::Image, dmem: vk::DeviceMemory, dview: vk::ImageView, fb: vk::Framebuffer }

impl Drop for Junk {
    fn drop(&mut self) {
        let Some(d) = &self.d else { return };
        unsafe {
            if self.fb != vk::Framebuffer::null() { d.destroy_framebuffer(self.fb, None); }
            if self.dview != vk::ImageView::null() { d.destroy_image_view(self.dview, None); }
            if self.dst != vk::Image::null() { d.destroy_image(self.dst, None); }
            if self.dmem != vk::DeviceMemory::null() { d.free_memory(self.dmem, None); }
            if self.sview != vk::ImageView::null() { d.destroy_image_view(self.sview, None); }
            if self.src != vk::Image::null() { d.destroy_image(self.src, None); }
            if self.smem != vk::DeviceMemory::null() { d.free_memory(self.smem, None); }
        }
    }
}

impl Drop for ZeroCopy {
    fn drop(&mut self) {
        let d = &self.d;
        unsafe {
            let _ = d.queue_wait_idle(self.queue);
            for p in self.pipes.values() {
                d.destroy_pipeline(p.pipe, None);
                d.destroy_pipeline_layout(p.layout, None);
                d.destroy_descriptor_set_layout(p.dsl, None);
                d.destroy_sampler(p.sampler, None);
                d.destroy_sampler_ycbcr_conversion(p.conv, None);
            }
            d.destroy_shader_module(self.vs, None);
            d.destroy_shader_module(self.fs, None);
            d.destroy_render_pass(self.pass, None);
            d.destroy_descriptor_pool(self.dpool, None);
            d.destroy_fence(self.fence, None);
            d.destroy_command_pool(self.pool, None);
        }
    }
}
