use super::frame::create_frames;
use super::frame_driver::FrameDriver;
use super::swapchain::create_swapchain;
use super::*;

/// Validación: la elección explícita (`options.validation`, leída una vez de la
/// preferencia persistida al arrancar el proceso) manda. `None` solo conserva el
/// perfil de build como red de seguridad (debug activa; release no). Sin variables
/// de entorno: lo heredado del proceso padre no puede pisar el check.
pub(super) fn validation_requested(forced: Option<bool>) -> bool {
    forced.unwrap_or(cfg!(debug_assertions))
}

/// Modo serializado para diagnosticar contenido de targets compartidos.
/// Desactivado por defecto; actívalo con `RAI_VK_SYNC_FRAMES=1` cuando un agente
/// o depuración necesite eliminar el solapamiento CPU-GPU.
pub(super) fn serialise_frames() -> bool {
    std::env::var("RAI_VK_SYNC_FRAMES")
        .map(|value| !value.is_empty() && value != "0")
        .unwrap_or(false)
}

/// Aviso de *best practices* que se ignora a propósito.
///
/// El forward 3D compila `forward.frag` con las 5 salidas del G-buffer, pero los
/// tiers sin SSR/RT/TAA desactivan esos adjuntos (`GbufferMask`). La spec dice
/// que esas escrituras se descartan; el validador solo avisa de que son
/// «unused» en cada draw. No es un VUID ni un fallo real.
const SHADER_OUTPUT_NOT_CONSUMED: &str = "Undefined-Value-ShaderOutputNotConsumed-DynamicRendering";

fn is_ignored_validation_message(message_id_name: &str) -> bool {
    message_id_name == SHADER_OUTPUT_NOT_CONSUMED
}

/// FFI: callback de `VK_EXT_debug_utils`. Solo lee `p_message` (C string del validation layer).
unsafe extern "system" fn vk_debug_callback(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    _types: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    _user: *mut std::ffi::c_void,
) -> vk::Bool32 {
    if data.is_null() {
        return vk::FALSE;
    }
    if is_ignored_validation_message(&unsafe { cstr_lossy((*data).p_message_id_name) }) {
        return vk::FALSE;
    }
    if severity.intersects(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR) {
        VALIDATION_ERRORS.fetch_add(1, Ordering::Relaxed);
    } else if severity.intersects(vk::DebugUtilsMessageSeverityFlagsEXT::WARNING) {
        VALIDATION_WARNINGS.fetch_add(1, Ordering::Relaxed);
    }
    // La especificación garantiza `p_message` válido durante la llamada.
    let message = unsafe { std::ffi::CStr::from_ptr((*data).p_message) };
    let message = message.to_string_lossy();
    let message = message.replace('\n', " | ");
    // stderr además del sink egui: así la validación activada deja VUID en la
    // terminal del proceso (launcher/CI) y no solo en la consola inferior del editor.
    eprintln!("[vulkan-validación] {message}");
    if severity.intersects(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR) {
        log::error!("[vulkan-validación] {message}");
    } else {
        log::warn!("[vulkan-validación] {message}");
    }
    vk::FALSE
}

pub(super) fn feature_query() -> (
    vk::PhysicalDeviceAccelerationStructureFeaturesKHR<'static>,
    vk::PhysicalDeviceRayTracingPipelineFeaturesKHR<'static>,
    vk::PhysicalDeviceVulkan11Features<'static>,
    vk::PhysicalDeviceVulkan12Features<'static>,
    vk::PhysicalDeviceVulkan13Features<'static>,
) {
    (
        vk::PhysicalDeviceAccelerationStructureFeaturesKHR::default(),
        vk::PhysicalDeviceRayTracingPipelineFeaturesKHR::default(),
        vk::PhysicalDeviceVulkan11Features::default(),
        vk::PhysicalDeviceVulkan12Features::default(),
        vk::PhysicalDeviceVulkan13Features::default(),
    )
}

pub(super) fn extension_name_list(props: &[vk::ExtensionProperties]) -> Vec<String> {
    props
        .iter()
        .map(|prop| cstr_lossy(prop.extension_name.as_ptr()))
        .collect()
}

