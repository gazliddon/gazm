use gazm::{
    assembler::Assembler,
    cli::TomlConfig,
    opts::{BuildType, Opts},
};
use std::{fs, path::PathBuf};

#[derive(Clone)]
pub struct Case {
    pub name: &'static str,
    pub opts: Opts,
    expected: Vec<(String, Vec<u8>)>,
}

impl Case {
    // Preserve historic serial names and keep the same workload filter for both.
    pub fn benchmark_name(&self) -> String {
        if self.opts.no_async {
            self.name.to_owned()
        } else {
            format!("{}/rayon", self.name)
        }
    }

    pub fn threads(&self) -> usize {
        if self.opts.no_async {
            1
        } else {
            rayon::current_num_threads()
        }
    }

    pub fn checked(&self) -> Assembler {
        let mut asm = Assembler::new(self.opts.clone()).unwrap();
        asm.assemble().unwrap();
        self.verify(&asm);
        asm.reassemble().unwrap();
        self.verify(&asm);
        asm
    }

    pub fn verify(&self, asm: &Assembler) {
        let chunks = &asm.asm_out.bin_to_write_chunks;
        assert_eq!(chunks.len(), self.expected.len(), "{}", self.name);
        for (name, bytes) in &self.expected {
            let chunk = chunks
                .iter()
                .find(|chunk| chunk.bin_desc.file.ends_with(name))
                .unwrap_or_else(|| panic!("missing {name}"));
            assert!(
                chunk.data == *bytes,
                "{}: byte mismatch in {name}",
                self.name
            );
        }
    }
}

pub fn cases() -> Vec<Case> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("benches/fixtures");
    let mut cases = Vec::new();
    for (name, bytes) in [
        ("small", vec![0x86, 0x2a, 0x8b, 1, 0x39]),
        (
            "synthetic",
            (0..128u16)
                .flat_map(|base| (0..32).flat_map(move |i| (base + i * 2).to_be_bytes()))
                .collect(),
        ),
    ] {
        cases.push(Case {
            name,
            opts: Opts {
                project_file: root.join(format!("{name}.gazm")),
                ..Default::default()
            },
            expected: vec![("fixture.bin".into(), bytes)],
        });
    }
    for (name, count) in [("include1", 1), ("include16", 16), ("include128", 128)] {
        cases.push(Case {
            name,
            opts: Opts {
                project_file: root.join(format!("{name}.gazm")),
                ..Default::default()
            },
            expected: vec![(
                "fixture.bin".into(),
                (0..count)
                    .flat_map(|n: u16| (n * 64).to_be_bytes().repeat(32))
                    .collect(),
            )],
        });
    }
    if let Some(dir) = std::env::var_os("GAZM_STARGATE") {
        let root = PathBuf::from(dir);
        let cfg = TomlConfig::new_from_file(root.join("gazm.toml")).unwrap();
        for name in ["stargate", "sound"] {
            let mut opts = cfg
                .targets
                .iter()
                .find(|o| o.target_name.as_deref() == Some(name))
                .unwrap()
                .clone();
            // Compare emitted chunks outside timed iterations.
            opts.bin_references.clear();
            let files = if name == "sound" {
                vec!["sound.bin".to_string()]
            } else {
                (1..=12).map(|i| format!("{i:02}")).collect()
            };
            let expected = files
                .into_iter()
                .map(|file| {
                    let bytes = fs::read(root.join("roms").join(&file)).unwrap();
                    (file, bytes)
                })
                .collect();
            cases.push(Case {
                name,
                opts,
                expected,
            });
        }
    }
    cases
        .into_iter()
        .flat_map(|mut case| {
            case.opts.build_type = BuildType::Check;
            case.opts.no_async = true;
            let mut parallel = case.clone();
            parallel.opts.no_async = false;
            [case, parallel]
        })
        .collect()
}
