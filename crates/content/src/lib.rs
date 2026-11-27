//! Loads content from `assets/`: the RON data definitions into [`GameData`],
//! and the asset pipeline's model sidecars into [`ModelMetas`]. Headless; the
//! server and the client both use it.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use protocol::defs::{GameData, ObjectDef};
use protocol::model::ModelMeta;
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
        let metas = ModelMetas::load(&root, &data.objects);
        info!(
            "loaded content from {}: {} objects, {} floors, {} walls, {} maps, {} model sidecars",
            root.display(),
            data.objects.len(),
            data.floors.len(),
            data.walls.len(),
            data.maps.len(),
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
    if data.maps.is_empty() {
        return Err("maps.ron needs at least one map".into());
    }
    for def in &data.objects {
        if def.footprint.0 == 0 || def.footprint.1 == 0 {
            return Err(format!("object `{}` has an empty footprint", def.id));
        }
    }
    Ok(())
}

/// Model sidecars by object id. Objects without a sidecar get defaults.
#[derive(Resource, Clone, Debug, Default)]
pub struct ModelMetas {
    metas: HashMap<String, ModelMeta>,
    /// How many sidecars were found on disk.
    pub found: usize,
}

impl ModelMetas {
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

    /// The sidecar for an object id, or `None` if there was none.
    pub fn get(&self, object_id: &str) -> Option<&ModelMeta> {
        self.metas.get(object_id)
    }
}

/// Loads `assets/models/<category>/<model>.meta.ron`. A missing file is not
/// an error and returns `None`. A broken file logs a warning and returns `None`.
pub fn load_model_meta(root: &Path, def: &ObjectDef) -> Option<ModelMeta> {
    let path = root.join(def.meta_path());
    if !path.is_file() {
        return None;
    }
    match load_ron::<ModelMeta>(&path) {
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
    fn missing_sidecar_is_none() {
        let def: ObjectDef = ron::from_str(
            r#"(id: "nope", name: "Nope", category: props, footprint: (1, 1), cost: 0)"#,
        )
        .unwrap();
        let root = find_assets_root().unwrap();
        assert!(load_model_meta(&root, &def).is_none());
    }
}
