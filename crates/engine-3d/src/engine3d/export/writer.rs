//! Self-contained GLB 2.0 writer (JSON chunk + BIN chunk, no extra crates).

use std::collections::BTreeMap;

use serde::Serialize;

use super::images::GlbImage;

pub(crate) struct GlbNode {
    pub name: String,
    pub translation: [f32; 3],
    pub rotation: Option<[f32; 4]>,
    pub scale: Option<[f32; 3]>,
    pub primitives: Vec<GlbPrimitive>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GlbAnimationPath {
    Translation,
    Rotation,
    Scale,
}

impl GlbAnimationPath {
    fn as_str(self) -> &'static str {
        match self {
            Self::Translation => "translation",
            Self::Rotation => "rotation",
            Self::Scale => "scale",
        }
    }
}

pub(crate) struct GlbAnimationChannel {
    pub node: usize,
    pub path: GlbAnimationPath,
    pub times: Vec<f32>,
    /// Vec3 values use the first three components; rotation uses all four.
    pub values: Vec<[f32; 4]>,
}

pub(crate) struct GlbAnimation {
    pub name: String,
    pub channels: Vec<GlbAnimationChannel>,
}

pub(crate) struct GlbPrimitive {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub material: u32,
}

pub(crate) struct GlbMaterial {
    pub name: String,
    pub base_color_factor: [f32; 4],
    pub base_color_texture: Option<u32>,
    pub metallic_factor: f32,
    pub roughness_factor: f32,
    pub metallic_roughness_texture: Option<u32>,
    pub normal_texture: Option<u32>,
    pub normal_scale: f32,
    pub alpha_blend: bool,
}

const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;
const COMPONENT_FLOAT: u32 = 5126;
const COMPONENT_UNSIGNED_INT: u32 = 5125;

