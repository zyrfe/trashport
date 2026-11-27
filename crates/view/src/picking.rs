//! Boxes that the select tool can hit with the cursor ray. The drawing code
//! puts a [`Pickable3d`] on every replicated entity it draws, sized from the
//! model's bounds, and selection tests the cursor ray against them.

use bevy::prelude::*;

/// What a pickable entity is, so tools can prefer some over others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PickKind {
    Object,
    Ship,
    Peon,
}

/// A box in the entity's local space (before its `Transform`) that the
/// cursor can hit.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Pickable3d {
    pub min: Vec3,
    pub max: Vec3,
    pub kind: PickKind,
    /// False while the thing is not drawn, such as a ship still inbound.
    pub enabled: bool,
}

impl Pickable3d {
    pub fn new(min: Vec3, max: Vec3, kind: PickKind) -> Self {
        Self {
            min,
            max,
            kind,
            enabled: true,
        }
    }

    /// Distance along `ray` to where it enters the box placed by `transform`.
    pub fn hit(&self, transform: &Transform, ray: Ray3d) -> Option<f32> {
        if !self.enabled {
            return None;
        }
        let inverse = transform.compute_affine().inverse();
        let origin = inverse.transform_point3(ray.origin);
        let direction = inverse.transform_vector3(*ray.direction);
        ray_box(origin, direction, self.min, self.max)
    }

    /// The box's centre in world space.
    pub fn world_center(&self, transform: &Transform) -> Vec3 {
        transform.transform_point((self.min + self.max) * 0.5)
    }
}

/// Slab test. Returns the entry distance, or 0 if the origin is inside.
pub fn ray_box(origin: Vec3, direction: Vec3, min: Vec3, max: Vec3) -> Option<f32> {
    let mut near = f32::NEG_INFINITY;
    let mut far = f32::INFINITY;
    for axis in 0..3 {
        let (o, d) = (origin[axis], direction[axis]);
        if d.abs() < 1e-9 {
            if o < min[axis] || o > max[axis] {
                return None;
            }
            continue;
        }
        let (mut t0, mut t1) = ((min[axis] - o) / d, (max[axis] - o) / d);
        if t0 > t1 {
            std::mem::swap(&mut t0, &mut t1);
        }
        near = near.max(t0);
        far = far.min(t1);
        if near > far {
            return None;
        }
    }
    (far >= 0.0).then_some(near.max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rays_hit_rotated_boxes() {
        let pick = Pickable3d::new(
            Vec3::new(-1.0, 0.0, -0.2),
            Vec3::new(1.0, 2.0, 0.2),
            PickKind::Object,
        );
        let down = |x: f32, z: f32| Ray3d::new(Vec3::new(x, 10.0, z), Dir3::NEG_Y);
        let plain = Transform::from_xyz(5.0, 0.0, 5.0);
        assert_eq!(pick.hit(&plain, down(5.8, 5.0)), Some(8.0));
        assert_eq!(pick.hit(&plain, down(5.0, 5.5)), None);
        // A quarter turn swaps the long axis onto Z.
        let turned = plain.with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
        assert_eq!(pick.hit(&turned, down(5.8, 5.0)), None);
        assert!(pick.hit(&turned, down(5.0, 5.8)).is_some());
    }
}
