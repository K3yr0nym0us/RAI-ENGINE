//! Built-in sounds of the engine, listed with the project sounds in the
//! Sounds accordion and played by id through the Rhai sound API.
//!
//! Menu tones are synthesized; the rest are embedded CC0 WAV or OGG files
//! from `assets/sounds/` (`weapons/`, `footsteps/`; sources and license in
//! its `LICENSE.txt`).

use crate::player_ui::game_menu::MenuSound;

const PISTOL_SHOT: &[u8] = include_bytes!("../../../assets/sounds/weapons/weapon_pistol_shot.wav");
const RIFLE_SHOT: &[u8] = include_bytes!("../../../assets/sounds/weapons/weapon_rifle_shot.wav");
const SNIPER_SHOT: &[u8] = include_bytes!("../../../assets/sounds/weapons/weapon_sniper_shot.wav");
const WEAPON_EQUIP: &[u8] = include_bytes!("../../../assets/sounds/weapons/weapon_equip.wav");
const WEAPON_HOLSTER: &[u8] = include_bytes!("../../../assets/sounds/weapons/weapon_holster.wav");
const WEAPON_PICKUP: &[u8] = include_bytes!("../../../assets/sounds/weapons/weapon_pickup.wav");
const WEAPON_RELOAD: &[u8] = include_bytes!("../../../assets/sounds/weapons/weapon_reload.wav");
const WEAPON_EMPTY: &[u8] = include_bytes!("../../../assets/sounds/weapons/weapon_empty.wav");

const FOOTSTEP_GRASS_1_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_grass_1.ogg");
const FOOTSTEP_GRASS_2_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_grass_2.ogg");
const FOOTSTEP_GRASS_3_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_grass_3.ogg");
const FOOTSTEP_GRASS_4_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_grass_4.ogg");
const FOOTSTEP_GRASS_5_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_grass_5.ogg");
const FOOTSTEP_FOREST_1_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_forest_1.ogg");
const FOOTSTEP_FOREST_2_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_forest_2.ogg");
const FOOTSTEP_DIRT_1_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_dirt_1.ogg");
const FOOTSTEP_DIRT_2_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_dirt_2.ogg");
const FOOTSTEP_DIRT_3_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_dirt_3.ogg");
const FOOTSTEP_MUD_1_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_mud_1.ogg");
const FOOTSTEP_MUD_2_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_mud_2.ogg");
const FOOTSTEP_MUD_3_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_mud_3.ogg");
const FOOTSTEP_MUD_4_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_mud_4.ogg");
const FOOTSTEP_CLAY_1_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_clay_1.ogg");
const FOOTSTEP_CLAY_2_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_clay_2.ogg");
const FOOTSTEP_CLAY_3_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_clay_3.ogg");
const FOOTSTEP_SAND_1_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_sand_1.ogg");
const FOOTSTEP_SAND_2_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_sand_2.ogg");
const FOOTSTEP_SAND_3_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_sand_3.ogg");
const FOOTSTEP_SAND_4_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_sand_4.ogg");
const FOOTSTEP_ROCK_1_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_rock_1.ogg");
const FOOTSTEP_ROCK_2_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_rock_2.ogg");
const FOOTSTEP_ROCK_3_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_rock_3.ogg");
const FOOTSTEP_ROCK_4_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_rock_4.ogg");
const FOOTSTEP_SNOW_1_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_snow_1.ogg");
const FOOTSTEP_SNOW_2_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_snow_2.ogg");
const FOOTSTEP_SNOW_3_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_snow_3.ogg");
const FOOTSTEP_SNOW_4_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_snow_4.ogg");
const FOOTSTEP_SNOW_5_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_snow_5.ogg");
const FOOTSTEP_WATER_1_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_water_1.ogg");
const FOOTSTEP_WATER_2_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_water_2.ogg");
const FOOTSTEP_WATER_3_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_water_3.ogg");
const FOOTSTEP_DEFAULT_1_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_default_1.ogg");
const FOOTSTEP_DEFAULT_2_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_default_2.ogg");
const FOOTSTEP_DEFAULT_3_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_default_3.ogg");
const FOOTSTEP_DEFAULT_4_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_default_4.ogg");
const FOOTSTEP_DEFAULT_5_OGG: &[u8] =
    include_bytes!("../../../assets/sounds/footsteps/footstep_default_5.ogg");

