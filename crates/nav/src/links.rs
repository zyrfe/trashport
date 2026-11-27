//! The public view of links: what a walker crosses on a step between two
//! tiles that are not grid neighbours.

use bevy::prelude::*;
use protocol::build::StairsLayout;
use protocol::coords::TilePos;

use crate::NavGrid;
use crate::map::{LINKED, NavLink};

/// What a link is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LinkKind {
    /// Stairs. Walk the straight line from [`LinkStep::start`] to
    /// [`LinkStep::end`] at the height [`LinkStep::height_at`] gives.
    Stairs,
    /// Any other link. Walk straight from start to end.
    Other,
}

/// A step across a link, in the direction it was asked for.
///
/// For stairs, `start` is the centre of the tile the walker steps from and
/// `end` the centre of the tile it steps to, each on its own floor. Going up,
/// that is the entry tile then the landing; going down, the other way round.
/// The surface is flat for the first half tile from the entry, rises
/// linearly over the stair tiles, and is flat for the last half tile to the
/// landing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkStep {
    pub kind: LinkKind,
    pub from: TilePos,
    pub to: TilePos,
    /// The centre of `from` on its floor, where the crossing starts.
    pub start: Vec3,
    /// The centre of `to` on its floor, where the crossing ends.
    pub end: Vec3,
    /// Walking distance from `start` to `end`, in metres.
    pub length: f32,
    /// Route cost of the step, in the units of [`crate::STEP_COST`].
    pub cost: u32,
    /// The stairs object and its layout, for [`LinkKind::Stairs`].
    pub stairs: Option<(Entity, StairsLayout)>,
}

impl LinkStep {
    fn new(link: &NavLink, forward: bool) -> Self {
        let (from, to) = if forward {
            (link.a, link.b)
        } else {
            (link.b, link.a)
        };
        let (start, end) = (from.center(), to.center());
        Self {
            kind: if link.stairs.is_some() {
                LinkKind::Stairs
            } else {
                LinkKind::Other
            },
            from,
            to,
            start,
            end,
            length: link
                .stairs
                .map_or_else(|| start.distance(end), |(_, layout)| layout.walk_length()),
            cost: link.cost,
            stairs: link.stairs,
        }
    }

    pub fn is_stairs(&self) -> bool {
        self.kind == LinkKind::Stairs
    }

    /// The stairs object this step climbs or descends.
    pub fn stairs_entity(&self) -> Option<Entity> {
        self.stairs.map(|(entity, _)| entity)
    }

    /// Whether the step goes up a level.
    pub fn is_up(&self) -> bool {
        self.to.level > self.from.level
    }

    /// Height of the walking surface at `point`, which should lie on the
    /// line from `start` to `end`. Stairs follow their profile; other links
    /// rise evenly.
    pub fn height_at(&self, point: Vec3) -> f32 {
        if let Some((_, layout)) = self.stairs {
            return layout.height_at(point);
        }
        let flat = Vec2::new(self.end.x - self.start.x, self.end.z - self.start.z);
        let along = Vec2::new(point.x - self.start.x, point.z - self.start.z);
        let t = if flat.length_squared() > 0.0 {
            (along.dot(flat) / flat.length_squared()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.start.y + (self.end.y - self.start.y) * t
    }

    /// The point a fraction `t` (0 to 1) of the way along, by horizontal
    /// distance, at the height of the surface there.
    pub fn point_at(&self, t: f32) -> Vec3 {
        let mut point = self.start.lerp(self.end, t.clamp(0.0, 1.0));
        point.y = self.height_at(point);
        point
    }
}

impl NavGrid {
    /// The link a step from `from` to `to` crosses, if the two tiles are the
    /// ends of one; `None` for grid steps and anything else. Answers whether
    /// or not the link can be used right now; [`NavGrid::can_step`] says
    /// that.
    pub fn link_step(&self, from: TilePos, to: TilePos) -> Option<LinkStep> {
        let i = self.dims.try_index(from)?;
        if self.flags[i] & LINKED == 0 {
            return None;
        }
        self.links.list.iter().find_map(|link| {
            if link.a == from && link.b == to {
                Some(LinkStep::new(link, true))
            } else if link.b == from && link.a == to {
                Some(LinkStep::new(link, false))
            } else {
                None
            }
        })
    }

    /// Every link once, from its lower end to its upper end (stairs: from
    /// the entry to the landing).
    pub fn links(&self) -> impl Iterator<Item = LinkStep> + '_ {
        self.links
            .list
            .iter()
            .map(|link| LinkStep::new(link, link.a.level <= link.b.level))
    }

    /// The link made by a stairs object, from its entry up to its landing.
    /// For wide stairs, the link of column 0; see [`NavGrid::stairs_links`].
    pub fn stairs_link(&self, stairs: Entity) -> Option<LinkStep> {
        self.stairs_links(stairs).next()
    }

    /// Every link made by a stairs object, one per column, column 0 first,
    /// each from its entry up to its landing. The layout in each is that
    /// column's, one tile wide.
    pub fn stairs_links(&self, stairs: Entity) -> impl Iterator<Item = LinkStep> + '_ {
        self.links
            .list
            .iter()
            .filter(move |link| link.stairs.is_some_and(|(entity, _)| entity == stairs))
            .map(|link| LinkStep::new(link, true))
    }
}
