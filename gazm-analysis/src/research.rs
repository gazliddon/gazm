//! Address-space independent queries. Supply one graph per mapped address space.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub type Address = u64;
#[derive(Default, Debug)]
pub struct Instruction {
    pub successors: Vec<Address>,
    pub calls: Vec<Address>,
    pub exit: Option<&'static str>,
    pub accesses: Vec<Use>,
}
#[derive(Debug, Serialize, Clone)]
pub struct Use {
    pub base: Address,
    pub kind: &'static str,
    pub indexed: bool,
}
pub type Graph = BTreeMap<Address, Instruction>;
#[derive(Default, Serialize)]
pub struct Routine {
    pub visited: BTreeSet<Address>,
    pub callers: Vec<Address>,
    pub calls: BTreeMap<Address, Vec<Address>>,
    pub exits: BTreeMap<Address, &'static str>,
    pub backward_edges: Vec<(Address, Address)>,
    pub unresolved: BTreeSet<Address>,
    pub truncated: bool,
}
pub fn summarize(graph: &Graph, start: Address, limit: usize) -> Routine {
    let mut out = Routine::default();
    out.callers = graph
        .iter()
        .filter_map(|(&pc, i)| i.calls.contains(&start).then_some(pc))
        .collect();
    let mut pending = vec![start];
    while let Some(pc) = pending.pop() {
        if out.visited.contains(&pc) {
            continue;
        }
        if out.visited.len() >= limit {
            out.truncated = true;
            break;
        }
        let Some(i) = graph.get(&pc) else {
            out.unresolved.insert(pc);
            continue;
        };
        out.visited.insert(pc);
        if !i.calls.is_empty() {
            out.calls.insert(pc, i.calls.clone());
        }
        if let Some(reason) = i.exit {
            out.exits.insert(pc, reason);
        }
        for &next in &i.successors {
            if next <= pc {
                out.backward_edges.push((pc, next));
            }
            pending.push(next);
        }
    }
    out
}
pub fn usage(
    graph: &Graph,
    range: std::ops::RangeInclusive<Address>,
) -> impl Iterator<Item = (Address, &Use)> {
    graph.iter().flat_map(move |(&pc, i)| {
        let r = range.clone();
        i.accesses
            .iter()
            .filter(move |a| r.contains(&a.base))
            .map(move |a| (pc, a))
    })
}
/// Adjacent indexed operands supply spacing evidence only. Never infer a length from it.
pub fn candidates(graph: &Graph) -> BTreeMap<Address, BTreeSet<Address>> {
    let mut out = BTreeMap::<_, BTreeSet<_>>::new();
    for (pc, a) in usage(graph, 0..=Address::MAX) {
        if a.indexed {
            out.entry(a.base).or_default().insert(pc);
        }
    }
    out
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub count: u32,
    #[serde(default)]
    pub base: Address,
    #[serde(default = "unit")]
    pub stride: Address,
    pub fields: BTreeMap<String, Field>,
    #[serde(default)]
    pub special: BTreeMap<String, u32>,
    #[serde(default)]
    pub views: BTreeMap<String, View>,
}
fn unit() -> Address {
    1
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub offset: Address,
    pub stride: Option<Address>,
}
/// Fields are ordered most-significant byte first, independent of storage addresses.
#[derive(Deserialize, Serialize)]
#[serde(tag = "format", rename_all = "snake_case", deny_unknown_fields)]
pub enum View {
    Hex {
        fields: Vec<String>,
    },
    PackedBcd {
        fields: Vec<String>,
    },
    Text {
        fields: Vec<String>,
        first: u8,
        alphabet: String,
    },
}
#[derive(Serialize, Debug, PartialEq)]
#[serde(untagged)]
pub enum DecodedValue {
    Number(u64),
    Text(String),
    Invalid { error: String },
    Unavailable,
}
impl View {
    fn fields(&self) -> &[String] {
        match self {
            Self::Hex { fields } | Self::PackedBcd { fields } | Self::Text { fields, .. } => fields,
        }
    }
    fn validate(&self, layout: &Layout) -> Result<(), String> {
        let fields = self.fields();
        let max = match self {
            Self::Hex { .. } => 8,
            Self::PackedBcd { .. } => 9,
            Self::Text {
                first, alphabet, ..
            } => {
                if alphabet.is_empty() || alphabet.chars().count() + usize::from(*first) > 256 {
                    return Err("Invalid byte alphabet".into());
                }
                64
            }
        };
        if fields.is_empty()
            || fields.len() > max
            || fields.iter().any(|f| !layout.fields.contains_key(f))
        {
            return Err("Invalid field count or unknown field".into());
        }
        Ok(())
    }
    pub fn decode(&self, read: impl Fn(&str) -> Option<u8>) -> DecodedValue {
        let Some(bytes) = self
            .fields()
            .iter()
            .map(|k| read(k))
            .collect::<Option<Vec<_>>>()
        else {
            return DecodedValue::Unavailable;
        };
        match self {
            Self::Hex { .. } => {
                let mut value = String::from("$");
                for b in bytes {
                    value.push_str(&format!("{b:02X}"));
                }
                DecodedValue::Text(value)
            }
            Self::PackedBcd { .. } => {
                let mut number = 0u64;
                for byte in bytes {
                    let (hi, lo) = (byte >> 4, byte & 15);
                    if hi > 9 || lo > 9 {
                        return DecodedValue::Invalid {
                            error: format!("Invalid BCD byte ${byte:02X}"),
                        };
                    }
                    let Some(v) = number
                        .checked_mul(100)
                        .and_then(|n| n.checked_add(u64::from(hi * 10 + lo)))
                    else {
                        return DecodedValue::Invalid {
                            error: "BCD overflow".into(),
                        };
                    };
                    number = v;
                }
                DecodedValue::Number(number)
            }
            Self::Text {
                first, alphabet, ..
            } => {
                let mut result = String::new();
                for byte in bytes {
                    let Some(c) = byte
                        .checked_sub(*first)
                        .and_then(|i| alphabet.chars().nth(i as usize))
                    else {
                        return DecodedValue::Invalid {
                            error: format!("Unmapped byte ${byte:02X}"),
                        };
                    };
                    result.push(c);
                }
                DecodedValue::Text(result)
            }
        }
    }
}