/// What a built-in sound plays: a synthesized menu tone or an embedded file.
#[derive(Clone, Copy, Debug)]
pub enum BuiltInAudio {
    MenuTone(MenuSound),
    Wav(&'static [u8]),
    Ogg(&'static [u8]),
}

/// Logical category of a built-in sound, used to group them in the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltInSoundCategory {
    Menu,
    Weapons,
    Footsteps,
}

impl BuiltInSoundCategory {
    pub const ALL: &'static [Self] = &[Self::Menu, Self::Weapons, Self::Footsteps];

    /// Stable id for UI state.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Menu => "menu",
            Self::Weapons => "weapons",
            Self::Footsteps => "footsteps",
        }
    }

    /// English label, translated by the editor.
    #[must_use]
    pub const fn title_key(self) -> &'static str {
        match self {
            Self::Menu => "Menu",
            Self::Weapons => "Weapons",
            Self::Footsteps => "Footsteps",
        }
    }

    /// Built-in sounds of this category, in `BuiltInSound::ALL` order.
    pub fn sounds(self) -> impl Iterator<Item = BuiltInSound> {
        BuiltInSound::ALL
            .iter()
            .copied()
            .filter(move |sound| sound.category() == self)
    }
}

/// One of the engine's built-in sounds. Its id is the value scripts and menu
/// sound fields store; the name is only the label shown in the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltInSound {
    MenuHover,
    MenuSelect,
    MenuOpen,
    MenuBack,
    WeaponPistolShot,
    WeaponRifleShot,
    WeaponSniperShot,
    WeaponEquip,
    WeaponHolster,
    WeaponPickup,
    WeaponReload,
    WeaponEmpty,
    FootstepGrass1,
    FootstepGrass2,
    FootstepGrass3,
    FootstepGrass4,
    FootstepGrass5,
    FootstepForest1,
    FootstepForest2,
    FootstepDirt1,
    FootstepDirt2,
    FootstepDirt3,
    FootstepMud1,
    FootstepMud2,
    FootstepMud3,
    FootstepMud4,
    FootstepClay1,
    FootstepClay2,
    FootstepClay3,
    FootstepSand1,
    FootstepSand2,
    FootstepSand3,
    FootstepSand4,
    FootstepRock1,
    FootstepRock2,
    FootstepRock3,
    FootstepRock4,
    FootstepSnow1,
    FootstepSnow2,
    FootstepSnow3,
    FootstepSnow4,
    FootstepSnow5,
    FootstepWater1,
    FootstepWater2,
    FootstepWater3,
    FootstepDefault1,
    FootstepDefault2,
    FootstepDefault3,
    FootstepDefault4,
    FootstepDefault5,
}

