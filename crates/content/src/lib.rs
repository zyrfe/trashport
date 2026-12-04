//! Loads content from `assets/`: the RON data definitions into [`GameData`],
//! and the asset pipeline's model sidecars into [`ModelMetas`]. Headless; the
//! server and the client both use it.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use protocol::build::PlacedObject;
use protocol::defs::{AssetCategory, GameData, ObjectDef};
use protocol::model::{ModelMeta, ModelSocket};
use protocol::peons::SpeciesDef;
use protocol::ships::ShipDef;
use serde::de::DeserializeOwned;

/// Loads [`GameData`] and [`ModelMetas`] when the plugin is built, so every
/// plugin added after it can read them.
#[derive(Default)]
pub struct ContentPlugin {
    /// The assets folder. Found automatically when `None`; see [`find_assets_root`].
    pub root: Option<PathBuf>,
}

impl Plugin for ContentPlugin {
    fn build(&self, app: &mut App) {
        let root = self
            .root
            .clone()
            .or_else(find_assets_root)
            .unwrap_or_else(|| {
                panic!(
                    "cannot find the assets folder (looked for assets/data/objects.ron); \
                     set TRASHPORT_ASSETS to its path"
                )
            });
        let data = load_game_data(&root).unwrap_or_else(|err| panic!("{err}"));
        let metas = ModelMetas::load_all(&root, &data);
        info!(
            "loaded content from {}: {} objects, {} floors, {} walls, {} maps, {} goods, \
             {} ships, {} species, {} model sidecars",
            root.display(),
            data.objects.len(),
            data.floors.len(),
            data.walls.len(),
            data.maps.len(),
            data.goods.len(),
            data.ships.len(),
            data.species.len(),
            metas.found
        );
        app.insert_resource(AssetsRoot(root))
            .insert_resource(data)
            .insert_resource(metas);
    }
}

/// Absolute path of the `assets` folder.
#[derive(Resource, Clone, Debug)]
pub struct AssetsRoot(pub PathBuf);

impl AssetsRoot {
    pub fn join(&self, relative: impl AsRef<Path>) -> PathBuf {
        self.0.join(relative)
    }
}

/// Finds the `assets` folder: `$TRASHPORT_ASSETS`, then `assets/` beside the
/// working directory or the executable or any of their parents, then the
/// repository this crate was built from.
pub fn find_assets_root() -> Option<PathBuf> {
    let is_root = |dir: &Path| dir.join("data").join("objects.ron").is_file();
    if let Some(dir) = std::env::var_os("TRASHPORT_ASSETS").map(PathBuf::from)
        && is_root(&dir)
    {
        return Some(absolute(dir));
    }
    let mut starts = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        starts.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        starts.push(dir.to_path_buf());
    }
    starts.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")));
    starts
        .iter()
        .flat_map(|start| start.ancestors())
        .map(|dir| dir.join("assets"))
        .find(|dir| is_root(dir))
        .map(absolute)
}

fn absolute(dir: PathBuf) -> PathBuf {
    dir.canonicalize().unwrap_or(dir)
}

/// A content file that could not be read or parsed.
#[derive(Debug)]
pub struct ContentError {
    pub path: PathBuf,
    pub message: String,
}

impl fmt::Display for ContentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.message)
    }
}

impl std::error::Error for ContentError {}

/// Reads and parses one RON file.
pub fn load_ron<T: DeserializeOwned>(path: &Path) -> Result<T, ContentError> {
    let text = std::fs::read_to_string(path).map_err(|err| ContentError {
        path: path.to_path_buf(),
        message: err.to_string(),
    })?;
    ron::from_str(&text).map_err(|err| ContentError {
        path: path.to_path_buf(),
        message: err.to_string(),
    })
}

