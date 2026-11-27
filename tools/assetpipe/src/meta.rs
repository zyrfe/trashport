//! The `<id>.meta.ron` sidecar the simulation reads instead of the glTF, and
//! the conversion from Blender space into Bevy space.
//!
//! Blender is Z up with the model's front facing -Y. Bevy is Y up and
//! right-handed, and the glTF exporter maps a Blender point (x, y, z) to
//! (x, z, -y), so a model's front ends up facing +Z. Everything in the sidecar
//! is in Bevy space, in metres.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::fmt::Write as _;

/// The sidecar. Field names and shapes are a contract with the game's reader.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub id: String,
    pub category: String,
    pub bounds: Bounds,
    pub sockets: BTreeMap<String, Socket>,
    pub animations: Vec<String>,
    pub triangles: u32,
}

/// Axis-aligned box around the exported meshes, modifiers applied.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// An interaction point from a `socket.<name>` empty.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Socket {
    pub translation: [f32; 3],
    /// Rotation about +Y in radians, in (-pi, pi]. Zero faces +Z, the model's front.
    pub yaw: f32,
}

impl Meta {
    /// Formats the sidecar in the layout documented in the asset contract.
    /// Parses back with `ron::from_str::<Meta>`.
    pub fn to_ron(&self) -> String {
        let mut out = String::from("(\n");
        let _ = writeln!(out, "    id: {},", ron_string(&self.id));
        let _ = writeln!(out, "    category: {},", ron_string(&self.category));
        let _ = writeln!(
            out,
            "    bounds: (min: {}, max: {}),",
            ron_vec3(self.bounds.min),
            ron_vec3(self.bounds.max)
        );
        match self.sockets.len() {
            0 => out.push_str("    sockets: {},\n"),
            1 => {
                let (name, socket) = self.sockets.iter().next().expect("one socket");
                let _ = writeln!(
                    out,
                    "    sockets: {{ {}: {} }},",
                    ron_string(name),
                    ron_socket(socket)
                );
            }
            _ => {
                out.push_str("    sockets: {\n");
                for (name, socket) in &self.sockets {
                    let _ = writeln!(out, "        {}: {},", ron_string(name), ron_socket(socket));
                }
                out.push_str("    },\n");
            }
        }
        let animations: Vec<String> = self.animations.iter().map(|a| ron_string(a)).collect();
        let _ = writeln!(out, "    animations: [{}],", animations.join(", "));
        let _ = writeln!(out, "    triangles: {},", self.triangles);
        out.push_str(")\n");
        out
    }

    pub fn from_ron(text: &str) -> Result<Meta, ron::error::SpannedError> {
        ron::from_str(text)
    }
}

fn ron_string(s: &str) -> String {
    ron::to_string(s).expect("strings always serialize")
}

fn ron_f32(v: f32) -> String {
    ron::to_string(&v).expect("floats always serialize")
}

fn ron_vec3(v: [f32; 3]) -> String {
    format!("({}, {}, {})", ron_f32(v[0]), ron_f32(v[1]), ron_f32(v[2]))
}

fn ron_socket(s: &Socket) -> String {
    format!(
        "(translation: {}, yaw: {})",
        ron_vec3(s.translation),
        ron_f32(s.yaw)
    )
}

/// Blender (x, y, z) to Bevy (x, z, -y).
pub fn blender_to_bevy(p: [f64; 3]) -> [f64; 3] {
    [p[0], p[2], -p[1]]
}

/// Rounds to 0.1 mm (or 0.0001 rad) so sidecars stay stable and readable,
/// and turns -0.0 into 0.0.
pub fn tidy(v: f64) -> f32 {
    let r = (v * 10_000.0).round() / 10_000.0;
    if r == 0.0 || !r.is_finite() {
        0.0
    } else {
        r as f32
    }
}

fn tidy3(v: [f64; 3]) -> [f32; 3] {
    [tidy(v[0]), tidy(v[1]), tidy(v[2])]
}

/// Converts a Blender-space box to a Bevy-space box.
pub fn bounds_from_blender(min: [f64; 3], max: [f64; 3]) -> Bounds {
    let a = blender_to_bevy(min);
    let b = blender_to_bevy(max);
    let lo = [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])];
    let hi = [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])];
    Bounds {
        min: tidy3(lo),
        max: tidy3(hi),
    }
}