impl Layout {
    pub fn addresses(&self, index: u32) -> Result<BTreeMap<String, Address>, String> {
        for (key, v) in &self.views {
            v.validate(self).map_err(|e| format!("View {key}: {e}"))?;
        }
        if index >= self.count || self.special.values().any(|&i| i >= self.count) {
            return Err("Record index outside layout".into());
        }
        if self.fields.is_empty() || self.stride == 0 {
            return Err("Empty layout or zero stride".into());
        }
        self.fields
            .iter()
            .map(|(key, f)| {
                let stride = f.stride.unwrap_or(self.stride);
                let addr = |i: u32| {
                    stride
                        .checked_mul(u64::from(i))?
                        .checked_add(self.base)?
                        .checked_add(f.offset)
                };
                if stride == 0 || addr(self.count - 1).is_none() {
                    return Err(format!("Invalid stride or overflow for {key}"));
                }
                Ok((key.clone(), addr(index).ok_or("Record overflow")?))
            })
            .collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn graph_is_not_bound_to_16_bits() {
        let mut g = Graph::new();
        let entry = 0x10000;
        g.insert(
            entry,
            Instruction {
                successors: vec![entry + 4],
                calls: vec![42],
                ..Default::default()
            },
        );
        g.insert(
            entry + 4,
            Instruction {
                successors: vec![entry, entry + 8],
                accesses: vec![Use {
                    base: 0x210000,
                    kind: "read",
                    indexed: true,
                }],
                ..Default::default()
            },
        );
        let r = summarize(&g, entry, 20);
        assert_eq!(r.visited.len(), 2);
        assert_eq!(r.backward_edges, [(entry + 4, entry)]);
        assert!(r.unresolved.contains(&(entry + 8)));
        assert!(!r.unresolved.contains(&42));
        assert!(summarize(&g, entry, 1).truncated);
        assert!(candidates(&g)[&0x210000].contains(&(entry + 4)));
    }
    #[test]
    fn different_layouts() {
        for (stride, offset, expected) in [(1, 128, 0x10083), (12, 2, 0x10026)] {
            let mut l: Layout = toml::from_str(&format!(
                "count=4\nbase=65536\nstride={stride}\n[fields]\nx={{offset={offset}}}"
            ))
            .unwrap();
            assert_eq!(l.addresses(3).unwrap()["x"], expected);
            assert!(l.addresses(4).is_err());
            l.base = u64::MAX;
            assert!(l.addresses(0).is_err());
        }
    }
}

#[cfg(test)]
mod view_tests {
    use super::*;
    #[test]
    fn hex_combines_split_fields_and_keeps_leading_zeroes() {
        let layout: Layout = toml::from_str(
            r#"count=1
[fields]
lo={offset=1}
hi={offset=7}
bank={offset=41}
[views]
pointer={format="hex",fields=["bank","hi","lo"]}
"#,
        )
        .unwrap();
        assert!(layout.addresses(0).is_ok());
        let v = &layout.views["pointer"];
        assert_eq!(
            v.decode(|k| match k {
                "bank" => Some(0),
                "hi" => Some(0xd4),
                "lo" => Some(0x1a),
                _ => None,
            }),
            DecodedValue::Text("$00D41A".into())
        );
        assert_eq!(
            v.decode(|k| (k != "hi").then_some(0)),
            DecodedValue::Unavailable
        );
    }
    #[test]
    fn ordered_fields_and_errors() {
        let mut layout: Layout = toml::from_str(
            r#"count=1
[fields]
a={offset=20}
b={offset=3}
[views]
value={format="packed_bcd",fields=["a","b"]}
label={format="text",fields=["b","a"],first=16,alphabet="AB"}
"#,
        )
        .unwrap();
        assert!(layout.addresses(0).is_ok());
        let read = |k: &str| Some(if k == "a" { 17 } else { 16 });
        assert_eq!(
            layout.views["value"].decode(read),
            DecodedValue::Number(1110)
        );
        assert_eq!(
            layout.views["label"].decode(read),
            DecodedValue::Text("AB".into())
        );
        for v in layout.views.values() {
            assert!(matches!(
                v.decode(|_| Some(0xfa)),
                DecodedValue::Invalid { .. }
            ));
            assert_eq!(v.decode(|_| None), DecodedValue::Unavailable);
        }
        layout.fields.remove("a");
        assert!(layout.addresses(0).is_err());
    }
}
