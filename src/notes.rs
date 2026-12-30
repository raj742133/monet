//! The words behind the sticky note and to-do widgets, kept in
//! `%APPDATA%\Monet\notes.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Todo {
    pub text: String,
    #[serde(default)]
    pub done: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pad {
    pub note: String,
    pub todos: Vec<Todo>,
}

impl Pad {
    /// Adds a task above the finished ones. Blank input adds nothing.
    pub fn add(&mut self, text: &str) -> bool {
        let text = text.trim();
        if text.is_empty() {
            return false;
        }
        let at = self.todos.iter().position(|t| t.done).unwrap_or(self.todos.len());
        self.todos.insert(at, Todo { text: text.to_owned(), done: false });
        true
    }

    pub fn open(&self) -> usize {
        self.todos.iter().filter(|t| !t.done).count()
    }

    pub fn load() -> Self {
        path().map(|p| load_from(&p)).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(p) = path() {
            save_to(self, &p);
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Monet").join("notes.json"))
}

fn load_from(p: &Path) -> Pad {
    let Ok(bytes) = std::fs::read(p) else { return Pad::default() };
    serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        // Someone's words: put a file that can't be read aside, never over it.
        let _ = std::fs::rename(p, p.with_extension("bad.json"));
        Pad::default()
    })
}

/// Written beside and then renamed, so a crash can't leave half a note.
fn save_to(pad: &Pad, p: &Path) {
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let Ok(json) = serde_json::to_vec_pretty(pad) else { return };
    let tmp = p.with_extension("tmp");
    if std::fs::write(&tmp, json).is_ok() {
        let _ = std::fs::rename(tmp, p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_tasks_go_above_the_finished_ones() {
        let mut p = Pad::default();
        assert!(!p.add("   "));
        p.add("one");
        p.todos[0].done = true;
        p.add(" two ");
        p.add("three");
        assert_eq!(p.todos.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["two", "three", "one"]);
        assert_eq!(p.open(), 2);
    }

    #[test]
    fn notes_survive_a_round_trip_and_bad_files_are_kept() {
        let dir = std::env::temp_dir().join(format!("monet-notes-{}", std::process::id()));
        let file = dir.join("notes.json");
        let mut p = Pad { note: "milk\nbread".into(), ..Pad::default() };
        p.add("call home");
        save_to(&p, &file);
        assert_eq!(load_from(&file), p);
        std::fs::write(&file, b"not json").unwrap();
        assert_eq!(load_from(&file), Pad::default());
        assert!(dir.join("notes.bad.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