pub(super) fn cstr_lossy(ptr: *const std::ffi::c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}

pub(super) unsafe fn pick_physical_device(
    instance: &ash::Instance,
    surface_loader: &ash::khr::surface::Instance,
    surface: vk::SurfaceKHR,
) -> Result<vk::PhysicalDevice, VulkanError> {
    let devices = instance
        .enumerate_physical_devices()
        .map_err(|error| vk_error("enumerar adaptadores Vulkan", error))?;
    let mut best: Option<(u32, vk::PhysicalDevice)> = None;
    for device in devices {
        let props = instance.get_physical_device_properties(device);
        if vk::api_version_major(props.api_version) < 1
            || (vk::api_version_major(props.api_version) == 1
                && vk::api_version_minor(props.api_version) < 3)
        {
            continue;
        }
        let extensions = instance
            .enumerate_device_extension_properties(device)
            .map_err(|error| vk_error("enumerar extensiones de un adaptador", error))?;
        let names = extension_name_list(&extensions);
        if !names.iter().any(|name| name == "VK_KHR_swapchain") {
            continue;
        }
        if pick_queue_family(instance, surface_loader, device, surface).is_err() {
            continue;
        }
        let score = match props.device_type {
            vk::PhysicalDeviceType::DISCRETE_GPU => 3,
            vk::PhysicalDeviceType::INTEGRATED_GPU => 2,
            vk::PhysicalDeviceType::VIRTUAL_GPU => 1,
            _ => 0,
        };
        if best
            .map(|(best_score, _)| score > best_score)
            .unwrap_or(true)
        {
            best = Some((score, device));
        }
    }
    best.map(|(_, device)| device).ok_or_else(|| {
        VulkanError::new(
            "No hay un adaptador Vulkan 1.3 con swapchain. Actualiza los controladores de la GPU."
                .to_string(),
        )
    })
}

pub(super) unsafe fn pick_queue_family(
    instance: &ash::Instance,
    surface_loader: &ash::khr::surface::Instance,
    physical: vk::PhysicalDevice,
    surface: vk::SurfaceKHR,
) -> Result<u32, VulkanError> {
    let families = instance.get_physical_device_queue_family_properties(physical);
    for (index, family) in families.iter().enumerate() {
        let graphics = family.queue_flags.contains(vk::QueueFlags::GRAPHICS);
        let present = surface_loader
            .get_physical_device_surface_support(physical, index as u32, surface)
            .unwrap_or(false);
        if graphics && present {
            return Ok(index as u32);
        }
    }
    Err(VulkanError::new(
        "Ninguna familia de colas puede dibujar y presentar en la ventana.".to_string(),
    ))
}

impl SharedGpu {
    pub fn new(window: &Window, options: &VulkanOptions) -> Result<Self, VulkanError> {
        let gpu = Self::create(window, options)?;
        // Comprueba el allocator antes de registrar el device como listo.
        let smoke = gpu.create_buffer(
            256,
            vk::BufferUsageFlags::TRANSFER_SRC,
            MemoryLocation::CpuToGpu,
            "smoke",
        )?;
        drop(smoke);
        log::info!(
            "[vulkan] contexto Ash listo. RT: {}",
            if !options.ray_tracing {
                "no solicitado"
            } else if gpu.hw_rt() {
                if gpu.is_software_adapter() {
                    "API disponible en adaptador software"
                } else {
                    "disponible por hardware"
                }
            } else {
                "no disponible (BVH por software)"
            }
        );
        Ok(gpu)
    }

    pub(super) fn create(window: &Window, options: &VulkanOptions) -> Result<Self, VulkanError> {
        // FFI: cargar el loader de Vulkan y crear instance/device. El Drop de GpuInner los destruye.
        unsafe { Self::create_unchecked(window, options) }
    }

