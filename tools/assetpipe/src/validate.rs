//! Checks on an exported asset that need only its sidecar and its category.
//! The export script checks the things that need the Blender scene.
//! Everything here is a warning; nothing fails an export.

use crate::meta::Meta;

/// The categories the game knows about.
pub const CATEGORIES: [&str; 4] = ["props", "structures", "ships", "characters"];

/// Triangle budget per category, after modifiers.
pub fn triangle_budget(category: &str) -> Option<u32> {
    match category {
        "props" | "structures" => Some(5_000),
        "characters" => Some(8_000),
        "ships" => Some(20_000),
        _ => None,
    }
}

/// Animations every asset in a category must have.
pub fn required_animations(category: &str) -> &'static [&'static str] {
    match category {
        "characters" => &["Idle", "Walk"],
        _ => &[],
    }
}

/// Categories that get a build-menu icon.
pub fn wants_icon(category: &str) -> bool {
    matches!(category, "props" | "structures" | "ships")
}

/// How far the lowest point may sit from the origin before we complain.
pub const FLOOR_TOLERANCE: f32 = 0.05;

pub fn check(meta: &Meta) -> Vec<String> {
    let mut warnings = Vec::new();

    if !meta
        .id
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        warnings.push(format!(
            "asset id '{}' should use only lowercase letters, digits and underscores",
            meta.id
        ));
    }

    if let Some(budget) = triangle_budget(&meta.category)
        && meta.triangles > budget
    {
        warnings.push(format!(
            "{} triangles is over the {} budget of {budget}",
            meta.triangles, meta.category
        ));
    }

    let floor = meta.bounds.min[1];
    if floor.abs() > FLOOR_TOLERANCE {
        let side = if floor > 0.0 { "above" } else { "below" };
        warnings.push(format!(
            "origin is not at floor level: the lowest point is {:.2} m {side} the origin",
            floor.abs()
        ));
    }

    // The origin should sit at the centre of the footprint. Allow some slack
    // for asymmetric models; flag only clear misses.
    let mut off = [0.0f32; 2];
    let mut flagged = false;
    for (i, axis) in [0usize, 2].into_iter().enumerate() {
        let (lo, hi) = (meta.bounds.min[axis], meta.bounds.max[axis]);
        let centre = (lo + hi) / 2.0;
        off[i] = centre;
        if centre.abs() > (0.25 * (hi - lo)).max(0.1) {
            flagged = true;
        }
    }
    if flagged {
        warnings.push(format!(
            "origin is {:.2} m (x) and {:.2} m (z) from the centre of the footprint",
            off[0], off[1]
        ));
    }

    for name in required_animations(&meta.category) {
        if !meta.animations.iter().any(|a| a == name) {
            warnings.push(format!(
                "{} need an `{name}` action, and this one has none",
                meta.category
            ));
        }
    }

    warnings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::Bounds;
    use std::collections::BTreeMap;

    fn meta(category: &str) -> Meta {
        Meta {
            id: "thing".into(),
            category: category.into(),
            bounds: Bounds {
                min: [-0.5, 0.0, -0.5],
                max: [0.5, 1.0, 0.5],
            },
            sockets: BTreeMap::new(),
            animations: vec![],
            triangles: 100,
        }
    }

    #[test]
    fn clean_prop_has_no_warnings() {
        assert!(check(&meta("props")).is_empty());
    }

    #[test]
    fn budgets() {
        let mut m = meta("props");
        m.triangles = 5_000;
        assert!(check(&m).is_empty());
        m.triangles = 5_001;
        assert_eq!(
            check(&m),
            ["5001 triangles is over the props budget of 5000"]
        );
        m.category = "ships".into();
        assert!(check(&m).is_empty());
        m.triangles = 20_001;
        assert_eq!(check(&m).len(), 1);
        m.category = "unknown".into();
        assert!(check(&m).is_empty());
        assert_eq!(triangle_budget("structures"), Some(5_000));
        assert_eq!(triangle_budget("characters"), Some(8_000));
    }

    #[test]
    fn characters_need_idle_and_walk() {
        let mut m = meta("characters");
        let w = check(&m);
        assert_eq!(w.len(), 2, "{w:?}");
        assert!(w[0].contains("`Idle`") && w[1].contains("`Walk`"));
        m.animations = vec!["Idle".into(), "Walk".into(), "Wave".into()];
        assert!(check(&m).is_empty());
        let mut prop = meta("props");
        prop.animations.clear();
        assert!(check(&prop).is_empty(), "props need no animations");
    }

    #[test]
    fn floor_and_centre() {
        let mut m = meta("props");
        m.bounds.min[1] = 0.04;
        assert!(check(&m).is_empty(), "within tolerance");
        m.bounds.min[1] = 0.75;
        assert_eq!(
            check(&m),
            ["origin is not at floor level: the lowest point is 0.75 m above the origin"]
        );
        m.bounds.min[1] = -1.0;
        assert!(check(&m)[0].contains("1.00 m below"));

        let mut m = meta("props");
        m.bounds = Bounds {
            min: [0.0, 0.0, -0.5],
            max: [1.0, 1.0, 0.5],
        };
        assert_eq!(
            check(&m),
            ["origin is 0.50 m (x) and 0.00 m (z) from the centre of the footprint"]
        );
        // A big ship slightly off-centre is fine.
        m.bounds = Bounds {
            min: [-9.0, 0.0, -20.0],
            max: [10.0, 5.0, 21.0],
        };
        assert!(check(&m).is_empty());
    }

    #[test]
    fn id_style() {
        let mut m = meta("props");
        m.id = "Drink Cabinet".into();
        assert_eq!(check(&m).len(), 1);
    }
}