impl BuiltInSound {
    pub const ALL: &'static [Self] = &[
        Self::MenuHover,
        Self::MenuSelect,
        Self::MenuOpen,
        Self::MenuBack,
        Self::WeaponPistolShot,
        Self::WeaponRifleShot,
        Self::WeaponSniperShot,
        Self::WeaponEquip,
        Self::WeaponHolster,
        Self::WeaponPickup,
        Self::WeaponReload,
        Self::WeaponEmpty,
        Self::FootstepGrass1,
        Self::FootstepGrass2,
        Self::FootstepGrass3,
        Self::FootstepGrass4,
        Self::FootstepGrass5,
        Self::FootstepForest1,
        Self::FootstepForest2,
        Self::FootstepDirt1,
        Self::FootstepDirt2,
        Self::FootstepDirt3,
        Self::FootstepMud1,
        Self::FootstepMud2,
        Self::FootstepMud3,
        Self::FootstepMud4,
        Self::FootstepClay1,
        Self::FootstepClay2,
        Self::FootstepClay3,
        Self::FootstepSand1,
        Self::FootstepSand2,
        Self::FootstepSand3,
        Self::FootstepSand4,
        Self::FootstepRock1,
        Self::FootstepRock2,
        Self::FootstepRock3,
        Self::FootstepRock4,
        Self::FootstepSnow1,
        Self::FootstepSnow2,
        Self::FootstepSnow3,
        Self::FootstepSnow4,
        Self::FootstepSnow5,
        Self::FootstepWater1,
        Self::FootstepWater2,
        Self::FootstepWater3,
        Self::FootstepDefault1,
        Self::FootstepDefault2,
        Self::FootstepDefault3,
        Self::FootstepDefault4,
        Self::FootstepDefault5,
    ];

    /// Stable id stored in scripts and sound fields.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::MenuHover => "hover",
            Self::MenuSelect => "select",
            Self::MenuOpen => "open",
            Self::MenuBack => "back",
            Self::WeaponPistolShot => "weapon_pistol_shot",
            Self::WeaponRifleShot => "weapon_rifle_shot",
            Self::WeaponSniperShot => "weapon_sniper_shot",
            Self::WeaponEquip => "weapon_equip",
            Self::WeaponHolster => "weapon_holster",
            Self::WeaponPickup => "weapon_pickup",
            Self::WeaponReload => "weapon_reload",
            Self::WeaponEmpty => "weapon_empty",
            Self::FootstepGrass1 => "footstep_grass_1",
            Self::FootstepGrass2 => "footstep_grass_2",
            Self::FootstepGrass3 => "footstep_grass_3",
            Self::FootstepGrass4 => "footstep_grass_4",
            Self::FootstepGrass5 => "footstep_grass_5",
            Self::FootstepForest1 => "footstep_forest_1",
            Self::FootstepForest2 => "footstep_forest_2",
            Self::FootstepDirt1 => "footstep_dirt_1",
            Self::FootstepDirt2 => "footstep_dirt_2",
            Self::FootstepDirt3 => "footstep_dirt_3",
            Self::FootstepMud1 => "footstep_mud_1",
            Self::FootstepMud2 => "footstep_mud_2",
            Self::FootstepMud3 => "footstep_mud_3",
            Self::FootstepMud4 => "footstep_mud_4",
            Self::FootstepClay1 => "footstep_clay_1",
            Self::FootstepClay2 => "footstep_clay_2",
            Self::FootstepClay3 => "footstep_clay_3",
            Self::FootstepSand1 => "footstep_sand_1",
            Self::FootstepSand2 => "footstep_sand_2",
            Self::FootstepSand3 => "footstep_sand_3",
            Self::FootstepSand4 => "footstep_sand_4",
            Self::FootstepRock1 => "footstep_rock_1",
            Self::FootstepRock2 => "footstep_rock_2",
            Self::FootstepRock3 => "footstep_rock_3",
            Self::FootstepRock4 => "footstep_rock_4",
            Self::FootstepSnow1 => "footstep_snow_1",
            Self::FootstepSnow2 => "footstep_snow_2",
            Self::FootstepSnow3 => "footstep_snow_3",
            Self::FootstepSnow4 => "footstep_snow_4",
            Self::FootstepSnow5 => "footstep_snow_5",
            Self::FootstepWater1 => "footstep_water_1",
            Self::FootstepWater2 => "footstep_water_2",
            Self::FootstepWater3 => "footstep_water_3",
            Self::FootstepDefault1 => "footstep_default_1",
            Self::FootstepDefault2 => "footstep_default_2",
            Self::FootstepDefault3 => "footstep_default_3",
            Self::FootstepDefault4 => "footstep_default_4",
            Self::FootstepDefault5 => "footstep_default_5",
        }
    }

    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|sound| sound.id() == id)
    }

    /// English label, translated by the editor.
    #[must_use]
    pub const fn name_key(self) -> &'static str {
        match self {
            Self::MenuHover => "Menu hover",
            Self::MenuSelect => "Menu select",
            Self::MenuOpen => "Menu open",
            Self::MenuBack => "Menu back",
            Self::WeaponPistolShot => "Pistol shot",
            Self::WeaponRifleShot => "Rifle shot",
            Self::WeaponSniperShot => "Sniper shot",
            Self::WeaponEquip => "Weapon equip",
            Self::WeaponHolster => "Weapon holster",
            Self::WeaponPickup => "Weapon pickup",
            Self::WeaponReload => "Weapon reload",
            Self::WeaponEmpty => "Empty click",
            Self::FootstepGrass1 => "Grass step 1",
            Self::FootstepGrass2 => "Grass step 2",
            Self::FootstepGrass3 => "Grass step 3",
            Self::FootstepGrass4 => "Grass step 4",
            Self::FootstepGrass5 => "Grass step 5",
            Self::FootstepForest1 => "Forest step 1",
            Self::FootstepForest2 => "Forest step 2",
            Self::FootstepDirt1 => "Dirt step 1",
            Self::FootstepDirt2 => "Dirt step 2",
            Self::FootstepDirt3 => "Dirt step 3",
            Self::FootstepMud1 => "Mud step 1",
            Self::FootstepMud2 => "Mud step 2",
            Self::FootstepMud3 => "Mud step 3",
            Self::FootstepMud4 => "Mud step 4",
            Self::FootstepClay1 => "Clay step 1",
            Self::FootstepClay2 => "Clay step 2",
            Self::FootstepClay3 => "Clay step 3",
            Self::FootstepSand1 => "Sand step 1",
            Self::FootstepSand2 => "Sand step 2",
            Self::FootstepSand3 => "Sand step 3",
            Self::FootstepSand4 => "Sand step 4",
            Self::FootstepRock1 => "Rock step 1",
            Self::FootstepRock2 => "Rock step 2",
            Self::FootstepRock3 => "Rock step 3",
            Self::FootstepRock4 => "Rock step 4",
            Self::FootstepSnow1 => "Snow step 1",
            Self::FootstepSnow2 => "Snow step 2",
            Self::FootstepSnow3 => "Snow step 3",
            Self::FootstepSnow4 => "Snow step 4",
            Self::FootstepSnow5 => "Snow step 5",
            Self::FootstepWater1 => "Water step 1",
            Self::FootstepWater2 => "Water step 2",
            Self::FootstepWater3 => "Water step 3",
            Self::FootstepDefault1 => "Default step 1",
            Self::FootstepDefault2 => "Default step 2",
            Self::FootstepDefault3 => "Default step 3",
            Self::FootstepDefault4 => "Default step 4",
            Self::FootstepDefault5 => "Default step 5",
        }
    }

    /// Logical category this sound belongs to.
    #[must_use]
    pub const fn category(self) -> BuiltInSoundCategory {
        match self {
            Self::MenuHover | Self::MenuSelect | Self::MenuOpen | Self::MenuBack => {
                BuiltInSoundCategory::Menu
            }
            Self::WeaponPistolShot
            | Self::WeaponRifleShot
            | Self::WeaponSniperShot
            | Self::WeaponEquip
            | Self::WeaponHolster
            | Self::WeaponPickup
            | Self::WeaponReload
            | Self::WeaponEmpty => BuiltInSoundCategory::Weapons,
            Self::FootstepGrass1
            | Self::FootstepGrass2
            | Self::FootstepGrass3
            | Self::FootstepGrass4
            | Self::FootstepGrass5
            | Self::FootstepForest1
            | Self::FootstepForest2
            | Self::FootstepDirt1
            | Self::FootstepDirt2
            | Self::FootstepDirt3
            | Self::FootstepMud1
            | Self::FootstepMud2
            | Self::FootstepMud3
            | Self::FootstepMud4
            | Self::FootstepClay1
            | Self::FootstepClay2
            | Self::FootstepClay3
            | Self::FootstepSand1
            | Self::FootstepSand2
            | Self::FootstepSand3
            | Self::FootstepSand4
            | Self::FootstepRock1
            | Self::FootstepRock2
            | Self::FootstepRock3
            | Self::FootstepRock4
            | Self::FootstepSnow1
            | Self::FootstepSnow2
            | Self::FootstepSnow3
            | Self::FootstepSnow4
            | Self::FootstepSnow5
            | Self::FootstepWater1
            | Self::FootstepWater2
            | Self::FootstepWater3
            | Self::FootstepDefault1
            | Self::FootstepDefault2
            | Self::FootstepDefault3
            | Self::FootstepDefault4
            | Self::FootstepDefault5 => BuiltInSoundCategory::Footsteps,
        }
    }

    /// Audio of the sound.
    #[must_use]
    pub const fn audio(self) -> BuiltInAudio {
        match self {
            Self::MenuHover => BuiltInAudio::MenuTone(MenuSound::Hover),
            Self::MenuSelect => BuiltInAudio::MenuTone(MenuSound::Select),
            Self::MenuOpen => BuiltInAudio::MenuTone(MenuSound::Open),
            Self::MenuBack => BuiltInAudio::MenuTone(MenuSound::Back),
            Self::WeaponPistolShot => BuiltInAudio::Wav(PISTOL_SHOT),
            Self::WeaponRifleShot => BuiltInAudio::Wav(RIFLE_SHOT),
            Self::WeaponSniperShot => BuiltInAudio::Wav(SNIPER_SHOT),
            Self::WeaponEquip => BuiltInAudio::Wav(WEAPON_EQUIP),
            Self::WeaponHolster => BuiltInAudio::Wav(WEAPON_HOLSTER),
            Self::WeaponPickup => BuiltInAudio::Wav(WEAPON_PICKUP),
            Self::WeaponReload => BuiltInAudio::Wav(WEAPON_RELOAD),
            Self::WeaponEmpty => BuiltInAudio::Wav(WEAPON_EMPTY),
            Self::FootstepGrass1 => BuiltInAudio::Ogg(FOOTSTEP_GRASS_1_OGG),
            Self::FootstepGrass2 => BuiltInAudio::Ogg(FOOTSTEP_GRASS_2_OGG),
            Self::FootstepGrass3 => BuiltInAudio::Ogg(FOOTSTEP_GRASS_3_OGG),
            Self::FootstepGrass4 => BuiltInAudio::Ogg(FOOTSTEP_GRASS_4_OGG),
            Self::FootstepGrass5 => BuiltInAudio::Ogg(FOOTSTEP_GRASS_5_OGG),
            Self::FootstepForest1 => BuiltInAudio::Ogg(FOOTSTEP_FOREST_1_OGG),
            Self::FootstepForest2 => BuiltInAudio::Ogg(FOOTSTEP_FOREST_2_OGG),
            Self::FootstepDirt1 => BuiltInAudio::Ogg(FOOTSTEP_DIRT_1_OGG),
            Self::FootstepDirt2 => BuiltInAudio::Ogg(FOOTSTEP_DIRT_2_OGG),
            Self::FootstepDirt3 => BuiltInAudio::Ogg(FOOTSTEP_DIRT_3_OGG),
            Self::FootstepMud1 => BuiltInAudio::Ogg(FOOTSTEP_MUD_1_OGG),
            Self::FootstepMud2 => BuiltInAudio::Ogg(FOOTSTEP_MUD_2_OGG),
            Self::FootstepMud3 => BuiltInAudio::Ogg(FOOTSTEP_MUD_3_OGG),
            Self::FootstepMud4 => BuiltInAudio::Ogg(FOOTSTEP_MUD_4_OGG),
            Self::FootstepClay1 => BuiltInAudio::Ogg(FOOTSTEP_CLAY_1_OGG),
            Self::FootstepClay2 => BuiltInAudio::Ogg(FOOTSTEP_CLAY_2_OGG),
            Self::FootstepClay3 => BuiltInAudio::Ogg(FOOTSTEP_CLAY_3_OGG),
            Self::FootstepSand1 => BuiltInAudio::Ogg(FOOTSTEP_SAND_1_OGG),
            Self::FootstepSand2 => BuiltInAudio::Ogg(FOOTSTEP_SAND_2_OGG),
            Self::FootstepSand3 => BuiltInAudio::Ogg(FOOTSTEP_SAND_3_OGG),
            Self::FootstepSand4 => BuiltInAudio::Ogg(FOOTSTEP_SAND_4_OGG),
            Self::FootstepRock1 => BuiltInAudio::Ogg(FOOTSTEP_ROCK_1_OGG),
            Self::FootstepRock2 => BuiltInAudio::Ogg(FOOTSTEP_ROCK_2_OGG),
            Self::FootstepRock3 => BuiltInAudio::Ogg(FOOTSTEP_ROCK_3_OGG),
            Self::FootstepRock4 => BuiltInAudio::Ogg(FOOTSTEP_ROCK_4_OGG),
            Self::FootstepSnow1 => BuiltInAudio::Ogg(FOOTSTEP_SNOW_1_OGG),
            Self::FootstepSnow2 => BuiltInAudio::Ogg(FOOTSTEP_SNOW_2_OGG),
            Self::FootstepSnow3 => BuiltInAudio::Ogg(FOOTSTEP_SNOW_3_OGG),
            Self::FootstepSnow4 => BuiltInAudio::Ogg(FOOTSTEP_SNOW_4_OGG),
            Self::FootstepSnow5 => BuiltInAudio::Ogg(FOOTSTEP_SNOW_5_OGG),
            Self::FootstepWater1 => BuiltInAudio::Ogg(FOOTSTEP_WATER_1_OGG),
            Self::FootstepWater2 => BuiltInAudio::Ogg(FOOTSTEP_WATER_2_OGG),
            Self::FootstepWater3 => BuiltInAudio::Ogg(FOOTSTEP_WATER_3_OGG),
            Self::FootstepDefault1 => BuiltInAudio::Ogg(FOOTSTEP_DEFAULT_1_OGG),
            Self::FootstepDefault2 => BuiltInAudio::Ogg(FOOTSTEP_DEFAULT_2_OGG),
            Self::FootstepDefault3 => BuiltInAudio::Ogg(FOOTSTEP_DEFAULT_3_OGG),
            Self::FootstepDefault4 => BuiltInAudio::Ogg(FOOTSTEP_DEFAULT_4_OGG),
            Self::FootstepDefault5 => BuiltInAudio::Ogg(FOOTSTEP_DEFAULT_5_OGG),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_labels_are_unique_and_round_trip() {
        let mut ids = std::collections::HashSet::new();
        let mut names = std::collections::HashSet::new();
        for &sound in BuiltInSound::ALL {
            assert!(ids.insert(sound.id()), "{}", sound.id());
            assert!(names.insert(sound.name_key()), "{}", sound.name_key());
            assert_eq!(BuiltInSound::from_id(sound.id()), Some(sound));
        }
        assert_eq!(BuiltInSound::from_id("nope"), None);
    }

    #[test]
    fn categories_cover_all_sounds_once_and_match_their_kind() {
        let mut ids = std::collections::HashSet::new();
        let mut titles = std::collections::HashSet::new();
        let mut total = 0;
        for &category in BuiltInSoundCategory::ALL {
            assert!(ids.insert(category.id()), "{}", category.id());
            assert!(
                titles.insert(category.title_key()),
                "{}",
                category.title_key()
            );
            for sound in category.sounds() {
                assert_eq!(sound.category(), category, "{}", sound.id());
                match category {
                    BuiltInSoundCategory::Menu => {
                        assert!(
                            matches!(sound.audio(), BuiltInAudio::MenuTone(_)),
                            "{}",
                            sound.id()
                        );
                    }
                    BuiltInSoundCategory::Weapons => {
                        assert!(sound.id().starts_with("weapon_"), "{}", sound.id());
                    }
                    BuiltInSoundCategory::Footsteps => {
                        assert!(sound.id().starts_with("footstep_"), "{}", sound.id());
                    }
                }
                total += 1;
            }
        }
        assert_eq!(total, BuiltInSound::ALL.len());
        for &sound in BuiltInSound::ALL {
            assert!(BuiltInSoundCategory::ALL.contains(&sound.category()));
            if matches!(sound.audio(), BuiltInAudio::MenuTone(_)) {
                assert_eq!(sound.category(), BuiltInSoundCategory::Menu);
            }
        }
    }

    #[test]
    fn menu_tones_match_their_slots() {
        let tones: Vec<_> = BuiltInSound::ALL
            .iter()
            .filter_map(|sound| match sound.audio() {
                BuiltInAudio::MenuTone(tone) => Some((sound.id(), tone.key())),
                BuiltInAudio::Wav(_) | BuiltInAudio::Ogg(_) => None,
            })
            .collect();
        assert_eq!(
            tones,
            vec![
                ("hover", "hover"),
                ("select", "select"),
                ("open", "open"),
                ("back", "back")
            ]
        );
    }

    #[test]
    fn embedded_files_match_their_format() {
        for &sound in BuiltInSound::ALL {
            match sound.audio() {
                BuiltInAudio::Wav(bytes) => {
                    assert!(bytes.len() > 44, "{}", sound.id());
                    assert_eq!(&bytes[..4], b"RIFF", "{}", sound.id());
                    assert_eq!(&bytes[8..12], b"WAVE", "{}", sound.id());
                }
                BuiltInAudio::Ogg(bytes) => {
                    assert!(bytes.len() > 64, "{}", sound.id());
                    assert_eq!(&bytes[..4], b"OggS", "{}", sound.id());
                }
                BuiltInAudio::MenuTone(_) => {}
            }
        }
    }
}
