//! Staff uniforms use the clothing already skinned to each character and a
//! role-specific hat attached to its animated head bone.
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

use std::collections::{HashMap, hash_map::Entry};

use bevy::gltf::{GltfAssetLabel, GltfMaterialName};
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;
use protocol::jobs::StaffRole;

/// The head radius the hats were modelled for, in metres.
pub const HAT_HEAD_RADIUS: f32 = 0.22;

/// The hat a role wears, if any.
pub fn hat_model(role: StaffRole) -> Option<&'static str> {
    match role {
        StaffRole::Janitor => Some("models/props/janitor_cap.glb"),
        StaffRole::Technician => Some("models/props/tech_hardhat.glb"),
        StaffRole::Clerk => Some("models/props/clerk_cap.glb"),
        StaffRole::Cook => Some("models/props/cook_toque.glb"),
        // No headwear modelled yet; the lab coat does the talking.
        StaffRole::Researcher => None,
    }
}

/// Headwear fitting ellipsoids (across, up, front to back) in Bevy model space.
/// The openings follow the crown, clearing eyes, gills and the shaggy topknot.
pub fn head_of(model: &str) -> Option<(Vec3, Vec3)> {
    let (center, radii) = match model {
        "axolotl" => ((0.0, 1.246, 0.0), (0.263, 0.188, 0.215)),
        "toad" => ((0.0, 1.033, -0.068), (0.216, 0.18, 0.16)),
        "bruiser" => ((0.0, 1.77, 0.24), (0.165, 0.15, 0.18)),
        "lizard" => ((0.0, 1.52, 0.08), (0.175, 0.155, 0.19)),
        "octopod" => ((0.0, 0.99, 0.0), (0.31, 0.31, 0.31)),
        "shaggy" => ((0.0, 1.568, -0.012), (0.236, 0.20, 0.215)),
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

/// Clothing and body colors applied to one character scene instance.
#[derive(Component)]
pub enum CharacterOutfit {
    Staff {
        role: StaffRole,
        model: String,
    },
    Visitor {
        body_hue_shift: i16,
        axolotl_shirt: Option<[u8; 3]>,
    },
}

impl CharacterOutfit {
    pub fn visitor(model: &str, name: &str) -> Option<Self> {
        // Hue offsets from the authored model. Each set includes its original coloring.
        let hues = match model {
            "axolotl" => [0, 30, -64, -165], // pink, peach, lilac, seafoam
            "toad" => [0, -40, 84, 128],     // olive, ochre, jade, blue
            "bruiser" => [0, -68, 70, 164],  // slate, sage, plum, clay
            "lizard" => [0, 45, -80, 135],   // leaf, teal, saffron, violet
            "octopod" => [0, -110, 76, -60], // purple, mint, rose, cobalt
            "shaggy" => [0, -27, 156, -91],  // tawny, russet, blue, heather
            _ => return None,
        };
        const SHIRTS: [[u8; 3]; 5] = [
            [98, 139, 179],
            [169, 101, 111],
            [136, 153, 102],
            [178, 138, 79],
            [136, 121, 158],
        ];
        // Use the replicated name so colors survive loading and late joins.
        let seed = name
            .bytes()
            .fold(0u32, |n, b| n.wrapping_mul(31).wrapping_add(u32::from(b)));
        Some(Self::Visitor {
            body_hue_shift: hues[(seed ^ (seed >> 16)) as usize % hues.len()],
            axolotl_shirt: (model == "axolotl").then(|| SHIRTS[seed as usize % SHIRTS.len()]),
        })
    }
}

/// Shift all the body's pigments together to preserve the contrast of the
/// original gills, spots, belly and tufts against the main skin or fur.
fn body_pigment(name: &str) -> bool {
    matches!(
        name,
        "skin"
            | "skin_light"
            | "blush"
            | "gill"
            | "gill_tip"
            | "wart"
            | "belly"
            | "spots"
            | "crest"
            | "fur"
            | "fur_light"
            | "fur_dark"
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum CharacterTint {
    Fabric([u8; 3]),
    Pigment(i16),
}

impl CharacterTint {
    fn apply(self, original: Color) -> Color {
        match self {
            Self::Fabric([r, g, b]) => Color::srgb_u8(r, g, b),
            Self::Pigment(degrees) => Hsla::from(original).rotate_hue(f32::from(degrees)).into(),
        }
    }
}

/// Garment names are the material slots authored in the character models.
fn fabric_color(role: StaffRole, name: &str) -> Option<[u8; 3]> {
    let (cloth, trim) = match role {
        StaffRole::Janitor => ([22, 134, 130], [170, 231, 198]),
        StaffRole::Technician => ([223, 105, 34], [59, 64, 76]),
        StaffRole::Clerk => ([114, 64, 145], [236, 185, 99]),
        StaffRole::Cook => ([248, 235, 206], [176, 48, 43]),
        StaffRole::Researcher => ([226, 240, 238], [74, 132, 72]),
    };
    match name {
        "apron" | "jacket" | "overalls" | "vest" | "harness" | "satchel" => Some(cloth),
        "rag" | "shirt" | "rib" | "patch" | "towel" | "pocket" | "strap" | "pouch" => Some(trim),
        _ => None,
    }
}

/// Outfit just this instance, once all its mesh, material and skin assets are ready.
pub fn dress_character(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    parents: Query<&ChildOf>,
    outfits: Query<&CharacterOutfit>,
    descendants: Query<&Children>,
    names: Query<&Name>,
    skins: Query<&SkinnedMesh>,
    bindposes: Res<Assets<SkinnedMeshInverseBindposes>>,
    asset_server: Res<AssetServer>,
    mut fabrics: Query<(
        &GltfMaterialName,
        &mut MeshMaterial3d<StandardMaterial>,
        &mut Visibility,
    )>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut swatches: Local<
        HashMap<(CharacterTint, AssetId<StandardMaterial>), Handle<StandardMaterial>>,
    >,
) {
    let Ok(parent) = parents.get(ready.entity) else {
        return;
    };
    let Ok(outfit) = outfits.get(parent.parent()) else {
        return;
    };
    for part in descendants.iter_descendants(ready.entity) {
        let Ok((name, mut material, mut visibility)) = fabrics.get_mut(part) else {
            continue;
        };
        let tint = match outfit {
            CharacterOutfit::Staff { role, .. } => {
                fabric_color(*role, name).map(CharacterTint::Fabric)
            }
            CharacterOutfit::Visitor {
                body_hue_shift,
                axolotl_shirt,
            } => match name.0.as_str() {
                "apron" | "rag" if axolotl_shirt.is_some() => {
                    *visibility = Visibility::Hidden;
                    continue;
                }
                "shirt" => axolotl_shirt.map(CharacterTint::Fabric),
                part if *body_hue_shift != 0 && body_pigment(part) => {
                    Some(CharacterTint::Pigment(*body_hue_shift))
                }
                _ => None,
            },
        };
        let Some(tint) = tint else { continue };
        let key = (tint, material.id());
        let tinted = match swatches.entry(key) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let Some(mut variant) = materials.get(material.id()).cloned() else {
                    continue;
                };
                variant.base_color = tint.apply(variant.base_color);
                entry.insert(materials.add(variant))
            }
        };
        material.0 = tinted.clone();
    }

    let CharacterOutfit::Staff { model, role } = outfit else {
        return;
    };
    let Some((center, radii)) = head_of(model) else {
        return;
    };
    // The octopod's glass dome moves with the breathing harness on its spine.
    let mount = if model == "octopod" { "spine" } else { "head" };
    for skin in descendants
        .iter_descendants(ready.entity)
        .filter_map(|e| skins.get(e).ok())
    {
        let Some(index) = skin
            .joints
            .iter()
            .position(|joint| names.get(*joint).is_ok_and(|name| name.as_str() == mount))
        else {
            continue;
        };
        let Some(bind) = bindposes
            .get(&skin.inverse_bindposes)
            .and_then(|poses| poses.get(index))
        else {
            continue;
        };
        let Some(path) = hat_model(*role) else {
            return;
        };
        let scene = asset_server.load(GltfAssetLabel::Scene(0).from_asset(path));
        commands.spawn((
            WorldAssetRoot(scene),
            Transform::from_matrix(*bind * hat_transform(center, radii).to_matrix()),
            ChildOf(skin.joints[index]),
        ));
        break;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visitor_palettes_vary_within_every_customer_species() {
        let root = content::find_assets_root().unwrap();
        let data = content::load_game_data(&root).unwrap();
        for species in &data.species {
            let shifts: std::collections::HashSet<_> = species
                .names
                .iter()
                .map(|name| {
                    let Some(CharacterOutfit::Visitor {
                        body_hue_shift,
                        axolotl_shirt,
                    }) = CharacterOutfit::visitor(&species.model, name)
                    else {
                        panic!("missing customer palette for {}", species.model);
                    };
                    assert_eq!(axolotl_shirt.is_some(), species.model == "axolotl");
                    body_hue_shift
                })
                .collect();
            assert!(
                shifts.len() > 1,
                "all {} visitors have the same color",
                species.model
            );
        }
    }

    #[test]
    fn hats_fit_each_head() {
        for model in ["axolotl", "toad", "bruiser", "lizard", "octopod", "shaggy"] {
            let (center, radii) = head_of(model).unwrap();
            let hat = hat_transform(center, radii);
            assert!(hat.translation.y > center.y && hat.translation.y < center.y + radii.y);
            assert!((0.7..1.5).contains(&hat.scale.x), "{model}: {}", hat.scale);
        }
        let (c, r) = head_of("bruiser").unwrap();
        assert!(
            hat_transform(c, r).scale.x < 0.8,
            "a small head gets a small hat"
        );
        // Every role that wears a hat wears its own.
        let worn: Vec<_> = StaffRole::ALL.into_iter().filter_map(hat_model).collect();
        let hats: std::collections::HashSet<_> = worn.iter().collect();
        assert_eq!(hats.len(), worn.len());
        for role in StaffRole::ALL {
            assert_ne!(fabric_color(role, "vest"), fabric_color(role, "towel"));
            assert!(fabric_color(role, "skin").is_none());
        }
    }
}
