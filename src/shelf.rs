//! Where widgets live: their code, what the user agreed to, and what they remember.

use crate::{Result, needs::Need, read::home_folder};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

pub struct Shelf {
    pub folder: PathBuf,
}

/// What is kept about one widget.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub at: Option<(i32, i32)>,
    pub away: bool,
    /// The needs the user said yes to, in words.
    pub agreed: Vec<String>,
    pub memory: serde_json::Value,
}

impl Kept {
    pub fn agrees(&self, needs: &[Need]) -> bool {
        needs.iter().all(|n| self.agreed.contains(&n.to_string()))
    }
}

impl Shelf {
    pub fn open() -> Result<Shelf> {
        Shelf::at(std::env::var_os("CUBBYHOLE_HOME").map_or_else(|| home_folder().join("cubbyhole"), PathBuf::from))
    }

    pub fn at(folder: PathBuf) -> Result<Shelf> {
        fs::create_dir_all(&folder)?;
        Ok(Shelf { folder })
    }

    /// Every widget's name, file and last change.
    pub fn widgets(&self) -> BTreeMap<String, (PathBuf, SystemTime)> {
        let files = fs::read_dir(&self.folder).into_iter().flatten().flatten().map(|f| f.path());
        files
            .filter(|p| p.extension().is_some_and(|e| e == "widget"))
            .filter_map(|p| Some((p.file_stem()?.to_str()?.to_string(), (p.clone(), fs::metadata(&p).ok()?.modified().ok()?))))
            .collect()
    }

    fn kept_file(&self, name: &str) -> PathBuf {
        self.folder.join("kept").join(format!("{name}.json"))
    }

    pub fn kept(&self, name: &str) -> Kept {
        fs::read(self.kept_file(name))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Written whole to one side first, so a power cut never leaves half a file.
    pub fn keep(&self, name: &str, k: &Kept) -> Result<()> {
        let file = self.kept_file(name);
        fs::create_dir_all(file.parent().unwrap_or(Path::new(".")))?;
        let side = file.with_extension("new");
        fs::write(&side, serde_json::to_vec_pretty(k)?)?;
        Ok(fs::rename(side, file)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_need_asks_again() {
        let k = Kept {
            agreed: vec![Need::Cpu.to_string(), Need::Web("a.example".into()).to_string()],
            ..Default::default()
        };
        assert!(k.agrees(&[Need::Cpu]) && k.agrees(&[]));
        assert!(!k.agrees(&[Need::Cpu, Need::Web("b.example".into())]));
    }

    #[test]
    fn what_is_kept_comes_back() {
        let folder = std::env::temp_dir().join(format!("cubbyhole-test-{}", std::process::id()));
        let shelf = Shelf::at(folder.clone()).unwrap();
        fs::write(folder.join("Clock.widget"), "fn draw() { text(1) }").unwrap();
        let k = Kept {
            at: Some((-40, 9)),
            memory: serde_json::json!({"n": 3}),
            ..Default::default()
        };
        shelf.keep("Clock", &k).unwrap();
        assert_eq!((shelf.kept("Clock"), shelf.widgets().len()), (k, 1));
        fs::remove_dir_all(folder).unwrap();
    }
}
