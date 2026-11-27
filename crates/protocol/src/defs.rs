//! Data definitions loaded from `assets/data/*.ron`. The `content` crate
//! loads them into the [`GameData`] resource on server and client alike.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::build::{FloorId, WallId};
use crate::coords::Rotation;

/// The asset category, which is also the folder under `assets/models/`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssetCategory {
    Props,
    Structures,
    Ships,
    Characters,
}

impl AssetCategory {
    pub fn dir(self) -> &'static str {
        match self {
            AssetCategory::Props => "props",
            AssetCategory::Structures => "structures",
            AssetCategory::Ships => "ships",
            AssetCategory::Characters => "characters",
        }
    }
}

/// Which placement layer an object occupies. Objects only collide with
/// objects on the same layer, so pad lights can stand on a landing pad.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ObjectLayer {
    /// Furniture, machines, anything that stands up.
    #[default]
    Standard,
    /// Flat things laid on the ground: pads, rugs, markings.
    Ground,
}

/// A footprint in tiles: `w` along X and `d` along Z, before rotation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Footprint {
    pub w: u8,
    pub d: u8,
}

impl Footprint {
    pub const fn new(w: u8, d: u8) -> Self {
        Self { w, d }
    }

    /// The footprint after rotating.
    pub fn rotated(self, rotation: Rotation) -> Self {
        if rotation.is_sideways() {
            Self::new(self.d, self.w)
        } else {
            self
        }
    }
}

/// An entry in `objects.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObjectDef {
    /// Stable id, used in commands and save files.
    pub id: String,
    /// Display name.
    pub name: String,
    pub category: AssetCategory,
    /// Model id under `assets/models/<category>/`. Defaults to `id`.
    #[serde(default)]
    pub model: Option<String>,
    /// Footprint in tiles as `(w, d)`, front facing +Z.
    pub footprint: (u8, u8),
    /// Whether agents must walk around it.
    #[serde(default = "default_true")]
    pub blocks_movement: bool,
    /// Build cost in credits.
    pub cost: i64,
    #[serde(default)]
    pub layer: ObjectLayer,
}

fn default_true() -> bool {
    true
}

impl ObjectDef {
    pub fn model_id(&self) -> &str {
        self.model.as_deref().unwrap_or(&self.id)
    }

    /// Path of the exported model, relative to the assets folder.
    pub fn model_path(&self) -> String {
        format!("models/{}/{}.glb", self.category.dir(), self.model_id())
    }

    /// Path of the asset pipeline's sidecar, relative to the assets folder.
    pub fn meta_path(&self) -> String {
        format!(
            "models/{}/{}.meta.ron",
            self.category.dir(),
            self.model_id()
        )
    }

    pub fn footprint(&self) -> Footprint {
        Footprint::new(self.footprint.0.max(1), self.footprint.1.max(1))
    }
}

/// An entry in `floors.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FloorDef {
    pub id: String,
    pub name: String,
    /// sRGB colour for the generated floor mesh.
    pub color: (u8, u8, u8),
    /// Cost per tile.
    pub cost: i64,
}

/// An entry in `walls.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WallDef {
    pub id: String,
    pub name: String,
    /// sRGB colour for the generated wall mesh.
    pub color: (u8, u8, u8),
    /// Cost per edge.
    pub cost: i64,
}

/// An entry in `maps.ron`: a site type chosen when a game is created.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapDef {
    pub id: String,
    pub name: String,
    /// Buildable area in tiles, `(x, z)`.
    pub size: (u32, u32),
    /// Number of building levels, including the ground.
    pub levels: u8,
    /// Where cameras look first, in tiles `(x, z)`.
    pub start_focus: (f32, f32),
}

/// Every data definition, loaded at startup.
#[derive(Resource, Clone, Debug, Default)]
pub struct GameData {
    pub objects: Vec<ObjectDef>,
    pub floors: Vec<FloorDef>,
    pub walls: Vec<WallDef>,
    pub maps: Vec<MapDef>,
}

impl GameData {
    pub fn object(&self, id: &str) -> Option<&ObjectDef> {
        self.objects.iter().find(|def| def.id == id)
    }

    pub fn floor(&self, id: FloorId) -> Option<&FloorDef> {
        (id.0 as usize)
            .checked_sub(1)
            .and_then(|i| self.floors.get(i))
    }

    pub fn floor_id(&self, id: &str) -> Option<FloorId> {
        self.floors
            .iter()
            .position(|def| def.id == id)
            .map(|i| FloorId(i as u8 + 1))
    }

    pub fn floor_ids(&self) -> impl Iterator<Item = FloorId> + '_ {
        (1..=self.floors.len()).map(|i| FloorId(i as u8))
    }

    pub fn wall(&self, id: WallId) -> Option<&WallDef> {
        (id.0 as usize)
            .checked_sub(1)
            .and_then(|i| self.walls.get(i))
    }

    pub fn wall_id(&self, id: &str) -> Option<WallId> {
        self.walls
            .iter()
            .position(|def| def.id == id)
            .map(|i| WallId(i as u8 + 1))
    }

    pub fn wall_ids(&self) -> impl Iterator<Item = WallId> + '_ {
        (1..=self.walls.len()).map(|i| WallId(i as u8))
    }

    pub fn map(&self, id: &str) -> Option<&MapDef> {
        self.maps.iter().find(|def| def.id == id)
    }
}