/// Loads every file in `assets/data/` and checks the result.
pub fn load_game_data(root: &Path) -> Result<GameData, ContentError> {
    let dir = root.join("data");
    let data = GameData {
        objects: load_ron(&dir.join("objects.ron"))?,
        floors: load_ron(&dir.join("floors.ron"))?,
        walls: load_ron(&dir.join("walls.ron"))?,
        maps: load_ron(&dir.join("maps.ron"))?,
        goods: load_ron(&dir.join("goods.ron"))?,
        ships: load_ron(&dir.join("ships.ron"))?,
        species: load_ron(&dir.join("species.ron"))?,
        staff: load_ron(&dir.join("staff.ron"))?,
        pests: load_ron(&dir.join("pests.ron"))?,
        breakdowns: load_ron(&dir.join("breakdowns.ron"))?,
        research: load_ron(&dir.join("research.ron"))?,
        profile: load_ron(&dir.join("port_classes.ron"))?,
        rooms: load_ron(&dir.join("rooms.ron"))?,
        scenarios: load_ron(&dir.join("scenarios.ron"))?,
        guide: load_ron(&dir.join("guide.ron"))?,
    };
    validate(&data).map_err(|message| ContentError { path: dir, message })?;
    Ok(data)
}

fn validate(data: &GameData) -> Result<(), String> {
    fn unique<'a>(kind: &str, ids: impl Iterator<Item = &'a str>) -> Result<(), String> {
        let mut seen = std::collections::HashSet::new();
        for id in ids {
            if !seen.insert(id) {
                return Err(format!("duplicate {kind} id `{id}`"));
            }
        }
        Ok(())
    }
    unique("object", data.objects.iter().map(|d| d.id.as_str()))?;
    unique("floor", data.floors.iter().map(|d| d.id.as_str()))?;
    unique("wall", data.walls.iter().map(|d| d.id.as_str()))?;
    unique("map", data.maps.iter().map(|d| d.id.as_str()))?;
    if data.floors.len() > 255 || data.walls.len() > 255 {
        return Err("at most 255 floor and 255 wall types".into());
    }
    if !data.wall_passable(protocol::build::WallId::DOORWAY) {
        return Err(format!(
            "walls.ron entry {} must be the passable doorway",
            protocol::build::WallId::DOORWAY.0
        ));
    }
    if data.maps.is_empty() {
        return Err("maps.ron needs at least one map".into());
    }
    unique("good", data.goods.iter().map(|d| d.id.as_str()))?;
    unique("ship", data.ships.iter().map(|d| d.id.as_str()))?;
    unique("species", data.species.iter().map(|d| d.id.as_str()))?;
    unique("pest", data.pests.iter().map(|d| d.id.as_str()))?;
    for id in data.breakdowns.objects.keys() {
        if data.object(id).is_none() {
            return Err(format!("breakdowns.ron lists unknown object `{id}`"));
        }
    }
    for def in &data.objects {
        if def.footprint.0 == 0 || def.footprint.1 == 0 {
            return Err(format!("object `{}` has an empty footprint", def.id));
        }
        for stock in &def.stocks {
            if data.good(&stock.good).is_none() {
                return Err(format!(
                    "object `{}` stocks unknown good `{}`",
                    def.id, stock.good
                ));
            }
            if stock.capacity == 0 {
                return Err(format!(
                    "object `{}` stocks `{}` with no capacity",
                    def.id, stock.good
                ));
            }
        }
    }
    for def in &data.goods {
        if def.wholesale.is_negative()
            || def.fair_price.is_negative()
            || def.default_price.is_negative()
        {
            return Err(format!("good `{}` has a negative price", def.id));
        }
    }
    for def in &data.ships {
        if def.crew.0 > def.crew.1
            || def.fuel_wanted.0 > def.fuel_wanted.1
            || def.max_fuel_price.0 > def.max_fuel_price.1
        {
            return Err(format!("ship `{}` has a range with min above max", def.id));
        }
        if def.frequency.is_nan() || def.frequency < 0.0 {
            return Err(format!("ship `{}` needs a frequency of 0 or more", def.id));
        }
    }
    for def in &data.species {
        if def.walk_speed.is_nan() || def.walk_speed <= 0.0 {
            return Err(format!("species `{}` needs a positive walk_speed", def.id));
        }
    }
    // Scenarios and the guide are checked against the build and game rules
    // by their own crates when a game starts; here only their ids.
    unique(
        "scenario",
        data.scenarios.scenarios.iter().map(|d| d.id.as_str()),
    )?;
    if data.scenario(protocol::scenario::EMPTY).is_none() {
        return Err(format!(
            "scenarios.ron needs the `{}` scenario",
            protocol::scenario::EMPTY
        ));
    }
    unique(
        "guide chapter",
        data.guide.chapters.iter().map(|d| d.id.as_str()),
    )?;
    unique("guide step", data.guide.steps.iter().map(|d| d.id.as_str()))?;
    Ok(())
}

