//! Animated characters: one shared glTF scene and animation graph per model,
//! instanced for every character that uses it, playing `Idle`, `Walk`,
//! `Sit`, `Eat` or `Work` with a short cross-fade. A clip a model lacks
//! falls back to `Idle`.
//!
//! To animate a character, attach its model with
//! [`ModelSpawner::attach_character`](crate::ModelSpawner::attach_character)
//! and keep a [`Gait`] on the same entity up to date.
//!
//! Each character is its own scene instance with its own animation player;
//! the graph and clips are shared per model. Players of characters that are
//! hidden (an upper level, a ship's crew aboard) are not driven.

use std::collections::HashMap;
use std::time::Duration;

use bevy::prelude::*;
use bevy::world_serialization::{WorldAsset, WorldInstanceReady};

/// Cross-fade between idle and walk.
pub const BLEND: Duration = Duration::from_millis(220);
/// Ground speed in metres per second at which `Walk` plays at its authored rate.
pub const WALK_SPEED_AT_RATE_ONE: f32 = 1.3;

/// How a character should move its legs. Set by whoever draws the character.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Gait {
    pub walking: bool,
    /// Ground speed in metres per second, used to match the stride.
    pub speed: f32,
    /// What it does while not walking.
    pub action: Action,
}

/// What a character does standing still.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Action {
    #[default]
    Idle,
    /// Seated: the character's origin is the seat.
    Sit,
    /// Seated and eating.
    Eat,
    /// Busy with the hands: serving, cooking, cleaning, repairing.
    Work,
}

/// The clip a character plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Clip {
    Idle,
    Walk,
    Sit,
    Eat,
    Work,
}

/// The shared assets of each character model.
#[derive(Resource, Default)]
pub struct CharacterLibrary {
    entries: HashMap<String, CharacterEntry>,
}

struct CharacterEntry {
    gltf: Handle<Gltf>,
    scene: Handle<WorldAsset>,
    clips: Option<CharacterClips>,
}

/// The animation graph of one character model.
#[derive(Clone, Debug)]
pub struct CharacterClips {
    pub graph: Handle<AnimationGraph>,
    pub idle: Option<AnimationNodeIndex>,
    pub walk: Option<AnimationNodeIndex>,
    pub sit: Option<AnimationNodeIndex>,
    pub eat: Option<AnimationNodeIndex>,
    pub work: Option<AnimationNodeIndex>,
}

impl CharacterClips {
    pub fn node(&self, clip: Clip) -> Option<AnimationNodeIndex> {
        match clip {
            Clip::Idle => self.idle,
            Clip::Walk => self.walk,
            Clip::Sit => self.sit,
            Clip::Eat => self.eat,
            Clip::Work => self.work,
        }
    }

    /// The clip to play for a gait, falling back to `Idle` (and `Eat` to
    /// `Sit`) when the model lacks it.
    pub fn choose(&self, gait: &Gait) -> Clip {
        let wanted = if gait.walking {
            Clip::Walk
        } else {
            match gait.action {
                Action::Idle => Clip::Idle,
                Action::Sit => Clip::Sit,
                Action::Eat => Clip::Eat,
                Action::Work => Clip::Work,
            }
        };
        if self.node(wanted).is_some() {
            wanted
        } else if wanted == Clip::Eat && self.sit.is_some() {
            Clip::Sit
        } else {
            Clip::Idle
        }
    }
}

impl CharacterLibrary {
    /// The scene to instance for `model_path`, loading it on first use.
    pub fn scene(&mut self, asset_server: &AssetServer, model_path: &str) -> Handle<WorldAsset> {
        self.entries
            .entry(model_path.to_owned())
            .or_insert_with(|| CharacterEntry {
                gltf: asset_server.load(model_path.to_owned()),
                scene: asset_server
                    .load(GltfAssetLabel::Scene(0).from_asset(model_path.to_owned())),
                clips: None,
            })
            .scene
            .clone()
    }

    pub fn clips(&self, model_path: &str) -> Option<&CharacterClips> {
        self.entries.get(model_path)?.clips.as_ref()
    }

    /// Number of distinct character models loaded.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// On the child that holds a character's model instance.
#[derive(Component, Debug)]
pub struct CharacterRig {
    pub model: String,
    /// The entity with the `AnimationPlayer`, once the instance is linked.
    pub player: Option<Entity>,
    instance_ready: bool,
    playing: Option<Clip>,
    /// Where in the loop this character starts, so a crowd is not in step.
    phase: f32,
}

impl CharacterRig {
    pub fn new(model: impl Into<String>, phase: f32) -> Self {
        Self {
            model: model.into(),
            player: None,
            instance_ready: false,
            playing: None,
            phase,
        }
    }

    /// Whether the walk animation is playing, once linked.
    pub fn walking(&self) -> Option<bool> {
        self.playing.map(|clip| clip == Clip::Walk)
    }

    /// The clip playing, once linked.
    pub fn clip(&self) -> Option<Clip> {
        self.playing
    }

