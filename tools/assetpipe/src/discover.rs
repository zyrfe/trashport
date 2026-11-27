//! Finding source files and stale outputs.
//!
//! Sources live at `assets/blend/<category>/<id>.blend`. Anything whose name
//! starts with `_` or `.` is ignored, as are Blender's `.blend1` backups and
//! anything nested deeper than one level.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// One `.blend` file to export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub category: String,
    pub id: String,
    pub path: PathBuf,
}

impl Source {
    /// `category/id`, the name used in reports and `--only`.
    pub fn name(&self) -> String {
        format!("{}/{}", self.category, self.id)
    }
}

/// What [`discover`] found.
#[derive(Debug, Default)]
pub struct Discovery {
    pub sources: Vec<Source>,
    /// Things worth telling a person about, such as misplaced files.
    pub notes: Vec<String>,
    /// False when `assets/blend` does not exist. Nothing is deleted then.
    pub source_dir_exists: bool,
}

/// Names that are never sources: `_bootstrap`, `_previews`, `.DS_Store`, ...
pub fn is_ignored_name(name: &str) -> bool {
    name.starts_with('_') || name.starts_with('.')
}

fn is_blend(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("blend"))
}

fn sorted_entries(dir: &Path) -> io::Result<Vec<fs::DirEntry>> {
    let mut entries: Vec<fs::DirEntry> = fs::read_dir(dir)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    Ok(entries)
}

/// Lists every source under `blend_dir`, sorted by category then id.
pub fn discover(blend_dir: &Path) -> io::Result<Discovery> {
    let mut found = Discovery::default();
    if !blend_dir.is_dir() {
        return Ok(found);
    }
    found.source_dir_exists = true;
    for entry in sorted_entries(blend_dir)? {
        let path = entry.path();
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            found.notes.push(format!(
                "skipping {} (name is not valid UTF-8)",
                path.display()
            ));
            continue;
        };
        if is_ignored_name(&name) {
            continue;
        }
        if !path.is_dir() {
            if is_blend(&path) {
                found.notes.push(format!(
                    "skipping blend/{name}: sources go in a category folder, blend/<category>/<id>.blend"
                ));
            }
            continue;
        }
        for item in sorted_entries(&path)? {
            let item_path = item.path();
            let Some(file) = item.file_name().to_str().map(str::to_owned) else {
                found.notes.push(format!(
                    "skipping {} (name is not valid UTF-8)",
                    item_path.display()
                ));
                continue;
            };
            if is_ignored_name(&file) {
                continue;
            }
            if item_path.is_dir() {
                if contains_blend(&item_path) {
                    found.notes.push(format!(
                        "skipping blend/{name}/{file}/: sources must sit directly in the category folder"
                    ));
                }
                continue;
            }
            if !is_blend(&item_path) {
                continue;
            }
            let id = item_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_owned();
            if id.is_empty() {
                continue;
            }
            found.sources.push(Source {
                category: name.clone(),
                id,
                path: item_path,
            });
        }
    }
    Ok(found)
}

fn contains_blend(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|e| {
        let p = e.path();
        if p.is_dir() {
            contains_blend(&p)
        } else {
            is_blend(&p)
        }
    })
}

/// File suffixes the pipeline writes into `assets/models/<category>/`.
pub const OUTPUT_SUFFIXES: [&str; 3] = [".glb", ".meta.ron", ".icon.png"];

/// Splits an output file name into its asset id, if it is one of ours.
pub fn output_id(file_name: &str) -> Option<&str> {
    OUTPUT_SUFFIXES
        .iter()
        .find_map(|suffix| file_name.strip_suffix(suffix))
        .filter(|id| !id.is_empty())
}

/// Outputs under `models_dir` whose source no longer exists.
pub fn find_orphans(models_dir: &Path, sources: &[Source]) -> io::Result<Vec<PathBuf>> {
    let live: BTreeSet<(&str, &str)> = sources
        .iter()
        .map(|s| (s.category.as_str(), s.id.as_str()))
        .collect();
    let mut orphans = Vec::new();
    if !models_dir.is_dir() {
        return Ok(orphans);
    }
    for category in sorted_entries(models_dir)? {
        let dir = category.path();
        if !dir.is_dir() {
            continue;
        }
        let Some(category) = category.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        for file in sorted_entries(&dir)? {
            let Some(name) = file.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let Some(id) = output_id(&name) else { continue };
            if file.path().is_file() && !live.contains(&(category.as_str(), id)) {
                orphans.push(file.path());
            }
        }
    }
    Ok(orphans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    fn touch(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"x").unwrap();
    }

    #[test]
    fn discovery_rules() {
        let tmp = TempDir::new("discover");
        let blend = tmp.path().join("blend");
        for f in [
            "props/drink_cabinet.blend",
            "props/crate.blend",
            "props/crate.blend1",
            "props/crate.blend2",
            "props/_wip.blend",
            "props/.hidden.blend",
            "props/notes.txt",
            "props/Shout.BLEND",
            "props/nested/deep.blend",
            "props/_scratch/also_ignored.blend",
            "ships/tug.blend",
            "_bootstrap/make.blend",
            "_previews/crate.blend",
            "loose.blend",
        ] {
            touch(&blend.join(f));
        }
        fs::create_dir_all(blend.join("structures")).unwrap();

        let found = discover(&blend).unwrap();
        let names: Vec<String> = found.sources.iter().map(Source::name).collect();
        assert_eq!(
            names,
            [
                "props/Shout",
                "props/crate",
                "props/drink_cabinet",
                "ships/tug"
            ]
        );
        assert_eq!(found.sources[1].path, blend.join("props/crate.blend"));
        assert!(found.source_dir_exists);
        assert_eq!(found.notes.len(), 2, "{:?}", found.notes);
        assert!(found.notes.iter().any(|n| n.contains("loose.blend")));
        assert!(found.notes.iter().any(|n| n.contains("props/nested")));
    }

    #[test]
    fn missing_source_dir_is_empty_not_an_error() {
        let tmp = TempDir::new("discover-missing");
        let found = discover(&tmp.path().join("blend")).unwrap();
        assert!(found.sources.is_empty());
        assert!(!found.source_dir_exists);
    }

    #[test]
    fn output_names() {
        assert_eq!(output_id("crate.glb"), Some("crate"));
        assert_eq!(output_id("crate.meta.ron"), Some("crate"));
        assert_eq!(output_id("crate.icon.png"), Some("crate"));
        assert_eq!(output_id("crate.png"), None);
        assert_eq!(output_id("README.md"), None);
        assert_eq!(output_id(".glb"), None);
    }

    #[test]
    fn orphans_are_outputs_without_sources() {
        let tmp = TempDir::new("orphans");
        let models = tmp.path().join("models");
        for f in [
            "props/crate.glb",
            "props/crate.meta.ron",
            "props/crate.icon.png",
            "props/gone.glb",
            "props/gone.meta.ron",
            "props/README.md",
            "ships/tug.glb",
            "old_category/thing.glb",
        ] {
            touch(&models.join(f));
        }
        let sources = vec![
            Source {
                category: "props".into(),
                id: "crate".into(),
                path: PathBuf::new(),
            },
            Source {
                category: "ships".into(),
                id: "tug".into(),
                path: PathBuf::new(),
            },
        ];
        let orphans = find_orphans(&models, &sources).unwrap();
        let rel: Vec<String> = orphans
            .iter()
            .map(|p| {
                p.strip_prefix(&models)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert_eq!(
            rel,
            [
                "old_category/thing.glb",
                "props/gone.glb",
                "props/gone.meta.ron"
            ]
        );
    }
}