pub(crate) fn encode_glb_with_animations(
    nodes: &[GlbNode],
    materials: &[GlbMaterial],
    images: &[GlbImage],
    animations: &[GlbAnimation],
) -> Result<Vec<u8>, String> {
    if nodes.is_empty() {
        return Err("nothing to export".to_string());
    }
    let mut bin = Bin::default();
    let mut meshes = Vec::with_capacity(nodes.len());
    let mut json_nodes = Vec::with_capacity(nodes.len());

    for (node_index, node) in nodes.iter().enumerate() {
        let mut primitives = Vec::with_capacity(node.primitives.len());
        for primitive in &node.primitives {
            let count = primitive.positions.len();
            if count == 0
                || primitive.normals.len() != count
                || primitive.uvs.len() != count
                || primitive.indices.is_empty()
            {
                return Err(format!(
                    "mesh \"{}\" has inconsistent vertex data",
                    node.name
                ));
            }
            if primitive
                .indices
                .iter()
                .any(|&index| index as usize >= count)
            {
                return Err(format!("mesh \"{}\" has an out-of-range index", node.name));
            }
            if primitive.material as usize >= materials.len() {
                return Err(format!("mesh \"{}\" has an invalid material", node.name));
            }
            let positions = bin.vec3_accessor(&primitive.positions, ARRAY_BUFFER, true)?;
            let normals = bin.vec3_accessor(&primitive.normals, ARRAY_BUFFER, false)?;
            let uvs = bin.vec2_accessor(&primitive.uvs)?;
            let indices = bin.indices_accessor(&primitive.indices)?;
            let mut attributes = BTreeMap::new();
            attributes.insert("POSITION".to_string(), positions);
            attributes.insert("NORMAL".to_string(), normals);
            attributes.insert("TEXCOORD_0".to_string(), uvs);
            primitives.push(PrimitiveJson {
                attributes,
                indices,
                material: primitive.material,
            });
        }
        meshes.push(MeshJson {
            name: node.name.clone(),
            primitives,
        });
        json_nodes.push(NodeJson {
            name: node.name.clone(),
            mesh: node_index,
            translation: node.translation,
            rotation: node.rotation,
            scale: node.scale,
        });
    }

    let mut json_animations = Vec::with_capacity(animations.len());
    for animation in animations {
        let mut samplers = Vec::with_capacity(animation.channels.len());
        let mut channels = Vec::with_capacity(animation.channels.len());
        for channel in &animation.channels {
            if channel.node >= json_nodes.len() {
                return Err(format!(
                    "animation \"{}\" targets an invalid node",
                    animation.name
                ));
            }
            if channel.times.is_empty() || channel.times.len() != channel.values.len() {
                return Err(format!(
                    "animation \"{}\" has inconsistent keyframe data",
                    animation.name
                ));
            }
            if channel.times.iter().any(|t| !t.is_finite())
                || channel.values.iter().flatten().any(|v| !v.is_finite())
            {
                return Err(format!(
                    "animation \"{}\" has non-finite keyframe values",
                    animation.name
                ));
            }
            let input = bin.scalar_accessor(&channel.times)?;
            let output = match channel.path {
                GlbAnimationPath::Rotation => bin.vec4_accessor(&channel.values)?,
                GlbAnimationPath::Translation | GlbAnimationPath::Scale => {
                    bin.vec3_values_accessor(&channel.values)?
                }
            };
            let sampler_index = samplers.len() as u32;
            samplers.push(AnimationSamplerJson {
                input,
                output,
                interpolation: "LINEAR",
            });
            channels.push(AnimationChannelJson {
                sampler: sampler_index,
                target: AnimationTargetJson {
                    node: channel.node as u32,
                    path: channel.path.as_str(),
                },
            });
        }
        if channels.is_empty() {
            continue;
        }
        json_animations.push(AnimationJson {
            name: animation.name.clone(),
            samplers,
            channels,
        });
    }

    let mut json_images = Vec::with_capacity(images.len());
    let mut json_textures = Vec::with_capacity(images.len());
    for (index, image) in images.iter().enumerate() {
        let view = bin.view(&image.bytes, None);
        json_images.push(ImageJson {
            name: format!("texture_{index}.{}", image.extension),
            buffer_view: view,
            mime_type: image.mime,
        });
        json_textures.push(TextureJson {
            sampler: 0,
            source: index as u32,
        });
    }

    bin.align();
    let bin_bytes = bin.bytes;
    let buffer_length = u32::try_from(bin_bytes.len())
        .map_err(|_| "binary chunk exceeds the GLB size limit".to_string())?;
    let json_materials: Vec<MaterialJson> = materials
        .iter()
        .map(|material| MaterialJson {
            name: material.name.clone(),
            pbr_metallic_roughness: PbrJson {
                base_color_factor: material.base_color_factor,
                base_color_texture: material.base_color_texture.map(texture_info),
                metallic_factor: material.metallic_factor,
                roughness_factor: material.roughness_factor,
                metallic_roughness_texture: material.metallic_roughness_texture.map(texture_info),
            },
            normal_texture: material.normal_texture.map(|index| NormalTextureJson {
                index,
                scale: material.normal_scale,
            }),
            alpha_mode: material.alpha_blend.then_some("BLEND"),
        })
        .collect();

    let scenes_nodes: Vec<u32> = (0..json_nodes.len() as u32).collect();
    let samplers = if json_images.is_empty() {
        Vec::new()
    } else {
        vec![SamplerJson {
            mag_filter: 9729,
            min_filter: 9987,
            wrap_s: 10497,
            wrap_t: 10497,
        }]
    };
    let doc = Doc {
        asset: AssetJson {
            version: "2.0",
            generator: "RAI-ENGINE",
        },
        scene: 0,
        scenes: vec![SceneJson {
            nodes: scenes_nodes,
        }],
        nodes: json_nodes,
        meshes,
        materials: json_materials,
        textures: json_textures,
        images: json_images,
        samplers,
        accessors: bin.accessors,
        buffer_views: bin.views,
        buffers: vec![BufferJson {
            byte_length: buffer_length,
        }],
        animations: json_animations,
    };

    let mut json = serde_json::to_vec(&doc).map_err(|error| error.to_string())?;
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let total = 12usize
        .checked_add(8)
        .and_then(|size| size.checked_add(json.len()))
        .and_then(|size| size.checked_add(8))
        .and_then(|size| size.checked_add(bin_bytes.len()))
        .ok_or_else(|| "GLB file exceeds the size limit".to_string())?;
    let total_u32 =
        u32::try_from(total).map_err(|_| "GLB file exceeds the size limit".to_string())?;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&total_u32.to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json);
    out.extend_from_slice(&(bin_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin_bytes);
    Ok(out)
}