/// Converts a socket empty's Blender world matrix (row-major, as mathutils
/// prints it) to a Bevy translation and yaw. The flag is false when the
/// empty's front points straight up or down, where yaw has no meaning (yaw is
/// then 0).
pub fn socket_from_blender(m: &[[f64; 4]; 4]) -> (Socket, bool) {
    let translation = blender_to_bevy([m[0][3], m[1][3], m[2][3]]);
    // The empty's local -Y axis is its front, the same convention as models.
    let front = blender_to_bevy([-m[0][1], -m[1][1], -m[2][1]]);
    let horizontal = (front[0] * front[0] + front[2] * front[2]).sqrt();
    let length = (horizontal * horizontal + front[1] * front[1]).sqrt();
    let defined = length > 1e-9 && horizontal / length > 1e-3;
    let mut yaw = if defined {
        front[0].atan2(front[2])
    } else {
        0.0
    };
    if yaw <= -PI + 1e-6 {
        yaw += 2.0 * PI;
    }
    (
        Socket {
            translation: tidy3(translation),
            yaw: tidy(yaw),
        },
        defined,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Meta {
        let mut sockets = BTreeMap::new();
        sockets.insert(
            "use".to_string(),
            Socket {
                translation: [0.0, 0.0, 0.8],
                yaw: 0.0,
            },
        );
        Meta {
            id: "drink_cabinet".into(),
            category: "props".into(),
            bounds: Bounds {
                min: [-0.5, 0.0, -0.5],
                max: [0.5, 2.0, 0.5],
            },
            sockets,
            animations: vec!["Idle".into(), "Walk".into()],
            triangles: 1234,
        }
    }

    #[test]
    fn sidecar_matches_documented_layout() {
        let expected = r#"(
    id: "drink_cabinet",
    category: "props",
    bounds: (min: (-0.5, 0.0, -0.5), max: (0.5, 2.0, 0.5)),
    sockets: { "use": (translation: (0.0, 0.0, 0.8), yaw: 0.0) },
    animations: ["Idle", "Walk"],
    triangles: 1234,
)
"#;
        assert_eq!(example().to_ron(), expected);
    }

    #[test]
    fn sidecar_round_trips() {
        let meta = example();
        assert_eq!(Meta::from_ron(&meta.to_ron()).unwrap(), meta);
    }

    #[test]
    fn empty_and_many_sockets_round_trip() {
        let mut meta = example();
        meta.sockets.clear();
        meta.animations.clear();
        let text = meta.to_ron();
        assert!(text.contains("    sockets: {},\n"), "{text}");
        assert!(text.contains("    animations: [],\n"), "{text}");
        assert_eq!(Meta::from_ron(&text).unwrap(), meta);

        meta.sockets.insert(
            "fuel".into(),
            Socket {
                translation: [1.25, 0.0, -3.0],
                yaw: -1.25,
            },
        );
        meta.sockets.insert(
            "ramp \"b\"".into(),
            Socket {
                translation: [0.0, 0.1, 0.0],
                yaw: 3.0,
            },
        );
        let text = meta.to_ron();
        assert_eq!(Meta::from_ron(&text).unwrap(), meta);
    }

    #[test]
    fn sidecar_parses_as_plain_ron_struct() {
        // The reader may use its own types; check the generic structure too.
        let value: ron::Value = ron::from_str(&example().to_ron()).unwrap();
        let ron::Value::Map(map) = value else {
            panic!("expected a struct-like map")
        };
        let keys: Vec<String> = map
            .keys()
            .map(|k| match k {
                ron::Value::String(s) => s.clone(),
                other => format!("{other:?}"),
            })
            .collect();
        for field in [
            "id",
            "category",
            "bounds",
            "sockets",
            "animations",
            "triangles",
        ] {
            assert!(
                keys.iter().any(|k| k == field),
                "missing {field} in {keys:?}"
            );
        }
    }

    #[test]
    fn axis_conversion() {
        assert_eq!(blender_to_bevy([1.0, 2.0, 3.0]), [1.0, 3.0, -2.0]);
        // A box 1 x 1 x 2 standing on the floor, front at Blender -Y.
        let b = bounds_from_blender([-0.5, -0.5, 0.0], [0.5, 0.5, 2.0]);
        assert_eq!(
            b,
            Bounds {
                min: [-0.5, 0.0, -0.5],
                max: [0.5, 2.0, 0.5]
            }
        );
        // Asymmetric: deep at the back (+Y in Blender) means -Z in Bevy.
        let b = bounds_from_blender([0.0, -0.25, 0.0], [1.0, 2.0, 1.0]);
        assert_eq!(
            b,
            Bounds {
                min: [0.0, 0.0, -2.0],
                max: [1.0, 1.0, 0.25]
            }
        );
    }

    fn rot_z(deg: f64, t: [f64; 3]) -> [[f64; 4]; 4] {
        let (s, c) = deg.to_radians().sin_cos();
        [
            [c, -s, 0.0, t[0]],
            [s, c, 0.0, t[1]],
            [0.0, 0.0, 1.0, t[2]],
            [0.0, 0.0, 0.0, 1.0],
        ]
    }

    #[test]
    fn socket_translation_and_yaw() {
        // In front of the model (Blender -Y), facing the same way as the model.
        let (s, ok) = socket_from_blender(&rot_z(0.0, [0.0, -0.8, 0.0]));
        assert!(ok);
        assert_eq!(
            s,
            Socket {
                translation: [0.0, 0.0, 0.8],
                yaw: 0.0
            }
        );
        // Turning counter-clockwise about Blender Z is the same turn about Bevy Y.
        let (s, _) = socket_from_blender(&rot_z(90.0, [0.0, -0.8, 0.5]));
        assert_eq!(s.translation, [0.0, 0.5, 0.8]);
        assert!(
            (s.yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-4,
            "{}",
            s.yaw
        );
        let (s, _) = socket_from_blender(&rot_z(-45.0, [0.0; 3]));
        assert!(
            (s.yaw + std::f32::consts::FRAC_PI_4).abs() < 1e-4,
            "{}",
            s.yaw
        );
        // Facing backwards is +pi, never -pi.
        let (s, _) = socket_from_blender(&rot_z(180.0, [0.0; 3]));
        assert!((s.yaw - std::f32::consts::PI).abs() < 1e-3, "{}", s.yaw);
        assert!(s.yaw > 0.0);
    }

    #[test]
    fn socket_pointing_up_has_no_yaw() {
        // Rotated 90 degrees about X: local -Y now points down -Z.
        let m = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, -1.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        let (s, ok) = socket_from_blender(&m);
        assert!(!ok);
        assert_eq!(s.yaw, 0.0);
    }

    #[test]
    fn tidy_rounds_and_clears_negative_zero() {
        assert_eq!(tidy(-0.0).to_bits(), 0.0f32.to_bits());
        assert_eq!(tidy(-0.00001).to_bits(), 0.0f32.to_bits());
        assert_eq!(tidy(0.800000011920929), 0.8);
        assert_eq!(tidy(1.70000004768), 1.7);
    }
}
