//! The model sidecar written by the asset pipeline next to each export:
//! `assets/models/<category>/<id>.meta.ron`. Values are in Bevy space
//! (metres, +Y up, front facing +Z). A missing sidecar means defaults.

use std::collections::BTreeMap;

use bevy::math::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelMeta {
    pub id: String,
    pub category: String,
    pub bounds: ModelBounds,
    /// Interaction points by name, from `socket.<name>` empties in Blender.
    pub sockets: BTreeMap<String, ModelSocket>,
    /// Animation names, such as `Idle` and `Walk`.
    pub animations: Vec<String>,
    pub triangles: u32,
}

impl ModelMeta {
    pub fn socket(&self, name: &str) -> Option<&ModelSocket> {
        self.sockets.get(name)
    }
}

/// Axis-aligned bounds relative to the model origin.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelBounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Default for ModelBounds {
    fn default() -> Self {
        Self {
            min: [-0.5, 0.0, -0.5],
            max: [0.5, 1.0, 0.5],
        }
    }
}

impl ModelBounds {
    pub fn min(&self) -> Vec3 {
        Vec3::from_array(self.min)
    }

    pub fn max(&self) -> Vec3 {
        Vec3::from_array(self.max)
    }

    pub fn size(&self) -> Vec3 {
        self.max() - self.min()
    }
}

/// An interaction point relative to the model origin, before the object's rotation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelSocket {
    pub translation: [f32; 3],
    /// The direction a character standing on the socket faces, in radians
    /// about +Y. 0 faces +Z, like an unrotated model. To place an agent,
    /// rotate by the object's yaw and then this.
    pub yaw: f32,
}

impl ModelSocket {
    pub fn translation(&self) -> Vec3 {
        Vec3::from_array(self.translation)
    }
}