/// Model sidecars by object id, and by model for ships and characters.
/// Models without a sidecar get defaults.
#[derive(Resource, Clone, Debug, Default)]
pub struct ModelMetas {
    metas: HashMap<String, ModelMeta>,
    /// Sidecars of ship and character models, by category and model id.
    models: HashMap<(AssetCategory, String), ModelMeta>,
    /// How many sidecars were found on disk.
    pub found: usize,
}

impl ModelMetas {
    /// Customer service position for a placed object.
    pub fn use_spot(&self, object: &PlacedObject) -> Pose {
        self.object_socket(object, "use").unwrap_or_else(|| {
            let facing = object.rotation.facing();
            let size = object.size;
            let reach = if object.rotation.is_sideways() {
                size.w as f32
            } else {
                size.d as f32
            } * 0.5
                + 0.5;
            let forward = Vec3::new(facing.x as f32, 0.0, facing.y as f32);
            let pos = object.center() + forward * reach;
            Pose::new(pos, yaw_towards(-forward))
        })
    }

    /// Loads the sidecar of every object definition.
    pub fn load(root: &Path, objects: &[ObjectDef]) -> Self {
        let mut metas = Self::default();
        for def in objects {
            if let Some(meta) = load_model_meta(root, def) {
                metas.found += 1;
                metas.metas.insert(def.id.clone(), meta);
            }
        }
        metas
    }

    /// Loads the sidecars of every object, ship and species model.
    pub fn load_all(root: &Path, data: &GameData) -> Self {
        let mut metas = Self::load(root, &data.objects);
        let models = data
            .ships
            .iter()
            .map(|def| (AssetCategory::Ships, def.model.clone(), def.meta_path()))
            .chain(data.species.iter().map(|def| {
                (
                    AssetCategory::Characters,
                    def.model.clone(),
                    def.meta_path(),
                )
            }));
        for (category, model, path) in models {
            if metas.models.contains_key(&(category, model.clone())) {
                continue;
            }
            if let Some(meta) = load_meta_file(&root.join(path)) {
                metas.found += 1;
                metas.models.insert((category, model), meta);
            }
        }
        metas
    }

    /// The sidecar for an object id, or `None` if there was none.
    pub fn get(&self, object_id: &str) -> Option<&ModelMeta> {
        self.metas.get(object_id)
    }

    /// Where a named socket of a placed object is in the world, or `None`
    /// if its model has no such socket.
    pub fn object_socket(&self, object: &PlacedObject, socket: &str) -> Option<Pose> {
        let socket = self.get(&object.def)?.socket(socket)?;
        Some(Pose::of_object(object).socket(socket))
    }

