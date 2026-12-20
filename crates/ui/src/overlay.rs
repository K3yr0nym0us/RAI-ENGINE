use ash::vk;
use egui_ash_renderer::{
    DynamicRendering, Options, RenderMode, Renderer, RendererError, allocator::DefaultAllocator,
};
use rai_engine_vulkan::gpu::cmd_image_barrier;
use rai_engine_vulkan::select::is_srgb_format;
use rai_engine_vulkan::{FRAMES_IN_FLIGHT, SharedGpu};

/// Renderer type used for every egui overlay (editor, launcher, modals, 3D HUD).
pub type OverlayRenderer = Renderer<DefaultAllocator>;

/// Same options previously duplicated in editor/launcher/modal/HUD.
pub fn create_overlay_renderer(
    gpu: &SharedGpu,
    color_format: vk::Format,
) -> Result<OverlayRenderer, RendererError> {
    Renderer::with_default_allocator(
        gpu.instance(),
        gpu.physical_device(),
        gpu.device().clone(),
        RenderMode::DynamicRendering(DynamicRendering {
            color_attachment_format: color_format,
            depth_attachment_format: None,
            stencil_attachment_format: None,
        }),
        Options {
            in_flight_frames: FRAMES_IN_FLIGHT,
            enable_depth_test: false,
            enable_depth_write: false,
            srgb_framebuffer: is_srgb_format(color_format),
        },
    )
}

/// How the overlay pass treats the color image before drawing.
#[derive(Clone, Copy)]
pub enum EguiOverlayBackground {
    /// Color image is undefined: barrier UNDEFINED -> COLOR_ATTACHMENT_OPTIMAL, then CLEAR with this value.
    Clear(vk::ClearValue),
    /// A previous pass already left the image in COLOR_ATTACHMENT_OPTIMAL: no barrier, load LOAD.
    Scene,
}

#[derive(Clone, Copy)]
pub struct EguiOverlayTarget {
    pub command: vk::CommandBuffer,
    pub color_image: vk::Image,
    pub color_view: vk::ImageView,
    /// Extent/viewport passed to the egui renderer (`cmd_draw`); full swapchain extent in all four callers.
    pub extent: vk::Extent2D,
    /// Dynamic-rendering render area: full image `{0,0,extent}` for editor/launcher/modal; the viewport sub-rect for the 3D HUD.
    pub render_area: vk::Rect2D,
    pub pixels_per_point: f32,
}

/// Records the egui overlay pass into `target.command`.
/// - `EguiOverlayBackground::Clear(clear)`: barrier UNDEFINED -> COLOR_ATTACHMENT_OPTIMAL (COLOR: src TOP_OF_PIPE/empty, dst COLOR_ATTACHMENT_OUTPUT/COLOR_ATTACHMENT_WRITE), begin rendering with load CLEAR + clear value, area = target.render_area.
/// - `EguiOverlayBackground::Scene`: no leading barrier, begin rendering with load LOAD (no clear value), area = target.render_area.
/// - Always calls `renderer.cmd_draw(target.command, target.extent, target.pixels_per_point, primitives)` and ALWAYS calls `cmd_end_rendering` afterward even if `cmd_draw` returned Err (improvement over the old `?` which skipped `cmd_end_rendering`).
/// - If `present == true`: barrier COLOR_ATTACHMENT_OPTIMAL -> PRESENT_SRC_KHR (src COLOR_ATTACHMENT_OUTPUT/COLOR_ATTACHMENT_WRITE, dst BOTTOM_OF_PIPE/empty) after end rendering. If `present == false` (3D HUD), leaves the image in COLOR_ATTACHMENT_OPTIMAL for the engine's `finish_present`.
/// - Returns the `cmd_draw` result (end-rendering/barrier are still recorded on error).
///
/// # Safety
/// The caller must guarantee `device` owns all handles, `target.command` is a valid command buffer in the recording state, and the color image/view belong to the current acquired swapchain image with the layout implied by `background` (UNDEFINED/acquired for `Clear`, COLOR_ATTACHMENT_OPTIMAL for `Scene`).
pub unsafe fn record_egui_overlay(
    device: &ash::Device,
    renderer: &mut OverlayRenderer,
    target: &EguiOverlayTarget,
    background: EguiOverlayBackground,
    primitives: &[egui::ClippedPrimitive],
    present: bool,
) -> Result<(), RendererError> {
    unsafe {
        if let EguiOverlayBackground::Clear(_) = background {
            cmd_image_barrier(
                device,
                target.command,
                target.color_image,
                vk::ImageAspectFlags::COLOR,
                1,
                1,
                vk::ImageLayout::UNDEFINED,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::AccessFlags::empty(),
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
            );
        }

        let mut attachment = vk::RenderingAttachmentInfo::default()
            .image_view(target.color_view)
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .store_op(vk::AttachmentStoreOp::STORE);
        match background {
            EguiOverlayBackground::Clear(clear) => {
                attachment = attachment
                    .load_op(vk::AttachmentLoadOp::CLEAR)
                    .clear_value(clear);
            }
            EguiOverlayBackground::Scene => {
                attachment = attachment.load_op(vk::AttachmentLoadOp::LOAD);
            }
        }
        let rendering = vk::RenderingInfo::default()
            .render_area(target.render_area)
            .layer_count(1)
            .color_attachments(std::slice::from_ref(&attachment));
        device.cmd_begin_rendering(target.command, &rendering);
    }

    let draw_result = renderer.cmd_draw(
        target.command,
        target.extent,
        target.pixels_per_point,
        primitives,
    );

    unsafe {
        device.cmd_end_rendering(target.command);
        if present {
            cmd_image_barrier(
                device,
                target.command,
                target.color_image,
                vk::ImageAspectFlags::COLOR,
                1,
                1,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                vk::ImageLayout::PRESENT_SRC_KHR,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                vk::AccessFlags::empty(),
            );
        }
    }

    draw_result
}