fn texture_info(index: u32) -> TextureInfoJson {
    TextureInfoJson { index }
}

#[derive(Default)]
struct Bin {
    bytes: Vec<u8>,
    views: Vec<BufferViewJson>,
    accessors: Vec<AccessorJson>,
}

impl Bin {
    fn align(&mut self) {
        while !self.bytes.len().is_multiple_of(4) {
            self.bytes.push(0);
        }
    }

    fn view(&mut self, data: &[u8], target: Option<u32>) -> u32 {
        self.align();
        let byte_offset = self.bytes.len() as u32;
        self.bytes.extend_from_slice(data);
        let index = self.views.len() as u32;
        self.views.push(BufferViewJson {
            buffer: 0,
            byte_offset,
            byte_length: data.len() as u32,
            target,
        });
        index
    }

    fn push_accessor(
        &mut self,
        data: &[u8],
        target: u32,
        component_type: u32,
        spec: AccessorSpec,
    ) -> Result<u32, String> {
        self.push_accessor_with_target(data, Some(target), component_type, spec)
    }

    fn push_accessor_with_target(
        &mut self,
        data: &[u8],
        target: Option<u32>,
        component_type: u32,
        spec: AccessorSpec,
    ) -> Result<u32, String> {
        let count = u32::try_from(spec.count).map_err(|_| "mesh is too large".to_string())?;
        let buffer_view = self.view(data, target);
        let index = self.accessors.len() as u32;
        self.accessors.push(AccessorJson {
            buffer_view,
            component_type,
            count,
            kind: spec.kind,
            min: spec.min,
            max: spec.max,
        });
        Ok(index)
    }

    fn vec3_accessor(
        &mut self,
        values: &[[f32; 3]],
        target: u32,
        bounds: bool,
    ) -> Result<u32, String> {
        let mut data = Vec::with_capacity(values.len() * 12);
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for value in values {
            if !value.iter().all(|component| component.is_finite()) {
                return Err("non-finite vertex attribute".to_string());
            }
            for (axis, &component) in value.iter().enumerate() {
                min[axis] = min[axis].min(component);
                max[axis] = max[axis].max(component);
                data.extend_from_slice(&component.to_le_bytes());
            }
        }
        self.push_accessor(
            &data,
            target,
            COMPONENT_FLOAT,
            AccessorSpec {
                count: values.len(),
                kind: "VEC3",
                min: bounds.then_some(min.to_vec()),
                max: bounds.then_some(max.to_vec()),
            },
        )
    }

    fn vec2_accessor(&mut self, values: &[[f32; 2]]) -> Result<u32, String> {
        let mut data = Vec::with_capacity(values.len() * 8);
        for value in values {
            if !value.iter().all(|component| component.is_finite()) {
                return Err("non-finite vertex attribute".to_string());
            }
            data.extend_from_slice(&value[0].to_le_bytes());
            data.extend_from_slice(&value[1].to_le_bytes());
        }
        self.push_accessor(
            &data,
            ARRAY_BUFFER,
            COMPONENT_FLOAT,
            AccessorSpec {
                count: values.len(),
                kind: "VEC2",
                min: None,
                max: None,
            },
        )
    }

    fn scalar_accessor(&mut self, values: &[f32]) -> Result<u32, String> {
        let mut data = Vec::with_capacity(values.len() * 4);
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        for value in values {
            min = min.min(*value);
            max = max.max(*value);
            data.extend_from_slice(&value.to_le_bytes());
        }
        self.push_accessor_with_target(
            &data,
            None,
            COMPONENT_FLOAT,
            AccessorSpec {
                count: values.len(),
                kind: "SCALAR",
                min: Some(vec![min]),
                max: Some(vec![max]),
            },
        )
    }

    fn vec4_accessor(&mut self, values: &[[f32; 4]]) -> Result<u32, String> {
        let mut data = Vec::with_capacity(values.len() * 16);
        for value in values {
            for component in value {
                data.extend_from_slice(&component.to_le_bytes());
            }
        }
        self.push_accessor_with_target(
            &data,
            None,
            COMPONENT_FLOAT,
            AccessorSpec {
                count: values.len(),
                kind: "VEC4",
                min: None,
                max: None,
            },
        )
    }