    pub(super) unsafe fn create_unchecked(
        window: &Window,
        options: &VulkanOptions,
    ) -> Result<Self, VulkanError> {
        let entry = ash::Entry::load().map_err(|error| {
            VulkanError::new(format!(
                "No se pudo cargar el loader de Vulkan (biblioteca nativa) ({error}). Instala los controladores de la GPU o el Vulkan Runtime."
            ))
        })?;

        let display = window
            .display_handle()
            .map_err(|error| VulkanError::new(format!("Ventana sin display handle: {error}")))?
            .as_raw();
        let window_handle = window
            .window_handle()
            .map_err(|error| VulkanError::new(format!("Ventana sin window handle: {error}")))?
            .as_raw();
        // `enumerate_required_extensions` devuelve un slice estático: se copia para poder
        // añadir `VK_EXT_debug_utils` cuando la validación está activa.
        let mut instance_exts: Vec<*const std::ffi::c_char> =
            ash_window::enumerate_required_extensions(display)
                .map_err(|error| {
                    VulkanError::new(format!(
                        "No se pudieron enumerar las extensiones de superficie: {error:?}"
                    ))
                })?
                .to_vec();

        // Capa de validación opcional (check persistido, aplicado al crear la instancia).
        // Es la única forma fiable de saber si un parpadeo viene de un uso incorrecto
        // de la API (layouts, descriptores, sync) y no de la lógica de render.
        let mut enabled_layers: Vec<*const std::ffi::c_char> = Vec::new();
        let mut validation = false;
        if validation_requested(options.validation) {
            let layers = entry
                .enumerate_instance_layer_properties()
                .unwrap_or_default();
            let exts = entry
                .enumerate_instance_extension_properties(None)
                .unwrap_or_default();
            let has_layer = layers
                .iter()
                .any(|layer| cstr_lossy(layer.layer_name.as_ptr()) == VALIDATION_LAYER_NAME);
            let has_ext = extension_name_list(&exts)
                .iter()
                .any(|name| name == "VK_EXT_debug_utils");
            if has_layer && has_ext {
                enabled_layers.push(VALIDATION_LAYER.as_ptr());
                instance_exts.push(vk::EXT_DEBUG_UTILS_NAME.as_ptr());
                validation = true;
                log::warn!("[vulkan-validación] capa de validación ACTIVADA (deslento el render)");
            } else {
                let falta = if !has_layer {
                    "la capa VK_LAYER_KHRONOS_validation (instala el Vulkan SDK)"
                } else {
                    "VK_EXT_debug_utils"
                };
                log::warn!("[vulkan-validación] pedida en el check pero falta {falta}");
            }
        }

        let app = vk::ApplicationInfo::default()
            .application_name(c"rai_engine")
            .engine_name(c"rai-engine")
            .api_version(vk::API_VERSION_1_3);
        let mut instance_info = vk::InstanceCreateInfo::default()
            .application_info(&app)
            .enabled_extension_names(&instance_exts);
        if validation {
            instance_info = instance_info.enabled_layer_names(&enabled_layers);
        }
        let instance = entry
            .create_instance(&instance_info, None)
            .map_err(|error| vk_error("crear la instancia Vulkan", error))?;

        // El messenger debe crearse tras la instancia; se destruye en `Drop`.
        let (debug_utils, messenger) = if validation {
            let loader = ash::ext::debug_utils::Instance::new(&entry, &instance);
            let info = vk::DebugUtilsMessengerCreateInfoEXT::default()
                .message_severity(
                    vk::DebugUtilsMessageSeverityFlagsEXT::ERROR
                        | vk::DebugUtilsMessageSeverityFlagsEXT::WARNING,
                )
                .message_type(
                    vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                        | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                        | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
                )
                .pfn_user_callback(Some(vk_debug_callback));
            let messenger = loader
                .create_debug_utils_messenger(&info, None)
                .map_err(|error| vk_error("crear el messenger de validación", error))?;
            (Some(loader), Some(messenger))
        } else {
            (None, None)
        };

        let surface = ash_window::create_surface(&entry, &instance, display, window_handle, None)
            .map_err(|error| vk_error("crear la superficie", error))?;
        let surface_loader = ash::khr::surface::Instance::new(&entry, &instance);

        let physical = pick_physical_device(&instance, &surface_loader, surface)?;
        let props = instance.get_physical_device_properties(physical);
        let name = cstr_lossy(props.device_name.as_ptr());
        let software_adapter = props.device_type == vk::PhysicalDeviceType::CPU;
        log::info!(
            "[vulkan] adaptador: {name} ({:?}, Vulkan {}.{})",
            props.device_type,
            vk::api_version_major(props.api_version),
            vk::api_version_minor(props.api_version)
        );
        if software_adapter {
            log::warn!(
                "[vulkan] adaptador de software: el render se ejecuta en la CPU. \
                 En WSL2/WSLg, CUDA/nvidia-smi no implican aceleración Vulkan; \
                 comprueba `vulkaninfo --summary` o usa Linux nativo con un ICD de GPU."
            );
        }

        let extensions = instance
            .enumerate_device_extension_properties(physical)
            .map_err(|error| vk_error("enumerar extensiones del adaptador", error))?;
        let available = extension_name_list(&extensions);
        let missing = missing_extensions(RT_DEVICE_EXTENSIONS, &available);
        // Sin `ray_tracing` no se pregunta ni se avisa: el 2D no usa trazado y un aviso suyo
        // sería ruido ("se usará el BVH por software" sin que nadie lo haya pedido).
        let mut hw_rt = options.ray_tracing && hw_rt_supported(&available);
        if options.ray_tracing && !missing.is_empty() {
            for ext in &missing {
                log::warn!(
                    "[vulkan] extensión de ray tracing ausente: {ext}. Se usará el BVH por software."
                );
            }
        }

        let queue_family = pick_queue_family(&instance, &surface_loader, physical, surface)?;

        let (mut queried_as, mut queried_rt, mut queried_11, mut queried_12, mut queried_13) =
            feature_query();
        let mut feature_header = vk::PhysicalDeviceFeatures2::default()
            .push_next(&mut queried_13)
            .push_next(&mut queried_12)
            .push_next(&mut queried_11)
            .push_next(&mut queried_as)
            .push_next(&mut queried_rt);
        instance.get_physical_device_features2(physical, &mut feature_header);
        // MultiView es obligatorio en Vulkan 1.1; el motor ya exige 1.3, así que en la
        // práctica siempre está disponible. Se consulta para degradar con seguridad.
        let multiview = queried_11.multiview != vk::FALSE;

        if queried_13.dynamic_rendering == vk::FALSE || queried_13.synchronization2 == vk::FALSE {
            return Err(VulkanError::new(
                "El adaptador no expone Vulkan 1.3 (dynamic rendering / synchronization2).",
            ));
        }
        // --- Preflight de capacidades (requisito: reportar antes de crear renderer) ---
        let props = instance.get_physical_device_properties(physical);
        let device_name = cstr_lossy(props.device_name.as_ptr());
        let core_features = instance.get_physical_device_features(physical);
        let mut required_missing: Vec<String> = Vec::new();
        let mut optional_missing: Vec<String> = Vec::new();

        let req = |ok: bool, name: &str, required_missing: &mut Vec<String>| {
            if !ok {
                required_missing.push(name.to_string());
            }
        };
        let opt = |ok: bool, name: &str, optional_missing: &mut Vec<String>| {
            if !ok {
                optional_missing.push(name.to_string());
            }
        };

        req(
            queried_13.dynamic_rendering != vk::FALSE,
            "Vulkan 1.3 dynamicRendering",
            &mut required_missing,
        );
        req(
            queried_13.synchronization2 != vk::FALSE,
            "Vulkan 1.3 synchronization2",
            &mut required_missing,
        );
        req(
            core_features.sampler_anisotropy != vk::FALSE,
            "samplerAnisotropy",
            &mut required_missing,
        );
        req(
            core_features.shader_sampled_image_array_dynamic_indexing != vk::FALSE,
            "shaderSampledImageArrayDynamicIndexing",
            &mut required_missing,
        );
        let fill_mode_non_solid = core_features.fill_mode_non_solid != vk::FALSE;
        let fragment_stores_and_atomics = core_features.fragment_stores_and_atomics != vk::FALSE;
        // Not used by the 3D runtime (no LINE polygon pipelines, no fragment
        // image stores/atomics). Keep required on desktop; optional on Android
        // where some mobile GPUs lack them.
        if cfg!(target_os = "android") {
            opt(
                fill_mode_non_solid,
                "fillModeNonSolid (unused by game runtime)",
                &mut optional_missing,
            );
            opt(
                fragment_stores_and_atomics,
                "fragmentStoresAndAtomics (unused by game runtime)",
                &mut optional_missing,
            );
        } else {
            req(
                fill_mode_non_solid,
                "fillModeNonSolid",
                &mut required_missing,
            );
            req(
                fragment_stores_and_atomics,
                "fragmentStoresAndAtomics",
                &mut required_missing,
            );
        }
        req(
            queried_12.descriptor_indexing != vk::FALSE,
            "descriptorIndexing",
            &mut required_missing,
        );
        req(
            queried_12.runtime_descriptor_array != vk::FALSE,
            "runtimeDescriptorArray",
            &mut required_missing,
        );
        req(
            queried_12.shader_sampled_image_array_non_uniform_indexing != vk::FALSE,
            "shaderSampledImageArrayNonUniformIndexing",
            &mut required_missing,
        );
        req(
            queried_12.shader_storage_buffer_array_non_uniform_indexing != vk::FALSE,
            "shaderStorageBufferArrayNonUniformIndexing",
            &mut required_missing,
        );
        req(
            queried_12.descriptor_binding_partially_bound != vk::FALSE,
            "descriptorBindingPartiallyBound",
            &mut required_missing,
        );
        req(
            queried_12.scalar_block_layout != vk::FALSE,
            "scalarBlockLayout",
            &mut required_missing,
        );
        opt(
            core_features.independent_blend != vk::FALSE,
            "independentBlend (WBOIT partículas)",
            &mut optional_missing,
        );
        opt(
            queried_13.shader_demote_to_helper_invocation != vk::FALSE,
            "shaderDemoteToHelperInvocation",
            &mut optional_missing,
        );
        opt(
            core_features.shader_int64 != vk::FALSE,
            "shaderInt64 (RT hardware)",
            &mut optional_missing,
        );
        opt(
            core_features.image_cube_array != vk::FALSE,
            "imageCubeArray (reflection probes array)",
            &mut optional_missing,
        );
        opt(
            queried_12.buffer_device_address != vk::FALSE,
            "bufferDeviceAddress (RT hardware)",
            &mut optional_missing,
        );

        // Formatos de texturas: BC para desktop, ASTC para Android.
        let bc7 =
            instance.get_physical_device_format_properties(physical, vk::Format::BC7_UNORM_BLOCK);
        let bc5 =
            instance.get_physical_device_format_properties(physical, vk::Format::BC5_UNORM_BLOCK);
        let astc = instance
            .get_physical_device_format_properties(physical, vk::Format::ASTC_6X6_SRGB_BLOCK);
        let bc_ok = bc7
            .optimal_tiling_features
            .contains(vk::FormatFeatureFlags::SAMPLED_IMAGE)
            && bc5
                .optimal_tiling_features
                .contains(vk::FormatFeatureFlags::SAMPLED_IMAGE);
        let astc_ok = astc
            .optimal_tiling_features
            .contains(vk::FormatFeatureFlags::SAMPLED_IMAGE);
        if cfg!(target_os = "android") {
            req(
                astc_ok,
                "ASTC_6x6 sampled (texturas Android)",
                &mut required_missing,
            );
            if !bc_ok {
                optional_missing.push("BC7/BC5 sampled (solo desktop)".to_string());
            }
        } else {
            opt(astc_ok, "ASTC_6x6 sampled (Android)", &mut optional_missing);
            if !bc_ok {
                optional_missing.push("BC7/BC5 sampled".to_string());
            }
        }

        log::info!("[vulkan] GPU: {device_name}");
        log::info!(
            "[vulkan] Requisitos renderer: dynamicRendering+sync2, descriptorIndexing/runtime arrays/nonUniform/partiallyBound, scalarBlockLayout, samplerAnisotropy, shaderSampledImageArrayDynamicIndexing, swapchain; texturas BC7/BC5 (desktop) o ASTC 6x6 (Android). En desktop también fillModeNonSolid+fragmentStoresAndAtomics; en Android son opcionales (sin uso en runtime)."
        );
        log::info!(
            "[vulkan] Opcionales (degradan): independentBlend(WBOIT), shaderDemoteToHelperInvocation, imageCubeArray, RT(hardware: bufferDeviceAddress+accelerationStructure+rayTracingPipeline+shaderInt64)."
        );
        if !optional_missing.is_empty() {
            log::warn!(
                "[vulkan] Opcionales no disponibles: {}",
                optional_missing.join(", ")
            );
        }
        if !required_missing.is_empty() {
            let msg = format!(
                "GPU no compatible con el renderer 3D ({device_name}). Faltan requisitos: {}. Opcionales ausentes: {}.",
                required_missing.join(", "),
                if optional_missing.is_empty() {
                    "ninguno".to_string()
                } else {
                    optional_missing.join(", ")
                }
            );
            log::error!("[vulkan] {msg}");
            return Err(VulkanError::new(msg));
        }

        // RT es opcional: en móvil/desktop sin soporte degradamos a BVH por software
        // en vez de abortar la inicialización (el 3D lo pide por defecto).
        if options.ray_tracing && queried_12.buffer_device_address == vk::FALSE {
            log::warn!(
                "[vulkan] el adaptador no expone buffer device address: se usará el BVH por software."
            );
            hw_rt = false;
        }
        if hw_rt
            && (queried_as.acceleration_structure == vk::FALSE
                || queried_rt.ray_tracing_pipeline == vk::FALSE)
        {
            log::warn!(
                "[vulkan] las extensiones RT están presentes pero las features no. Se usará el BVH por software."
            );
            hw_rt = false;
        }
        let buffer_device_address =
            options.ray_tracing && queried_12.buffer_device_address != vk::FALSE && hw_rt;

        let mut enabled_as = vk::PhysicalDeviceAccelerationStructureFeaturesKHR::default()
            .acceleration_structure(true);
        let mut enabled_rt =
            vk::PhysicalDeviceRayTracingPipelineFeaturesKHR::default().ray_tracing_pipeline(true);
        let mut enabled_11 = vk::PhysicalDeviceVulkan11Features::default().multiview(multiview);
        let mut enabled_12 = vk::PhysicalDeviceVulkan12Features::default()
            // Solo se activa si RT queda efectivamente habilitado y el adaptador lo soporta.
            .buffer_device_address(buffer_device_address)
            .descriptor_indexing(true)
            .runtime_descriptor_array(true)
            .shader_sampled_image_array_non_uniform_indexing(true)
            .shader_storage_buffer_array_non_uniform_indexing(true)
            .descriptor_binding_partially_bound(true)
            .scalar_block_layout(true);
        let mut enabled_13 = vk::PhysicalDeviceVulkan13Features::default()
            .dynamic_rendering(true)
            .synchronization2(true);
        // `DemoteToHelperInvocation` la emiten los `discard` del forward al apuntar a SPIR-V 1.6;
        // sin la feature, crear el módulo SPIR-V es inválido (lo reportaba la validación).
        if queried_13.shader_demote_to_helper_invocation != vk::FALSE {
            enabled_13 = enabled_13.shader_demote_to_helper_invocation(true);
        } else {
            log::warn!(
                "[vulkan] el adaptador no expone shaderDemoteToHelperInvocation: los recortes del forward usarán discard clásico."
            );
        }

        // `shaderInt64` vive en VkPhysicalDeviceFeatures (no en Vulkan12Features) y la declaran
        // los shaders de RT que usan `uint64_t` como puntero de geometría.
        let core_features = instance.get_physical_device_features(physical);
        if core_features.shader_int64 == vk::FALSE && hw_rt {
            log::warn!(
                "[vulkan] el adaptador no expone shaderInt64: se usará el BVH por software."
            );
            hw_rt = false;
        }
        // `independentBlend` lo necesita el acumulador WBOIT de partículas (F3/F6): accum y
        // revealage usan blending distinto por adjunto en el mismo pipeline. Core desde 1.0,
        // presente en todo adaptador de escritorio; si faltara, la creación del pipeline
        // fallaría con la validación pidiendo adjuntos idénticos.
        let independent_blend = core_features.independent_blend == vk::TRUE;
        if !independent_blend {
            log::warn!(
                "[vulkan] el adaptador no expone independentBlend: el pase WBOIT de partículas no podrá crearse."
            );
        }
        let image_cube_array = if options.image_cube_array {
            if core_features.image_cube_array == vk::TRUE {
                vk::TRUE
            } else {
                log::warn!(
                    "[vulkan] el adaptador no expone imageCubeArray: se desactiva (reflejos por probes limitados)."
                );
                vk::FALSE
            }
        } else {
            vk::FALSE
        };
        let base_features = vk::PhysicalDeviceFeatures {
            sampler_anisotropy: core_features.sampler_anisotropy,
            shader_sampled_image_array_dynamic_indexing: core_features
                .shader_sampled_image_array_dynamic_indexing,
            fill_mode_non_solid: core_features.fill_mode_non_solid,
            fragment_stores_and_atomics: core_features.fragment_stores_and_atomics,
            shader_int64: core_features.shader_int64,
            independent_blend: if independent_blend {
                vk::TRUE
            } else {
                vk::FALSE
            },
            // Las probes del 3D usan un 	exture_cube_array (6 caras por ranura) y el forward lo
            // muestrea con samplerCubeArray: se pide cuando el adaptador lo soporta.
            image_cube_array,
            ..vk::PhysicalDeviceFeatures::default()
        };

        let queue_priorities = [1.0_f32];
        let queue_info = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family)
            .queue_priorities(&queue_priorities)];

        let mut device_exts = vec![ash::khr::swapchain::NAME.as_ptr()];
        if hw_rt {
            device_exts.push(ash::khr::acceleration_structure::NAME.as_ptr());
            device_exts.push(ash::khr::ray_tracing_pipeline::NAME.as_ptr());
            device_exts.push(ash::khr::deferred_host_operations::NAME.as_ptr());
        }

        let mut device_info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queue_info)
            .enabled_extension_names(&device_exts)
            .enabled_features(&base_features)
            .push_next(&mut enabled_13)
            .push_next(&mut enabled_12)
            .push_next(&mut enabled_11);
        if hw_rt {
            device_info = device_info
                .push_next(&mut enabled_as)
                .push_next(&mut enabled_rt);
        }
        let device = instance
            .create_device(physical, &device_info, None)
            .map_err(|error| vk_error("crear el device Vulkan", error))?;
        let queue = device.get_device_queue(queue_family, 0);

        let allocator = Allocator::new(&AllocatorCreateDesc {
            instance: instance.clone(),
            device: device.clone(),
            physical_device: physical,
            debug_settings: Default::default(),
            buffer_device_address,
            allocation_sizes: Default::default(),
        })
        .map_err(|error| {
            VulkanError::new(format!(
                "No se pudo crear el allocator de memoria GPU: {error}"
            ))
        })?;

        let size = window.inner_size();
        let swapchain_loader = ash::khr::swapchain::Device::new(&instance, &device);
        let swapchain = create_swapchain(
            &device,
            &surface_loader,
            &swapchain_loader,
            physical,
            surface,
            size.width.max(1),
            size.height.max(1),
            false,
            vk::SwapchainKHR::null(),
        )?;

        let command_pool = device
            .create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .queue_family_index(queue_family)
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                None,
            )
            .map_err(|error| vk_error("crear el command pool", error))?;
        let frames = create_frames(&device, command_pool)?;
        let one_shot_pool = device
            .create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .queue_family_index(queue_family)
                    .flags(
                        vk::CommandPoolCreateFlags::TRANSIENT
                            | vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER,
                    ),
                None,
            )
            .map_err(|error| vk_error("crear el command pool de un solo uso", error))?;

        // Fence y command buffer únicos para los submits síncronos: se reinician en cada
        // `one_shot` en vez de crearlos y destruirlos por cada upload.
        let one_shot_fence = unsafe {
            device
                .create_fence(&vk::FenceCreateInfo::default(), None)
                .map_err(|error| vk_error("crear el fence de un solo uso", error))?
        };
        let one_shot_command = unsafe {
            device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(one_shot_pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )
        }
        .map_err(|error| {
            unsafe { device.destroy_fence(one_shot_fence, None) };
            vk_error("reservar el command buffer de un solo uso", error)
        })?[0];

        let (accel, rt_pipeline, rt_props) = if hw_rt {
            let accel = ash::khr::acceleration_structure::Device::new(&instance, &device);
            let rt_pipeline = ash::khr::ray_tracing_pipeline::Device::new(&instance, &device);
            let mut rt = vk::PhysicalDeviceRayTracingPipelinePropertiesKHR::default();
            let mut as_props = vk::PhysicalDeviceAccelerationStructurePropertiesKHR::default();
            let mut props2 = vk::PhysicalDeviceProperties2::default()
                .push_next(&mut rt)
                .push_next(&mut as_props);
            instance.get_physical_device_properties2(physical, &mut props2);
            (
                Some(accel),
                Some(rt_pipeline),
                Some(RtProperties {
                    shader_group_handle_size: rt.shader_group_handle_size,
                    shader_group_handle_alignment: rt.shader_group_handle_alignment.max(1),
                    shader_group_base_alignment: rt.shader_group_base_alignment.max(1),
                    min_scratch_alignment: as_props
                        .min_acceleration_structure_scratch_offset_alignment
                        .max(1),
                }),
            )
        } else {
            (None, None, None)
        };

        // Un único VkPipelineCache por device: reutiliza la compilación de shaders entre
        // pipelines, tiers MSAA/GBuffer y motores, sin persistencia en disco (sin hash SPIR-V).
        let pipeline_cache = unsafe {
            device
                .create_pipeline_cache(&vk::PipelineCacheCreateInfo::default(), None)
                .map_err(|error| vk_error("crear la caché de pipelines", error))?
        };

        let driver = FrameDriver::new(
            swapchain_loader,
            swapchain,
            frames,
            MAIN_STREAM,
            "frame principal",
        );

        Ok(Self {
            inner: Arc::new(GpuInner {
                entry,
                instance,
                surface_loader,
                surface,
                physical,
                device,
                pipeline_cache,
                queue: Mutex::new(queue),
                queue_family,
                hw_rt,
                software_adapter,
                multiview,
                driver,
                allocator: ManuallyDrop::new(Mutex::new(allocator)),
                command_pool,
                one_shot_pool,
                one_shot_fence,
                one_shot_command,
                one_shot_lock: Mutex::new(()),
                retire: Mutex::new(RetirementQueue::new()),
                stream_fences: Mutex::new(std::collections::BTreeMap::new()),
                accel,
                rt_pipeline,
                rt_props,
                debug_utils,
                messenger,
                limits: props.limits,
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_validation_choice_decides_the_layer_request() {
        assert!(validation_requested(Some(true)));
        assert!(!validation_requested(Some(false)));
        assert_eq!(validation_requested(None), cfg!(debug_assertions));
    }

    #[test]
    fn ignores_only_the_masked_gbuffer_output_warning() {
        assert!(is_ignored_validation_message(
            "Undefined-Value-ShaderOutputNotConsumed-DynamicRendering"
        ));
        assert!(!is_ignored_validation_message(
            "Undefined-Value-ShaderInputNotConsumed-DynamicRendering"
        ));
        assert!(!is_ignored_validation_message(""));
    }
}
