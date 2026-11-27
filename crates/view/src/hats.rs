//! Work hats: janitors wear `janitor_cap` and technicians `tech_hardhat`,
//! attached to the character's `head` bone so they nod and bob with it.
//!
//! The hats were modelled for a head of radius 0.22 m, with their origin at
//! the middle of the opening, which sits where such a head is as wide as
//! the opening: about half the head's height above its centre. Heads differ
//! a lot (the bruiser's is 0.165 m across, the toad's 0.31 m), so each
//! species' head is listed here from its model's source and the hat is
//! scaled to fit and placed on top.
//!
//! The placement is worked out in the model's own space and turned into the
//! head bone's space with the skin's inverse bind matrix, so it is right
//! however the bone is oriented.

use std::collections::HashSet;

use bevy::gltf::GltfAssetLabel;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::prelude::*;
use protocol::defs::GameData;
use protocol::jobs::StaffRole;
use protocol::peons::{Peon, StaffMember};

use crate::characters::CharacterRig;

/// The head radius the hats were modelled for, in metres.
pub const HAT_HEAD_RADIUS: f32 = 0.22;

/// The hat a role wears, if any.
pub fn hat_model(role: StaffRole) -> Option<&'static str> {
    match role {
        StaffRole::Janitor => Some("models/props/janitor_cap.glb"),
        StaffRole::Technician => Some("models/props/tech_hardhat.glb"),
        StaffRole::Clerk | StaffRole::Cook => None,
    }
}

/// A character model's head: its centre and its radii (across, up, front to
/// back), in the model's space with Bevy's axes. From the characters'
/// sources in `assets/blend/_bootstrap/`.
pub fn head_of(model: &str) -> Option<(Vec3, Vec3)> {
    let (center, radii) = match model {
        "axolotl" => ((0.0, 1.215, 0.03), (0.3, 0.188, 0.24)),
        "toad" => ((0.0, 0.97, 0.05), (0.31, 0.18, 0.27)),
        "bruiser" => ((0.0, 1.77, 0.24), (0.165, 0.15, 0.18)),
        "lizard" => ((0.0, 1.52, 0.08), (0.175, 0.155, 0.19)),
        "octopod" => ((0.0, 1.0, -0.02), (0.23, 0.245, 0.22)),
        "shaggy" => ((0.0, 1.5, -0.02), (0.2, 0.2, 0.19)),
        _ => return None,
    };
    Some((Vec3::from(center), Vec3::from(radii)))
}

/// Where a hat sits on a head, in model space: on top, scaled to its width.
pub fn hat_transform(center: Vec3, radii: Vec3) -> Transform {
    let across = radii.x / HAT_HEAD_RADIUS;
    let deep = radii.z / HAT_HEAD_RADIUS;
    let up = ((across + deep) * 0.5).min(1.25);
    // The opening is as wide as the head where the head is 0.86 of its
    // width, which is about half its height above the centre.
    let lift = radii.y * 0.5;
    Transform::from_translation(center + Vec3::Y * lift).with_scale(Vec3::new(across, up, deep))
}

/// Puts hats on staff whose role has one, once their character has spawned.
pub(crate) fn attach_hats(
    mut commands: Commands,
    data: Res<GameData>,
    asset_server: Res<AssetServer>,
    bindposes: Res<Assets<SkinnedMeshInverseBindposes>>,
    staff: Query<(Entity, &StaffMember, &Peon, &Children)>,
    rigs: Query<&CharacterRig>,
    descendants: Query<&Children>,
    names: Query<&Name>,
    skins: Query<&SkinnedMesh>,
    mut done: Local<HashSet<Entity>>,
) {
    done.retain(|peon| staff.contains(*peon));
    for (peon, member, info, children) in &staff {
        if done.contains(&peon) {
            continue;
        }
        let Some(path) = hat_model(member.role) else {
            done.insert(peon);
            continue;
        };
        let Some(rig_entity) = children
            .iter()
            .find(|child| rigs.get(*child).is_ok_and(|rig| rig.is_linked()))
        else {
            continue;
        };
        let model = data
            .species(&info.species)
            .map_or(info.species.clone(), |s| s.model.clone());
        let Some((center, radii)) = head_of(&model) else {
            done.insert(peon);
            continue;
        };
        let head = descendants
            .iter_descendants(rig_entity)
            .find(|entity| names.get(*entity).is_ok_and(|name| name.as_str() == "head"));
        let Some(head) = head else {
            done.insert(peon);
            continue;
        };
        let bind = descendants
            .iter_descendants(rig_entity)
            .filter_map(|entity| skins.get(entity).ok())
            .find_map(|skin| {
                let index = skin.joints.iter().position(|joint| *joint == head)?;
                let poses = bindposes.get(&skin.inverse_bindposes)?;
                poses.get(index).copied()
            });
        let Some(inverse_bind) = bind else {
            continue;
        };
        let local = inverse_bind * hat_transform(center, radii).to_matrix();
        let scene = asset_server.load(GltfAssetLabel::Scene(0).from_asset(path));
        commands.spawn((
            WorldAssetRoot(scene),
            Transform::from_matrix(local),
            ChildOf(head),
        ));
        done.insert(peon);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hats_fit_each_head() {
        for model in ["axolotl", "toad", "bruiser", "lizard", "octopod", "shaggy"] {
            let (center, radii) = head_of(model).unwrap();
            let hat = hat_transform(center, radii);
            assert!(hat.translation.y > center.y && hat.translation.y < center.y + radii.y);
            assert!((0.7..1.5).contains(&hat.scale.x), "{model}: {}", hat.scale);
        }
        let (c, r) = head_of("bruiser").unwrap();
        assert!(hat_transform(c, r).scale.x < 0.8, "a small head gets a small hat");
        assert_eq!(hat_model(StaffRole::Clerk), None);
    }
}