    /// Where the worker stands at a staffed counter or cooker, or at an
    /// `operated` object such as a Tinkering Bench. Models without a staff
    /// socket use the tile immediately behind a counter or cooker; an
    /// operated object is worked from its front, at its `use` socket or just
    /// in front of it, facing it.
    pub fn staff_pose(&self, object: &PlacedObject, def: &ObjectDef) -> Option<Pose> {
        if def.operated && !def.has_tag("counter") && !def.has_tag("cooker") {
            return Some(
                self.object_socket(object, "staff")
                    .or_else(|| self.object_socket(object, "use"))
                    .unwrap_or_else(|| {
                        let base = Pose::of_object(object);
                        let reach = f32::from(def.footprint().d) * 0.5 + 0.5;
                        Pose::new(
                            base.pos + base.forward() * reach,
                            base.yaw + std::f32::consts::PI,
                        )
                    }),
            );
        }
        if !def.has_tag("counter") && !def.has_tag("cooker") {
            return None;
        }
        Some(self.object_socket(object, "staff").unwrap_or_else(|| {
            let base = Pose::of_object(object);
            let reach = f32::from(def.footprint().d) * 0.5 + 0.5;
            Pose::new(base.pos - base.forward() * reach, base.yaw)
        }))
    }

    /// Every socket of a placed object whose name starts with `prefix`, such
    /// as the `seat_1`, `seat_2` of a bench, in name order.
    pub fn object_sockets(&self, object: &PlacedObject, prefix: &str) -> Vec<(String, Pose)> {
        let Some(meta) = self.get(&object.def) else {
            return Vec::new();
        };
        let base = Pose::of_object(object);
        meta.sockets
            .iter()
            .filter(|(name, _)| name.starts_with(prefix))
            .map(|(name, socket)| (name.clone(), base.socket(socket)))
            .collect()
    }

    /// The sidecar of a ship or character model, or `None` if there was none.
    pub fn model(&self, category: AssetCategory, model: &str) -> Option<&ModelMeta> {
        self.models.get(&(category, model.to_owned()))
    }

    /// The sidecar of a ship definition's model.
    pub fn ship(&self, def: &ShipDef) -> Option<&ModelMeta> {
        self.model(AssetCategory::Ships, &def.model)
    }

    /// The sidecar of a species' character model.
    pub fn species(&self, def: &SpeciesDef) -> Option<&ModelMeta> {
        self.model(AssetCategory::Characters, &def.model)
    }

    /// Adds or replaces an object's sidecar, for tests and tools.
    pub fn insert(&mut self, object_id: impl Into<String>, meta: ModelMeta) {
        self.metas.insert(object_id.into(), meta);
    }

    /// Adds or replaces a ship or character model's sidecar, for tests and tools.
    pub fn insert_model(
        &mut self,
        category: AssetCategory,
        model: impl Into<String>,
        meta: ModelMeta,
    ) {
        self.models.insert((category, model.into()), meta);
    }
}

/// A position and facing in the world, in Bevy space. `yaw` is radians
/// about +Y; 0 faces +Z.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Pose {
    pub pos: Vec3,
    pub yaw: f32,
}

impl Pose {
    pub fn new(pos: Vec3, yaw: f32) -> Self {
        Self { pos, yaw }
    }

    /// Where a placed object's model origin is: the footprint centre on its
    /// level's floor, turned by its rotation.
    pub fn of_object(object: &PlacedObject) -> Self {
        Self::new(object.center(), object.rotation.yaw())
    }

    /// Where a socket of a model placed at this pose ends up. A character
    /// standing on it faces the returned yaw.
    pub fn socket(&self, socket: &ModelSocket) -> Pose {
        Pose::new(
            self.pos + Quat::from_rotation_y(self.yaw) * socket.translation(),
            wrap_angle(self.yaw + socket.yaw),
        )
    }

    /// The direction the pose faces, on the ground plane.
    pub fn forward(&self) -> Vec3 {
        Vec3::new(self.yaw.sin(), 0.0, self.yaw.cos())
    }
}

/// An angle in radians brought into `-PI..=PI`.
pub fn wrap_angle(angle: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let wrapped = (angle + PI).rem_euclid(TAU) - PI;
    if wrapped <= -PI {
        wrapped + TAU
    } else {
        wrapped
    }
}

