use ash::vk;
use rai_engine_vulkan::VulkanError;
use rai_engine_vulkan::gpu::{write_combined, write_uniform};

use crate::engine2d::mesh::Mesh;

use super::Renderer;
use super::VkMesh;
use super::support::{mesh_list_signature, vk_msg};

impl Renderer {
    /// Descriptores que no cambian por frame: atlas y textura del blit. El del blit se reescribe
    /// cuando el `resize` recrea el scene target.
    pub(super) fn write_static_descriptors(&mut self) -> Result<(), VulkanError> {
        let device = self.gpu.device();

        for (slot, set) in self.scene_sets.iter().enumerate() {
            write_uniform(device, *set, 0, &self.scene_uniforms[slot])?;
        }
        for (slot, set) in self.line_sets.iter().enumerate() {
            write_uniform(device, *set, 0, &self.line_uniforms[slot])?;
        }
        for (slot, set) in self.gizmo_sets.iter().enumerate() {
            write_uniform(device, *set, 0, &self.gizmo_uniforms[slot])?;
        }
        for (slot, set) in self.ndc_sets.iter().enumerate() {
            write_uniform(device, *set, 0, &self.ndc_uniforms[slot])?;
        }
        for (slot, set) in self.hud_scene_sets.iter().enumerate() {
            write_uniform(device, *set, 0, &self.hud_scene_uniforms[slot])?;
        }
        write_combined(
            device,
            self.atlas_set,
            0,
            self.atlas.image.view,
            self.sampler_atlas,
            vk::ImageLayout::GENERAL,
        )?;
        write_combined(
            device,
            self.hud_atlas_set,
            0,
            self.hud_atlas.image.view,
            self.sampler_hud,
            vk::ImageLayout::GENERAL,
        )?;
        self.rewrite_blit_descriptor()
    }

    fn rewrite_blit_descriptor(&self) -> Result<(), VulkanError> {
        write_combined(
            self.gpu.device(),
            self.blit_set,
            0,
            self.scene.color.view,
            self.sampler_blit,
            vk::ImageLayout::GENERAL,
        )
    }

