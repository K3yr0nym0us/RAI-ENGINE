mod events;
mod project_loaded;
mod snapshots;
mod transport;

#[cfg(test)]
mod tests;

pub use crate::engine2d::engine_command::{EngineCommand, EngineCommand2dOnly};
pub use rai_engine_core::ipc::{
    AddPlayerUiButtonPayload, AnimScriptData, AnimationFrameData, ControlBindingsData,
    ControlScriptData, EngineCommandCommon, EntityRestoreAnimation, EntityRestorePhysics,
    EntityRestoreScript, EntityRestoreTransform, PlayerUiScreenInfo,
};

pub use events::{
    BackgroundInfo, EditorSceneListItem, EngineEvent, FontInfo, HudImageInfo,
    PlayerUiButtonListItem, PlayerUiImageListItem, PlayerUiLifeBarListItem, PlayerUiObjectListItem,
    PlayerUiRadioGroupListItem, PlayerUiRangeListItem, PlayerUiSelectListItem,
    PlayerUiTextBoxListItem, PlayerUiTextInputListItem, SoundInfo, SpriteInfo,
};
pub use project_loaded::{
    EntityTransformUpdate, ImportSceneCamera2d, ImportSceneEntity, ImportScenePayload,
    ImportSceneSprite, ImportSceneWorld, ProjectLoaded2dCamera2d, ProjectLoaded2dEvent,
    ProjectLoaded2dSceneTab, ProjectLoaded2dWorld,
};
pub use snapshots::{
    SaveAnimationFrameSnapshot, SaveAnimationSnapshot, SaveAssetRefSnapshot, SaveCamera2dSnapshot,
    SaveEntitySnapshot, SavePlayerTransformSnapshot, SavePlayerUiButtonSnapshot,
    SavePlayerUiImageSnapshot, SavePlayerUiLifeBarSnapshot, SavePlayerUiObjectSnapshot,
    SavePlayerUiRadioGroupSnapshot, SavePlayerUiRangeSnapshot, SavePlayerUiSelectSnapshot,
    SavePlayerUiTextBoxSnapshot, SavePlayerUiTextInputSnapshot, SaveSceneSnapshotPayload,
    SaveScriptSnapshot, SaveUiScreenSnapshot, SaveWorldSnapshot,
};
pub use transport::{
    EngineEventSinkItem, install_event_sink, parse_command, send_event, send_load_progress,
    send_project_load_2d_complete_event, send_project_loaded_2d_event, start_ipc_thread,
    try_send_save_snapshot,
};
