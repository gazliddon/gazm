use emu6502::cpu_core::AddrModeEnum;
use gazm_analysis::{Analysis, Project};
use std::{fs, path::PathBuf};
use toml_edit::{value, DocumentMut};

pub struct Row {
    pub addr: u16,
    pub size: usize,
    pub op: String,
    pub operand: String,
    pub target: Option<u16>,
}
pub struct Model {
    pub folder: PathBuf,
    pub origin: u16,
    pub bytes: Vec<u8>,
    pub text: String,
    pub project: Project,
    pub analysis: Analysis,
    pub rows: Vec<Row>,
    pub symbols: [Vec<u16>; 4],
}
impl Model {
    pub fn load(folder: PathBuf, origin: u16) -> Result<Self, String> {
        let bytes = fs::read(folder.join("game.bin")).map_err(|e| e.to_string())?;
        let text = fs::read_to_string(folder.join("project.toml")).map_err(|e| e.to_string())?;
        Self::build(folder, origin, bytes, text)
    }
    fn build(folder: PathBuf, origin: u16, bytes: Vec<u8>, text: String) -> Result<Self, String> {
        let project: Project = toml::from_str(&text).map_err(|e| e.to_string())?;
        let analysis = project.analyze(origin, &bytes)?;
        let mut symbols: [Vec<u16>; 4] = Default::default();
        for (&addr, name) in &analysis.names {
            if name.starts_with('.') {
                continue;
            }
            let group = if analysis.code.contains_key(&addr) {
                0
            } else if addr < 256 {
                1
            } else if (0xd000..0xe000).contains(&addr) {
                3
            } else {
                2
            };
            symbols[group].push(addr);
        }
        let mut pc = origin;
        let mut rows = vec![];
        for line in analysis
            .source
            .lines()
            .skip_while(|l| !l.trim_start().starts_with("org "))
            .skip(1)
        {
            let line = line.trim();
            if line.starts_with(';') || line.ends_with(':') {
                continue;
            }
            let (op, operand) = line.split_once(' ').unwrap_or((line, ""));
            let ins = analysis.code.get(&pc);
            let size = if op == "incbin" {
                project
                    .tables
                    .iter()
                    .find(|t| t.start == pc && t.incbin)
                    .ok_or("Missing binary table")?
                    .length
            } else {
                ins.map(|i| i.size as usize)
                    .unwrap_or_else(|| operand.split(',').count())
            };
            let target = ins
                .filter(|i| i.mode != AddrModeEnum::Immediate)
                .and_then(|i| i.operand);
            rows.push(Row {
                addr: pc,
                size,
                op: op.to_uppercase(),
                operand: operand.to_owned(),
                target,
            });
            pc = pc.wrapping_add(size as u16);
        }
        if rows.iter().map(|r| r.size).sum::<usize>() != bytes.len() {
            return Err("Listing length mismatch".into());
        }
        Ok(Self {
            folder,
            origin,
            bytes,
            text,
            project,
            analysis,
            rows,
            symbols,
        })
    }
    pub fn index(&self, pc: u16) -> Option<usize> {
        let off = pc.checked_sub(self.origin)? as usize;
        (off < self.bytes.len()).then(|| self.rows.partition_point(|r| r.addr <= pc) - 1)
    }
    pub fn name(&self, pc: u16) -> String {
        self.analysis
            .names
            .get(&pc)
            .cloned()
            .unwrap_or_else(|| format!("${pc:04X}"))
    }
    pub fn edit(&self, addr: u16, comment: bool, text: &str) -> Result<String, String> {
        let mut doc = self
            .text
            .parse::<DocumentMut>()
            .map_err(|e| e.to_string())?;
        if comment {
            if !doc.contains_key("comments") {
                doc["comments"] = toml_edit::Item::ArrayOfTables(Default::default())
            }
            let list = doc["comments"]
                .as_array_of_tables_mut()
                .ok_or("Expected [[comments]]")?;
            let existing = list
                .iter()
                .position(|t| t["address"].as_integer() == Some(addr as i64));
            if let Some(i) = existing {
                list.remove(i)
            }
            if !text.is_empty() {
                let mut item = toml_edit::Table::new();
                item["address"] = value(addr as i64);
                item["text"] = value(text);
                list.push(item)
            }
        } else {
            if text.is_empty() {
                return Err("Enter a symbol name".into());
            }
            for key in ["tables", "jump_tables"] {
                if let Some(table) = doc
                    .get_mut(key)
                    .and_then(|x| x.as_array_of_tables_mut())
                    .and_then(|ts| {
                        ts.iter_mut()
                            .find(|t| t["start"].as_integer() == Some(addr as i64))
                    })
                {
                    table["name"] = value(text);
                    return Ok(doc.to_string());
                }
            }
            if !doc.contains_key("names") {
                doc["names"] = toml_edit::Item::Table(Default::default())
            }
            let names = doc["names"].as_table_like_mut().ok_or("Expected [names]")?;
            let old = names
                .iter()
                .find(|(_, v)| v.as_integer() == Some(addr as i64))
                .map(|(k, _)| k.to_string());
            if let Some(k) = old {
                names.remove(&k);
            }
            if names.contains_key(text) {
                return Err("Name already in use".into());
            }
            names.insert(text, value(addr as i64));
        }
        Ok(doc.to_string())
    }
    pub fn apply(&mut self, text: String) -> Result<String, String> {
        let new = Self::build(self.folder.clone(), self.origin, self.bytes.clone(), text)?;
        let config = self.folder.join("project.toml");
        if fs::read_to_string(&config).map_err(|e| e.to_string())? != self.text {
            return Err("Project changed on disk. Reopen before editing.".into());
        }
        let tmp = self
            .folder
            .join(format!(".project-{}.tmp", std::process::id()));
        fs::write(&tmp, &new.text)
            .and_then(|_| fs::rename(tmp, config))
            .map_err(|e| e.to_string())?;
        Ok(std::mem::replace(self, new).text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edit_undo_and_conflict() {
        let dir = std::env::temp_dir().join(format!("gazm-ui-check-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let text = "entries=[0x820]\n[names]\nentry=0x820\n";
        fs::write(dir.join("project.toml"), text).unwrap();
        fs::write(
            dir.join("game.bin"),
            [0xa5, 0x41, 0xd0, 0xfc, 0x60, 0, 0, 0],
        )
        .unwrap();
        let mut m = Model::load(dir.clone(), 0x820).unwrap();
        assert_eq!(m.index(0x821), Some(0));
        assert_eq!(m.index(0x828), None);
        assert_eq!(m.rows[0].target, Some(0x41));
        let old = m.apply(m.edit(0x41, false, "player_x").unwrap()).unwrap();
        assert_eq!(m.rows[0].operand, "<player_x");
        assert!(m.edit(0x41, false, "entry").is_err());
        m.apply(m.edit(0x820, true, "Read player position").unwrap())
            .unwrap();
        assert!(m.analysis.source.contains("; Read player position"));
        m.apply(old).unwrap();
        assert_eq!(m.text, text);
        fs::write(dir.join("project.toml"), "# external change").unwrap();
        assert!(m.apply(text.into()).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn sample_listing() {
        let Ok(path) = std::env::var("GAZM_TEST_PROJECT") else {
            return;
        };
        let m = Model::load(path.into(), 0x820).unwrap();
        assert_eq!(m.rows[0].target, Some(0xa000));
        assert!(m.rows.len() > 7700);
        assert_eq!(m.rows[m.index(0x874).unwrap()].operand, "game_state");
        assert_eq!(m.rows[m.index(0x820).unwrap()].op, "LDA");
    }
}