    /// Recrea el scene target y el descriptor del blit tras un `resize`.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), VulkanError> {
        unsafe {
            self.gpu
                .device()
                .device_wait_idle()
                .map_err(|error| vk_msg("esperar a la GPU antes del resize", error))?;
        }
        let extent = vk::Extent2D { width, height };
        self.scene.resize(&self.gpu, extent)?;
        self.rewrite_blit_descriptor()
    }

    pub fn extent(&self) -> vk::Extent2D {
        self.scene.extent
    }

    /// Copia una región RGBA al atlas. La llama `TextureAtlas` en cada `pack`/`update`, así que el
    /// atlas de la ruta Ash recibe exactamente los mismos píxeles que el de wgpu.
    pub fn upload_atlas_region(
        &self,
        rgba: &[u8],
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Result<(), VulkanError> {
        self.gpu
            .upload_rgba_region(&self.atlas.image, x, y, width, height, rgba)
    }

    /// Espejo del atlas de glyphs/UI de pantalla. Mismos píxeles y coordenadas que el atlas wgpu.
    pub fn upload_hud_atlas_region(
        &self,
        rgba: &[u8],
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Result<(), VulkanError> {
        self.gpu
            .upload_rgba_region(&self.hud_atlas.image, x, y, width, height, rgba)
    }

    /// Espera a que la GPU quede ociosa antes de soltar buffers que un frame en vuelo pueda seguir
    /// leyendo: tanto las mallas de escena como el quad del HUD se sustituyen enteros y los
    /// `GpuBuffer` viejos se destruyen por `Drop` en ese mismo instante.
    ///
    /// Por qué es suficiente y la opción más pequeña: `FRAMES_IN_FLIGHT` es 2 y `begin_frame`
    /// (ventana principal y ventana extra) solo espera el fence del slot que va a reutilizar, así
    /// que al grabar el slot N el otro slot puede seguir ejecutando un command buffer con los
    /// buffers viejos enlazados. Retirarlos por fence obligaría a recordar qué slot usó cada juego
    /// de buffers; en cambio esto solo se paga cuando cambia la firma de la geometría (no por
    /// frame), y es el mismo patrón que ya usan `TextureArray::ensure_capacity` y `gizmo.rs`.
    fn wait_gpu_idle_before_replacing_buffers(&self) -> Result<(), VulkanError> {
        // `unsafe` solo por la FFI: no hay estado de Rust compartido que proteger aquí.
        unsafe { self.gpu.device().device_wait_idle() }.map_err(|error| {
            vk_msg(
                "esperar a la GPU antes de sustituir buffers de malla",
                error,
            )
        })
    }

    pub(super) fn ensure_meshes(&mut self, meshes: &[Mesh]) -> Result<(), VulkanError> {
        let signature = mesh_list_signature(meshes);
        if self.mesh_signature == Some(signature) {
            return Ok(());
        }
        self.wait_gpu_idle_before_replacing_buffers()?;
        let mut built = Vec::with_capacity(meshes.len());
        // Vértices e índices de malla son estáticos para una firma dada: se suben una vez a VRAM
        // con staging y solo los lee el pipeline (nadie hace `.write(` sobre ellos).
        for mesh in meshes {
            let vertex = self.gpu.create_buffer_with_data_device_local(
                bytemuck::cast_slice(&mesh.vertices),
                vk::BufferUsageFlags::VERTEX_BUFFER,
                "2d-mesh-vertices",
            )?;
            let index = self.gpu.create_buffer_with_data_device_local(
                bytemuck::cast_slice(&mesh.indices),
                vk::BufferUsageFlags::INDEX_BUFFER,
                "2d-mesh-indices",
            )?;
            built.push(VkMesh {
                vertex,
                index,
                index_count: mesh.index_count,
            });
        }
        self.meshes = built;
        self.mesh_signature = Some(signature);
        Ok(())
    }

    /// Sube el quad unitario que instancia el pase HUD. Solo cambia si cambia la geometría.
    pub(super) fn ensure_hud_quad(&mut self, quad: &Mesh) -> Result<(), VulkanError> {
        // Misma firma que las mallas de escena: conteos + hash del contenido.
        let signature = mesh_list_signature(std::slice::from_ref(quad));
        if self.hud_quad_signature == Some(signature) {
            return Ok(());
        }
        // El quad del HUD se reemplaza igual que las mallas: el frame hermano puede estar leyendo
        // el anterior, así que se espera a la GPU antes de destruirlo.
        self.wait_gpu_idle_before_replacing_buffers()?;
        // Quad unitario del HUD: geometría estática (misma firma ⇒ mismo contenido) y solo la
        // lee la GPU, así que también va a VRAM.
        let vertex = self.gpu.create_buffer_with_data_device_local(
            bytemuck::cast_slice(&quad.vertices),
            vk::BufferUsageFlags::VERTEX_BUFFER,
            "2d-hud-quad-vertices",
        )?;
        let index = self.gpu.create_buffer_with_data_device_local(
            bytemuck::cast_slice(&quad.indices),
            vk::BufferUsageFlags::INDEX_BUFFER,
            "2d-hud-quad-indices",
        )?;
        self.hud_quad = Some(VkMesh {
            vertex,
            index,
            index_count: quad.index_count,
        });
        self.hud_quad_signature = Some(signature);
        Ok(())
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            let device = self.gpu.device();
            for pipeline in [
                self.pipe_scene_opaque,
                self.pipe_scene_2d,
                self.pipe_blit,
                self.pipe_line,
                self.pipe_gizmo,
                self.pipe_hud,
            ] {
                device.destroy_pipeline(pipeline, None);
            }
            for layout in [
                self.layout_scene,
                self.layout_line,
                self.layout_blit,
                self.layout_hud,
            ] {
                device.destroy_pipeline_layout(layout, None);
            }
            for layout in [
                self.set_layout_scene,
                self.set_layout_atlas,
                self.set_layout_line,
                self.set_layout_blit,
            ] {
                device.destroy_descriptor_set_layout(layout, None);
            }
            device.destroy_descriptor_pool(self.pool, None);
            device.destroy_sampler(self.sampler_atlas, None);
            device.destroy_sampler(self.sampler_blit, None);
            device.destroy_sampler(self.sampler_hud, None);
            for shader in self.shaders.drain(..) {
                device.destroy_shader_module(shader, None);
            }
        }
    }
}
