//! Model sidecars for models that are not placeable objects (characters,
//! ships), read from disk on first use. Objects use `content::ModelMetas`.

use std::collections::HashMap;

use bevy::prelude::*;
use content::AssetsRoot;
use protocol::model::ModelMeta;

/// Sidecars by path relative to the assets folder.
#[derive(Resource, Default)]
pub struct Sidecars(HashMap<String, ModelMeta>);

impl Sidecars {
    /// The sidecar at `meta_path`, or defaults when it is missing or broken.
    pub fn get(&mut self, root: &AssetsRoot, meta_path: &str) -> &ModelMeta {
        self.0.entry(meta_path.to_owned()).or_insert_with(|| {
            let path = root.join(meta_path);
            if !path.is_file() {
                return ModelMeta::default();
            }
            content::load_ron(&path).unwrap_or_else(|err| {
                warn!("ignoring model sidecar: {err}");
                ModelMeta::default()
            })
        })
    }
}
