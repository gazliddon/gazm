use std::{fs, process::Command};

#[test]
fn pooled_targets_keep_config_order_and_independent_timings() {
    let dir = std::env::temp_dir().join(format!("gazm-targets-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let mut config = String::new();
    for name in ["small", "medium", "large"] {
        config.push_str(&format!(
            "[[targets]]\nname='{name}'\nproject-file='{name}.asm'\ncpu='Cpu6809'\n"
        ));
    }
    fs::write(dir.join("gazm.toml"), config).unwrap();
    fs::write(dir.join("small.asm"), "    nop\n").unwrap();
    fs::write(dir.join("medium.asm"), "    include \"small.asm\"\n").unwrap();
    fs::write(
        dir.join("large.asm"),
        "    include \"small.asm\"\n    include \"medium.asm\"\n",
    )
    .unwrap();

    for workers in [1, 2, 4] {
        let file = format!("times-{workers}.jsonl");
        let output = Command::new(env!("CARGO_BIN_EXE_gazm"))
            .current_dir(&dir)
            .env("RAYON_NUM_THREADS", workers.to_string())
            .args(["--timings", &file, "check"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let rows: Vec<_> = fs::read_to_string(dir.join(file))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect();
        assert_eq!(rows.len(), 3);
        for (i, name) in ["small", "medium", "large"].iter().enumerate() {
            assert_eq!(rows[i]["target"], *name);
            assert_eq!(rows[i]["source_files"], i + 1);
        }
    }
    fs::remove_dir_all(dir).unwrap();
}
