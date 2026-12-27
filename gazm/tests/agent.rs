use serde_json::Value;
use std::{fs, process::Command};
#[test]
fn routine_reports_failures_replays_and_stops() {
    let root = std::env::temp_dir().join(format!("gazm-agent-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    fs::create_dir(root.join("tests")).unwrap();
    let run = |args: &[&str], code: i32| -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_gazm"))
            .current_dir(&root)
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code), "{output:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    };
    let clr = run(&["explain", "clr"], 0);
    let page = clr["markdown"].as_str().unwrap();
    assert_eq!(page.matches("Direct").count(), 1);
    assert!(!page.contains('|') && !page.contains("##"));
    for (cpu, load) in [("6800", "ldaa"), ("6809", "lda")] {
        fs::write(
            root.join("gazm.toml"),
            format!("[opts]\ncpu=\"Cpu{cpu}\"\nproject-file=\"src.gazm\"\n"),
        )
        .unwrap();
        fs::write(root.join("src.gazm"),format!("    org $1000\n;;; Increment A.\ncompute:\n    {load} #2\n    inca\n    rts\nspin: bra spin\n")).unwrap();
        assert!(run(&["explain", "compute"], 0)["markdown"]
            .as_str()
            .unwrap()
            .contains("Increment A"));
        let suite="test \"increment\" {\n call compute\n assert @a == 4\n}\ntest \"spin\" {\n call spin\n assert cycles <= 20\n}\n";
        let path = root.join("tests/math.test.gazm");
        fs::write(&path, suite).unwrap();
        let failure = run(&["test", "increment", "--trace"], 1);
        assert_eq!(failure["tests"][0]["trace"].as_array().unwrap().len(), 3);
        assert!(failure["tests"][0]["error"]
            .as_str()
            .unwrap()
            .contains("got 3"));
        fs::write(&path, suite.replace("== 4", "== 3")).unwrap();
        assert_eq!(run(&["test", "--failed"], 0)["passed"], 1);
        assert!(run(&["test", "spin"], 1)["tests"][0]["error"]
            .as_str()
            .unwrap()
            .contains("did not return"));
        assert_eq!(run(&["test", "absent"], 2)["ok"], false);
        fs::remove_file(root.join("build/gazm-failed-main.json")).unwrap();
    }
    fs::remove_dir_all(root).unwrap();
}
