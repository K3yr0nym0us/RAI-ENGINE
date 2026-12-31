//! Despacho de comandos del plugin worldgen (`world_gen_*`).
//!
//! Todos los comandos son 3D-only y van tras `cmd_world` en la cadena de
//! `handle_command`. La lógica vive en `config_3d\worldgen`.

use super::*;

impl State {
    pub fn cmd_worldgen(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
        match cmd {
            EngineCommand::Only3d(EngineCommand3dOnly::WorldGen(
                WorldGenCommand::WorldGenSetLibraryPath { path },
            )) => {
                self.worldgen_set_library_path(path);
                None
            }
            EngineCommand::Only3d(EngineCommand3dOnly::WorldGen(
                WorldGenCommand::WorldGenSetConfig { config_json },
            )) => {
                self.worldgen_set_config(config_json);
                None
            }
            EngineCommand::Only3d(EngineCommand3dOnly::WorldGen(
                WorldGenCommand::WorldGenStart { replace_world },
            )) => {
                self.worldgen_start(replace_world, true);
                None
            }
            EngineCommand::Only3d(EngineCommand3dOnly::WorldGen(WorldGenCommand::WorldGenStop)) => {
                self.worldgen_stop();
                None
            }
            EngineCommand::Only3d(EngineCommand3dOnly::WorldGen(
                WorldGenCommand::WorldGenReset,
            )) => {
                self.worldgen_reset();
                None
            }
            EngineCommand::Only3d(EngineCommand3dOnly::WorldGen(
                WorldGenCommand::WorldGenUnload,
            )) => {
                self.worldgen_unload();
                None
            }
            EngineCommand::Only3d(EngineCommand3dOnly::WorldGen(
                WorldGenCommand::WorldGenScatter { rules_json },
            )) => {
                self.worldgen_scatter(&rules_json);
                None
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Build(
                BuildCommand::SetBlueprintCollision {
                    blueprint_id,
                    collision,
                },
            )) => {
                self.set_blueprint_collision(&blueprint_id, collision);
                self.send_blueprints_list();
                None
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Build(BuildCommand::ListBlueprints)) => {
                self.send_blueprints_list();
                None
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Build(BuildCommand::UpdateBlueprint {
                blueprint_id,
                name,
                category,
                colision,
                physics_enabled,
                physics_type,
                scale,
                rotation,
                scripts,
                ground_blend,
            })) => {
                self.update_blueprint(crate::engine3d::config_3d::worldgen::BlueprintPatch {
                    blueprint_id,
                    name,
                    category,
                    colision,
                    physics_enabled,
                    physics_type,
                    scale,
                    rotation,
                    scripts,
                    ground_blend,
                });
                None
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Terrain(
                TerrainCommand::TerraformGround {
                    shape,
                    center_x,
                    center_z,
                    size,
                    delta_height,
                    rotation,
                },
            )) => {
                self.terraform_ground_ipc(
                    rai_engine_core::terraform::TerraformSegment::new_rotated(
                        shape,
                        center_x,
                        center_z,
                        size,
                        delta_height,
                        rotation,
                    ),
                );
                None
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Terrain(
                TerrainCommand::SetSculptTool {
                    mode,
                    radius,
                    strength,
                    falloff,
                    detail,
                    symmetry,
                },
            )) => {
                self.cancel_active_editor_tool();
                self.activate_sculpt(crate::engine3d::config_3d::sculpt::SculptBrush {
                    mode,
                    radius: radius.unwrap_or(rai_engine_core::sculpt::SCULPT_DEFAULT_RADIUS),
                    strength: strength.unwrap_or(rai_engine_core::sculpt::SCULPT_DEFAULT_STRENGTH),
                    falloff: falloff.unwrap_or(rai_engine_core::sculpt::SCULPT_DEFAULT_FALLOFF),
                    detail,
                    symmetry,
                });
                None
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Terrain(TerrainCommand::SculptObject {
                id,
                strokes,
                detail,
                symmetry,
            })) => {
                self.sculpt_object_ipc(id, &strokes, detail, symmetry);
                None
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Terrain(TerrainCommand::ResetSculpt {
                id,
            })) => {
                self.reset_sculpt_ipc(id);
                None
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Terrain(TerrainCommand::CutEntity {
                id,
                shape,
                position,
                normal,
                width,
                height,
                depth,
                rotation_degrees,
            })) => {
                match crate::engine3d::merge::cut::CutShape::parse(&shape) {
                    Ok(shape) => self.cut_entity_ipc(
                        id,
                        crate::engine3d::merge::cut::CutGeometry {
                            shape,
                            position: glam::Vec3::from_array(position),
                            normal: glam::Vec3::from_array(normal),
                            width,
                            height,
                            depth,
                            rotation_degrees,
                        },
                    ),
                    Err(message) => send_event(&EngineEvent::Error { message }),
                }
                None
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Terrain(TerrainCommand::SetCutTool {
                active,
                shape,
                width,
                height,
                depth,
                rotation_degrees,
                height_offset,
            })) => {
                self.set_cut_tool_ipc(
                    active,
                    &shape,
                    width,
                    height,
                    depth,
                    rotation_degrees,
                    height_offset,
                );
                None
            }
            _ => Some(cmd),
        }
    }
}
