#![deny(unused_imports)]
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use thiserror::Error;

#[derive(Error, Debug, Clone, PartialEq)]
pub enum VarsErrorKind {
    #[error("Unknown var {0} in {1}")]
    UnableToExpand(String, String),
}

#[derive(Debug, PartialEq, Clone, Default)]
pub struct Vars {
    vars: HashMap<String, String>,
}

impl From<Vec<(&str, &str)>> for Vars {
    fn from(input: Vec<(&str, &str)>) -> Self {
        let mut ret: Self = Vars::default();
        for (k, v) in input {
            ret.set_var(k.to_string(), v.to_string());
        }
        ret
    }
}

impl From<Vec<(String, String)>> for Vars {
    fn from(input: Vec<(String, String)>) -> Self {
        let mut ret: Self = Vars::default();
        for (k, v) in input {
            ret.set_var(k.to_string(), v.to_string());
        }
        ret
    }
}

impl Vars {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_var<V: Into<String>>(&mut self, var: V, value: V) {
        self.vars.insert(var.into(), value.into());
    }

    pub(crate) fn sorted_entries(&self) -> Vec<(&String, &String)> {
        let mut entries: Vec<_> = self.vars.iter().collect();
        entries.sort_unstable();
        entries
    }

    pub fn get_var(&self, v: &str) -> Option<&String> {
        self.vars.get(v)
    }

    pub fn expand_vars<P: Into<String>>(&self, val: P) -> Result<String, VarsErrorKind> {
        let mut ret = val.into();
        let original = ret.clone();

        let strip_it = |x: regex::Match| {
            let x = &x.as_str()[2..];
            (x[0..x.len() - 1]).to_string()
        };

        static VARIABLE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"\$\(()[^\)]*\)").expect("valid variable reference pattern")
        });

        let mut expanded = HashSet::new();
        let to_expand_names: Vec<String> = VARIABLE
            .find_iter(&ret)
            .map(strip_it)
            .filter(|name| expanded.insert(name.clone()))
            .collect();
        for to_expand in to_expand_names {
            if let Some(to) = self.vars.get(&to_expand) {
                let from = format!("$({to_expand})");
                ret = ret.replace(&from, to);
            } else {
                return Err(VarsErrorKind::UnableToExpand(
                    to_expand.to_string(),
                    original,
                ));
            }
        }
        Ok(ret)
    }

    pub fn expand_vars_in_path<P: AsRef<Path>>(&self, p: P) -> Result<PathBuf, VarsErrorKind> {
        let r = self.expand_vars(p.as_ref().to_string_lossy())?;
        Ok(PathBuf::from(r))
    }
}

#[allow(unused_imports)]
mod test {
    use super::*;

    #[test]
    fn test_expand_success() {
        let vars = vec![("OUTDIR", "outdir"), ("BINGBONG", "bingbong")];
        let vars = Vars::from(vars);
        let a = "$(OUTDIR)/hello/$(BINGBONG)/hello/$(OUTDIR)";
        let y = vars.expand_vars(a).expect("Expaning vars");
        assert_eq!(y, "outdir/hello/bingbong/hello/outdir");
    }

    #[test]
    fn text_expand_failure() {
        let vars = vec![("OUTDIR", "outdir"), ("BINGBONG", "bingbong")];
        let vars = Vars::from(vars);
        let to_expand = "$(OUTDIR)/hello/$(BINGBONG)/hello/$(ERR)";
        let res = vars.expand_vars(to_expand);
        let expected = VarsErrorKind::UnableToExpand("ERR".to_string(), to_expand.to_string());
        assert_eq!(res, Err(expected));
    }
}
