use std::{fs, process::Command};

fn gazm() -> Command {
    Command::new(env!("CARGO_BIN_EXE_gazm"))
}

#[test]
fn every_embedded_project_builds_offline() {
    let list = gazm().args(["new", "--list"]).output().unwrap();
    assert!(list.status.success());
    let systems = String::from_utf8(list.stdout).unwrap();
    assert!(systems.lines().any(|id| id == "wms/stargate"));
    let root = std::env::temp_dir().join(format!("gazm-new-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    for (i, id) in systems.lines().enumerate() {
        let name = format!("demo {i}");
        let dest = root.join(&name);
        assert!(gazm()
            .current_dir(&root)
            .args(["new", &name, id])
            .status()
            .unwrap()
            .success());
        let config = fs::read_to_string(dest.join("gazm.toml")).unwrap();
        let parsed: toml::Table = config.parse().unwrap();
        assert_eq!(parsed["project"]["name"].as_str(), Some(name.as_str()));
        for file in [
            "AGENTS.md",
            "README.md",
            "docs/machine.md",
            "docs/agents.md",
        ] {
            assert!(dest.join(file).is_file(), "{id} missing {file}");
        }
        assert!(
            gazm()
                .current_dir(&dest)
                .arg("build")
                .status()
                .unwrap()
                .success(),
            "{id}"
        );
        if id == "wms/stargate" {
            for args in [
                vec!["test"],
                vec!["test", "--target", "sound"],
                vec!["explain", "frame"],
                vec!["explain", "runtime"],
                vec!["explain", "tasker"],
                vec!["explain", "objects"],
                vec!["explain", "raster"],
                vec!["explain", "colours"],
                vec!["explain", "watchdog"],
            ] {
                let result = gazm()
                    .current_dir(&dest)
                    .args(&args)
                    .arg("--json")
                    .output()
                    .unwrap();
                let data: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
                assert_eq!(data["ok"], true, "{args:?} {data}");
            }
            let runtime = dest.join("tests/runtime");
            for args in [vec!["test"], vec!["explain", "tasks_tick"]] {
                let result = gazm().current_dir(&runtime).args(args).output().unwrap();
                assert!(result.status.success(), "{result:?}");
            }
            let raster = dest.join("tests/raster");
            for args in [vec!["build"], vec!["test"], vec!["explain", "raster_irq"]] {
                let result = gazm().current_dir(&raster).args(args).output().unwrap();
                assert!(result.status.success(), "{result:?}");
            }
            let roms = dest.join("roms/stargate");
            assert_eq!(fs::read_dir(&roms).unwrap().count(), 15);
            let last = fs::read(roms.join("stargate_rom_12-a_3002-12.e7")).unwrap();
            assert_eq!(&last[4094..], &[0xf0, 0]);
            assert!(dest.join("tests/play.lua").is_file());
            assert!(dest.join("tests/play.sh").is_file());
        }
        fs::write(dest.join("README.md"), "keep me").unwrap();
        assert!(!gazm()
            .current_dir(&root)
            .args(["new", &name, id])
            .output()
            .unwrap()
            .status
            .success());
        assert_eq!(
            fs::read_to_string(dest.join("README.md")).unwrap(),
            "keep me"
        );
    }
    for id in ["wms", "nonexistent"] {
        let result = gazm()
            .current_dir(&root)
            .args(["new", "missing", id])
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(!root.join("missing").exists());
        if id == "wms" {
            assert!(String::from_utf8_lossy(&result.stderr).contains("wms/stargate"));
        }
    }
    fs::remove_dir_all(root).unwrap();
}
