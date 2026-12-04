//! Data definitions loaded from `assets/data/*.ron`. The `content` crate
//! loads them into the [`GameData`] resource on server and client alike.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::build::{FloorId, WallId};
use crate::coords::Rotation;
use crate::economy::{GoodDef, StockDef};
use crate::jobs::StaffRole;
use crate::peons::{SpeciesDef, StaffDef};
use crate::ships::ShipDef;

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
    /// What the simulation uses the object for, beyond standing there.
    #[serde(default)]
    pub kind: ObjectKind,
    /// Goods the object sells and how many of each it holds. An object
    /// with stocks gets a replicated `Stock` when placed.
    #[serde(default)]
    pub stocks: Vec<StockDef>,
    /// What the object counts as in a room, such as `counter`, `seat` or
    /// `decor`. Room types in `rooms.ron` require and reward objects by tag.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Whether it takes a staff member to work it, such as the Tinkering
    /// Bench. A room of a type that needs staff needs one of its role for
    /// each such object in it (`RoomStats::staff_needed`), and they work at
    /// these objects.
    #[serde(default)]
    pub operated: bool,
    /// Whether players can place it. Scenery a scenario leaves lying
    /// about, such as rubble, is not in the build menu and is refused from
    /// players, but can still be bulldozed.
    #[serde(default = "default_true")]
    pub buildable: bool,
}

/// What the simulation uses an object for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectKind {
    /// Nothing special. Shops are plain objects with `stocks`.
    #[default]
    Plain,
    /// Ships land on it. Its model has `ship`, `ramp` and `fuel` sockets.
    LandingPad,
    /// Fuels a ship on a pad whose `fuel` socket is close enough.
    FuelPump,
    /// Peons rest near it.
    Seat,
    /// Takes litter. Carries a fill level and is emptied by janitors.
    Bin,
    /// Connects its level to the one above. Footprint 1 wide by 4 deep: the
    /// low end is at the front, the high end at the back.
    Stairs,
    /// Holds down pest numbers around it.
    PestTrap,
    /// Where staff start their shift and wait when idle.
    StaffLocker,
    /// Produces research points while the port funds research.
    ResearchBench,
}

fn default_true() -> bool {
    true
}

impl ObjectDef {
    pub fn movable_equipment(&self) -> bool {
        self.buildable && self.layer == ObjectLayer::Standard
            && !matches!(self.kind, ObjectKind::Stairs | ObjectKind::LandingPad)
    }

    pub fn cabinet_kind(&self) -> Option<crate::economy::GoodKind> {
        match self.id.as_str() {
            "food_cabinet" => Some(crate::economy::GoodKind::Food),
            "drink_cabinet" => Some(crate::economy::GoodKind::Drink),
            _ => None,
        }
    }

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

    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t == tag)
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
    /// Walkers can step straight through it: a doorway. It still stands on
    /// its edge, so it encloses a room like a wall, and its posts still
    /// block diagonal steps past its ends. Defaults to a solid wall.
    #[serde(default)]
    pub passable: bool,
    /// The model drawn on each edge of this type, an id under
    /// `assets/models/structures/` such as `wall_panel` or `door_frame`.
    /// Without one the client draws a plain slab in `color`.
    #[serde(default)]
    pub model: Option<String>,
    /// Moving panel model for a three-section telescoping doorway.
    #[serde(default)]
    pub hatch_panel: Option<String>,
}

impl WallDef {
    /// Path of the model drawn on each edge, relative to the assets folder,
    /// if the type has one.
    pub fn model_path(&self) -> Option<String> {
        self.model
            .as_ref()
            .map(|model| format!("models/{}/{model}.glb", AssetCategory::Structures.dir()))
    }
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
    /// `goods.ron`.
    pub goods: Vec<GoodDef>,
    /// `ships.ron`.
    pub ships: Vec<ShipDef>,
    /// `species.ron`.
    pub species: Vec<SpeciesDef>,
    /// `staff.ron`.
    pub staff: Vec<StaffDef>,
    /// `pests.ron`.
    pub pests: Vec<crate::pests::PestDef>,
    /// `breakdowns.ron`.
    pub breakdowns: crate::wear::BreakdownDefs,
    /// `research.ron`.
    pub research: crate::research::ResearchDefs,
    /// `port_classes.ron`.
    pub profile: crate::profile::ProfileDefs,
    /// `rooms.ron`: the room types.
    pub rooms: Vec<crate::rooms::RoomTypeDef>,
    /// `scenarios.ron`: what a new game can start with.
    pub scenarios: crate::scenario::ScenarioDefs,
    /// `guide.ron`: the new player's goals.
    pub guide: crate::guide::GuideDefs,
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

    /// Whether walkers can step through walls of this type (a doorway).
    /// False for no wall and for unknown types.
    pub fn wall_passable(&self, id: WallId) -> bool {
        self.wall(id).is_some_and(|def| def.passable)
    }

    pub fn map(&self, id: &str) -> Option<&MapDef> {
        self.maps.iter().find(|def| def.id == id)
    }

    pub fn good(&self, id: &str) -> Option<&GoodDef> {
        self.goods.iter().find(|def| def.id == id)
    }

    pub fn ship(&self, id: &str) -> Option<&ShipDef> {
        self.ships.iter().find(|def| def.id == id)
    }

    pub fn species(&self, id: &str) -> Option<&SpeciesDef> {
        self.species.iter().find(|def| def.id == id)
    }

    pub fn staff(&self, role: StaffRole) -> Option<&StaffDef> {
        self.staff.iter().find(|def| def.role == role)
    }

    pub fn pest(&self, id: &str) -> Option<&crate::pests::PestDef> {
        self.pests.iter().find(|def| def.id == id)
    }

    pub fn room_type(&self, id: &str) -> Option<&crate::rooms::RoomTypeDef> {
        self.rooms.iter().find(|def| def.id == id)
    }

    pub fn scenario(&self, id: &str) -> Option<&crate::scenario::ScenarioDef> {
        self.scenarios.get(id)
    }
}
