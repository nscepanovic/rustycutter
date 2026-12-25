//! Projects on disk: one folder per project under ~/Movies/Rusty Cutter, holding
//! `project.rustycutter` (JSON) and the project's recordings.

use crate::model::{MediaItem, MediaKind, Project, TrackKind};
use crate::recorder::recordings_dir;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const FILE: &str = "project.rustycutter";

#[derive(Clone)]
pub struct ProjectInfo {
    pub name: String,
    pub dir: PathBuf,
    pub modified: SystemTime,
    pub clips: usize,
    pub duration: f64,
    /// Media to take a cover picture from.
    pub cover: Option<MediaItem>,
}

pub fn root() -> PathBuf {
    recordings_dir()
}

/// The app was called Cutframe before: move its projects and speech models
/// to the new folders once, and rename the project files.
pub fn move_old_data() {
    move_old_data_in(&PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())));
}

pub fn move_old_data_in(home: &Path) {
    let root = home.join("Movies/Rusty Cutter");
    let pairs = [
        (home.join("Movies/Cutframe"), root.clone()),
        (home.join("Library/Application Support/Cutframe"), home.join("Library/Application Support/Rusty Cutter")),
    ];
    for (old, new) in pairs {
        if old.is_dir() && !new.exists() {
            let _ = std::fs::rename(&old, &new);
        }
    }
    let Ok(rd) = std::fs::read_dir(&root) else { return };
    for e in rd.flatten() {
        let old = e.path().join("project.cutframe");
        let new = e.path().join(FILE);
        if old.exists() && !new.exists() {
            let _ = std::fs::rename(old, new);
        }
    }
}

/// All projects, newest first.
pub fn list() -> Vec<ProjectInfo> {
    let Ok(rd) = std::fs::read_dir(root()) else { return vec![] };
    let mut out: Vec<ProjectInfo> = rd
        .flatten()
        .filter_map(|e| {
            let dir = e.path();
            let file = dir.join(FILE);
            let modified = std::fs::metadata(&file).ok()?.modified().ok()?;
            let p = load(&dir).ok()?;
            Some(ProjectInfo {
                name: dir.file_name()?.to_string_lossy().to_string(),
                cover: p
                    .tracks
                    .iter()
                    .filter(|t| t.kind == TrackKind::Video)
                    .flat_map(|t| &t.clips)
                    .find_map(|c| p.media(c.media))
                    .or_else(|| p.media.iter().find(|m| m.kind != MediaKind::Audio))
                    .cloned(),
                clips: p.tracks.iter().map(|t| t.clips.len()).sum(),
                duration: p.duration(),
                dir,
                modified,
            })
        })
        .collect();
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    out
}

/// Folder-safe version of a project name.
fn clean(name: &str) -> String {
    let s: String = name
        .trim()
        .chars()
        .map(|c| if matches!(c, '/' | ':' | '\\') { '-' } else { c })
        .collect();
    let s = s.trim_start_matches('.').trim().to_string();
    if s.is_empty() {
        "Untitled".into()
    } else {
        s
    }
}

/// A free folder for `name`, adding " 2", " 3"... when taken.
fn free_dir(name: &str) -> PathBuf {
    let base = clean(name);
    let mut dir = root().join(&base);
    let mut n = 2;
    while dir.exists() {
        dir = root().join(format!("{base} {n}"));
        n += 1;
    }
    dir
}

pub fn create(name: &str, p: &Project) -> Result<PathBuf, String> {
    let dir = free_dir(name);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    save(&dir, p)?;
    Ok(dir)
}

pub fn load(dir: &Path) -> Result<Project, String> {
    let s = std::fs::read_to_string(dir.join(FILE)).map_err(|e| e.to_string())?;
    let mut p: Project = serde_json::from_str(&s).map_err(|e| e.to_string())?;
    p.migrate();
    // After a rename, files inside the folder moved with it.
    let old_root = format!("{}/Movies/Cutframe/", std::env::var("HOME").unwrap_or_default());
    for m in &mut p.media {
        // Media saved under the old app folder.
        if !m.path.exists() {
            if let Some(rest) = m.path.to_str().and_then(|s| s.strip_prefix(&old_root)) {
                m.path = root().join(rest);
            }
        }
        if !m.path.exists() {
            if let Some(f) = m.path.file_name() {
                let here = dir.join(f);
                if here.exists() {
                    m.path = here;
                }
            }
        }
    }
    Ok(p)
}

pub fn save(dir: &Path, p: &Project) -> Result<(), String> {
    let json = serde_json::to_string_pretty(p).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(FILE)).map_err(|e| e.to_string())
}

pub fn rename(dir: &Path, name: &str) -> Result<PathBuf, String> {
    if dir.file_name().map(|f| f.to_string_lossy() == clean(name)).unwrap_or(false) {
        return Ok(dir.to_path_buf());
    }
    let to = free_dir(name);
    std::fs::rename(dir, &to).map_err(|e| e.to_string())?;
    // Fix paths of files that lived in the folder.
    let mut p = load(&to)?;
    for m in &mut p.media {
        if m.path.starts_with(dir) {
            if let Ok(rest) = m.path.strip_prefix(dir) {
                m.path = to.join(rest);
            }
        }
    }
    save(&to, &p)?;
    Ok(to)
}

/// Moves the project folder to the Trash, so it can be brought back.
pub fn trash(dir: &Path) -> Result<(), String> {
    let home = std::env::var("HOME").map_err(|e| e.to_string())?;
    let name = dir.file_name().ok_or("Bad folder")?.to_string_lossy().to_string();
    let bin = PathBuf::from(home).join(".Trash");
    let mut to = bin.join(&name);
    let mut n = 2;
    while to.exists() {
        to = bin.join(format!("{name} {n}"));
        n += 1;
    }
    std::fs::rename(dir, &to).map_err(|e| e.to_string())
}