    fn vec3_values_accessor(&mut self, values: &[[f32; 4]]) -> Result<u32, String> {
        let mut data = Vec::with_capacity(values.len() * 12);
        for value in values {
            for component in &value[..3] {
                data.extend_from_slice(&component.to_le_bytes());
            }
        }
        self.push_accessor_with_target(
            &data,
            None,
            COMPONENT_FLOAT,
            AccessorSpec {
                count: values.len(),
                kind: "VEC3",
                min: None,
                max: None,
            },
        )
    }

    fn indices_accessor(&mut self, values: &[u32]) -> Result<u32, String> {
        let mut data = Vec::with_capacity(values.len() * 4);
        for value in values {
            data.extend_from_slice(&value.to_le_bytes());
        }
        self.push_accessor(
            &data,
            ELEMENT_ARRAY_BUFFER,
            COMPONENT_UNSIGNED_INT,
            AccessorSpec {
                count: values.len(),
                kind: "SCALAR",
                min: None,
                max: None,
            },
        )
    }
}

struct AccessorSpec {
    count: usize,
    kind: &'static str,
    min: Option<Vec<f32>>,
    max: Option<Vec<f32>>,
}

#[derive(Serialize)]
struct Doc {
    asset: AssetJson,
    scene: usize,
    scenes: Vec<SceneJson>,
    nodes: Vec<NodeJson>,
    meshes: Vec<MeshJson>,
    materials: Vec<MaterialJson>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    textures: Vec<TextureJson>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    images: Vec<ImageJson>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    samplers: Vec<SamplerJson>,
    accessors: Vec<AccessorJson>,
    #[serde(rename = "bufferViews")]
    buffer_views: Vec<BufferViewJson>,
    buffers: Vec<BufferJson>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    animations: Vec<AnimationJson>,
}

#[derive(Serialize)]
struct AnimationJson {
    name: String,
    samplers: Vec<AnimationSamplerJson>,
    channels: Vec<AnimationChannelJson>,
}

#[derive(Serialize)]
struct AnimationSamplerJson {
    input: u32,
    output: u32,
    interpolation: &'static str,
}

#[derive(Serialize)]
struct AnimationChannelJson {
    sampler: u32,
    target: AnimationTargetJson,
}

#[derive(Serialize)]
struct AnimationTargetJson {
    node: u32,
    path: &'static str,
}

#[derive(Serialize)]
struct AssetJson {
    version: &'static str,
    generator: &'static str,
}

#[derive(Serialize)]
struct SceneJson {
    nodes: Vec<u32>,
}

#[derive(Serialize)]
struct NodeJson {
    name: String,
    mesh: usize,
    translation: [f32; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    rotation: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scale: Option<[f32; 3]>,
}

#[derive(Serialize)]
struct MeshJson {
    name: String,
    primitives: Vec<PrimitiveJson>,
}

#[derive(Serialize)]
struct PrimitiveJson {
    attributes: BTreeMap<String, u32>,
    indices: u32,
    material: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MaterialJson {
    name: String,
    pbr_metallic_roughness: PbrJson,
    #[serde(skip_serializing_if = "Option::is_none")]
    normal_texture: Option<NormalTextureJson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    alpha_mode: Option<&'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PbrJson {
    base_color_factor: [f32; 4],
    #[serde(skip_serializing_if = "Option::is_none")]
    base_color_texture: Option<TextureInfoJson>,
    metallic_factor: f32,
    roughness_factor: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    metallic_roughness_texture: Option<TextureInfoJson>,
}

#[derive(Serialize)]
struct TextureInfoJson {
    index: u32,
}

#[derive(Serialize)]
struct NormalTextureJson {
    index: u32,
    scale: f32,
}

#[derive(Serialize)]
struct TextureJson {
    sampler: u32,
    source: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ImageJson {
    name: String,
    buffer_view: u32,
    mime_type: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SamplerJson {
    mag_filter: u32,
    min_filter: u32,
    wrap_s: u32,
    wrap_t: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AccessorJson {
    buffer_view: u32,
    component_type: u32,
    count: u32,
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<Vec<f32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<Vec<f32>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BufferViewJson {
    buffer: u32,
    byte_offset: u32,
    byte_length: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BufferJson {
    byte_length: u32,
}