    /// Whether the instance has spawned and its player is linked.
    pub fn is_linked(&self) -> bool {
        self.player.is_some()
    }
}

/// Builds the animation graph of each model once its glTF has loaded.
pub(crate) fn build_graphs(
    mut library: ResMut<CharacterLibrary>,
    gltfs: Res<Assets<Gltf>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
) {
    for (path, entry) in &mut library.entries {
        if entry.clips.is_some() {
            continue;
        }
        let Some(gltf) = gltfs.get(&entry.gltf) else {
            continue;
        };
        let mut graph = AnimationGraph::new();
        let root = graph.root;
        let mut add = |name: &str| {
            gltf.named_animations
                .get(name)
                .map(|clip| graph.add_clip(clip.clone(), 1.0, root))
        };
        let idle = add("Idle");
        let walk = add("Walk");
        let sit = add("Sit");
        let eat = add("Eat");
        let work = add("Work");
        if idle.is_none() || walk.is_none() {
            warn!("character `{path}` lacks an Idle or Walk animation");
        }
        entry.clips = Some(CharacterClips {
            graph: graphs.add(graph),
            idle,
            walk,
            sit,
            eat,
            work,
        });
    }
}

pub(crate) fn mark_instance_ready(
    ready: On<WorldInstanceReady>,
    mut rigs: Query<&mut CharacterRig>,
) {
    if let Ok(mut rig) = rigs.get_mut(ready.entity) {
        rig.instance_ready = true;
    }
}

/// Connects each new instance's animation player to the model's graph.
pub(crate) fn link_rigs(
    mut commands: Commands,
    library: Res<CharacterLibrary>,
    mut rigs: Query<(Entity, &mut CharacterRig)>,
    children: Query<&Children>,
    players: Query<(), With<AnimationPlayer>>,
) {
    for (entity, mut rig) in &mut rigs {
        if rig.player.is_some() || !rig.instance_ready {
            continue;
        }
        let Some(clips) = library.clips(&rig.model) else {
            continue;
        };
        let Some(player) = children
            .iter_descendants(entity)
            .find(|child| players.contains(*child))
        else {
            // A model without a skeleton: nothing to animate.
            rig.instance_ready = false;
            continue;
        };
        commands.entity(player).insert((
            AnimationGraphHandle(clips.graph.clone()),
            AnimationTransitions::new(),
        ));
        rig.player = Some(player);
    }
}

/// Plays the clip each rig's owner's [`Gait`] asks for, cross-fading.
pub(crate) fn drive_rigs(
    library: Res<CharacterLibrary>,
    mut rigs: Query<(&mut CharacterRig, &ChildOf, &InheritedVisibility)>,
    gaits: Query<&Gait>,
    mut players: Query<(&mut AnimationPlayer, &mut AnimationTransitions)>,
) {
    for (mut rig, child_of, shown) in &mut rigs {
        // Characters nobody can see keep their pose until they show again.
        if !shown.get() && rig.playing.is_some() {
            continue;
        }
        let Some(player_entity) = rig.player else {
            continue;
        };
        let Some(clips) = library.clips(&rig.model) else {
            continue;
        };
        let Ok((mut player, mut transitions)) = players.get_mut(player_entity) else {
            continue;
        };
        let gait = gaits.get(child_of.parent()).copied().unwrap_or_default();
        let clip = clips.choose(&gait);
        let walking = clip == Clip::Walk;
        if rig.playing != Some(clip) {
            let Some(node) = clips.node(clip) else { continue };
            let first = rig.playing.is_none();
            let blend = if first { Duration::ZERO } else { BLEND };
            let active = transitions.play(&mut player, node, blend).repeat();
            // Start somewhere in the loop so a crowd does not move in step.
            let length = if walking { 1.0 } else { 2.0 };
            active.seek_to(rig.phase * length);
            rig.playing = Some(clip);
        }
        if walking && let Some(node) = clips.walk {
            let rate = (gait.speed / WALK_SPEED_AT_RATE_ONE).clamp(0.5, 3.5);
            if let Some(active) = player.animation_mut(node)
                && (active.speed() - rate).abs() > 0.02
            {
                active.set_speed(rate);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_clips_fall_back_to_idle() {
        let node = |i: u32| Some(AnimationNodeIndex::new(i as usize));
        let full = CharacterClips {
            graph: Handle::default(),
            idle: node(1),
            walk: node(2),
            sit: node(3),
            eat: node(4),
            work: node(5),
        };
        let gait = |action| Gait {
            walking: false,
            speed: 0.0,
            action,
        };
        assert_eq!(full.choose(&gait(Action::Eat)), Clip::Eat);
        assert_eq!(
            full.choose(&Gait {
                walking: true,
                ..gait(Action::Sit)
            }),
            Clip::Walk
        );
        let old = CharacterClips {
            sit: None,
            eat: None,
            work: None,
            ..full.clone()
        };
        assert_eq!(old.choose(&gait(Action::Eat)), Clip::Idle);
        assert_eq!(old.choose(&gait(Action::Work)), Clip::Idle);
        let no_eat = CharacterClips {
            eat: None,
            ..full
        };
        assert_eq!(no_eat.choose(&gait(Action::Eat)), Clip::Sit);
    }
}