/// The yaw that faces along `direction` on the ground plane; 0 faces +Z.
pub fn yaw_towards(direction: Vec3) -> f32 {
    direction.x.atan2(direction.z)
}

/// Loads `assets/models/<category>/<model>.meta.ron`. A missing file is not
/// an error and returns `None`. A broken file logs a warning and returns `None`.
pub fn load_model_meta(root: &Path, def: &ObjectDef) -> Option<ModelMeta> {
    load_meta_file(&root.join(def.meta_path()))
}

fn load_meta_file(path: &Path) -> Option<ModelMeta> {
    if !path.is_file() {
        return None;
    }
    match load_ron::<ModelMeta>(path) {
        Ok(meta) => Some(meta),
        Err(err) => {
            warn!("ignoring model sidecar: {err}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repository_data_loads() {
        let root = find_assets_root().expect("assets folder");
        let data = load_game_data(&root).expect("valid data");
        for id in [
            "drink_cabinet",
            "food_cabinet",
            "fuel_pump",
            "fuel_tank",
            "trash_bin",
            "pad_light",
            "landing_pad",
        ] {
            assert!(data.object(id).is_some(), "missing object `{id}`");
        }
        let food = data.object("food_cabinet").unwrap();
        assert_eq!(food.footprint().w, 2);
        assert_eq!(food.model_path(), "models/props/food_cabinet.glb");
        let pad = data.object("landing_pad").unwrap();
        assert!(!pad.blocks_movement);
        assert_eq!((pad.footprint().w, pad.footprint().d), (12, 12));
        assert_eq!(data.floor_id("concrete"), Some(protocol::build::FloorId(1)));
    }

    #[test]
    fn sidecar_schema_parses() {
        let text = r#"(
            id: "drink_cabinet",
            category: "props",
            bounds: (min: (-0.5, 0.0, -0.5), max: (0.5, 2.0, 0.5)),
            sockets: { "use": (translation: (0.0, 0.0, 0.8), yaw: 0.0) },
            animations: ["Idle", "Walk"],
            triangles: 1234,
        )"#;
        let meta: ModelMeta = ron::from_str(text).expect("sidecar parses");
        assert_eq!(meta.id, "drink_cabinet");
        assert_eq!(meta.bounds.max(), Vec3::new(0.5, 2.0, 0.5));
        assert_eq!(
            meta.socket("use").unwrap().translation(),
            Vec3::new(0.0, 0.0, 0.8)
        );
        assert_eq!(meta.animations, ["Idle", "Walk"]);
        assert_eq!(meta.triangles, 1234);

        // Partial sidecars fill in defaults.
        let meta: ModelMeta = ron::from_str("(id: \"x\")").expect("partial sidecar parses");
        assert!(meta.sockets.is_empty());
        assert_eq!(meta.bounds, protocol::model::ModelBounds::default());
    }

    #[test]
    fn new_data_loads() {
        let root = find_assets_root().unwrap();
        let data = load_game_data(&root).unwrap();
        use protocol::economy::{GoodKind, Money};
        for kind in [GoodKind::Drink, GoodKind::Food] {
            assert!(data.goods.iter().filter(|g| g.kind == kind).count() >= 3);
        }
        assert!(data.goods.iter().any(|g| g.kind == GoodKind::Fuel));
        for good in &data.goods {
            assert!(
                good.wholesale < good.default_price,
                "{} sells at a margin",
                good.id
            );
            assert!(
                good.default_price <= good.fair_price,
                "{} defaults at or below fair",
                good.id
            );
        }
        let fizz = data.good("sludge_fizz").unwrap();
        assert_eq!(fizz.wholesale, Money::credits(1));
        assert_eq!(fizz.default_price, Money::hundredths(240));
        let tank = data.object("fuel_tank").unwrap();
        assert_eq!(tank.stocks[0].good, "hyperdiesel");
        assert_eq!(
            data.object("landing_pad").unwrap().kind,
            protocol::defs::ObjectKind::LandingPad
        );
        assert_eq!(data.species.len(), 6);
        let metas = ModelMetas::load_all(&root, &data);
        for ship in &data.ships {
            let meta = metas.ship(ship).expect("ship sidecar");
            assert!(meta.socket("ramp").is_some(), "{} has a ramp", ship.id);
        }
        for species in &data.species {
            assert!(
                metas.species(species).is_some(),
                "{} has a sidecar",
                species.id
            );
        }
    }

    #[test]
    fn money_reads_as_credits_in_ron() {
        use protocol::economy::Money;
        let money: Money = ron::from_str("1.25").unwrap();
        assert_eq!(money, Money::hundredths(125));
        let money: Money = ron::from_str("40").unwrap();
        assert_eq!(money, Money::credits(40));
        assert_eq!(ron::to_string(&Money::hundredths(250)).unwrap(), "2.5");
    }

    /// A socket in front of a 1x1 cabinet, facing it, for all four rotations.
    #[test]
    fn sockets_follow_the_object_rotation() {
        use protocol::coords::{Rotation, TilePos};
        use protocol::defs::{Footprint, ObjectLayer};
        use std::f32::consts::{FRAC_PI_2, PI};
        let socket = ModelSocket {
            translation: [0.0, 0.0, 0.8],
            yaw: PI,
        };
        let close = |a: Vec3, b: Vec3| (a - b).length() < 1e-4;
        let cases = [
            // rotation, expected position offset from centre, expected yaw
            (0, Vec3::new(0.0, 0.0, 0.8), PI),
            (1, Vec3::new(0.8, 0.0, 0.0), -FRAC_PI_2),
            (2, Vec3::new(0.0, 0.0, -0.8), 0.0),
            (3, Vec3::new(-0.8, 0.0, 0.0), FRAC_PI_2),
        ];
        for (turns, offset, yaw) in cases {
            let rotation = Rotation::quarter_turns(turns);
            let object = PlacedObject {
                def: "cabinet".into(),
                origin: TilePos::new(4, 7, 1),
                rotation,
                size: Footprint::new(1, 1).rotated(rotation),
                layer: ObjectLayer::Standard,
                owner: None,
            };
            let pose = Pose::of_object(&object).socket(&socket);
            let centre = Vec3::new(4.5, protocol::coords::LEVEL_HEIGHT, 7.5);
            assert!(
                close(pose.pos, centre + offset),
                "rotation {turns}: {:?}",
                pose.pos
            );
            assert!(
                (wrap_angle(pose.yaw - yaw)).abs() < 1e-4,
                "rotation {turns}: yaw {}",
                pose.yaw
            );
            // Standing there, the character faces the cabinet.
            assert!(close(pose.pos + pose.forward() * 0.8, centre));
        }
        // A 2x1 object turned sideways keeps its socket in front of its centre.
        let object = PlacedObject {
            def: "food".into(),
            origin: TilePos::new(0, 0, 0),
            rotation: Rotation::quarter_turns(1),
            size: Footprint::new(2, 1).rotated(Rotation::quarter_turns(1)),
            layer: ObjectLayer::Standard,
            owner: None,
        };
        let pose = Pose::of_object(&object).socket(&socket);
        assert!(close(pose.pos, Vec3::new(0.5 + 0.8, 0.0, 1.0)));
    }

    #[test]
    fn missing_sidecar_is_none() {
        let def: ObjectDef = ron::from_str(
            r#"(id: "nope", name: "Nope", category: props, footprint: (1, 1), cost: 0)"#,
        )
        .unwrap();
        let root = find_assets_root().unwrap();
        assert!(load_model_meta(&root, &def).is_none());
    }
}
