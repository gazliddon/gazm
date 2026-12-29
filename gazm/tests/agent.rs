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
        assert!(failure["tests"][0].get("profile").is_none());
        let result = run(&["test", "increment", "--profile"], 0);
        let test = &result["tests"][0];
        let rows = test["profile"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        assert!(rows
            .windows(2)
            .all(|w| w[0]["cycles"].as_u64() >= w[1]["cycles"].as_u64()));
        assert!(
            rows.iter().any(|r| r["source"] == "inca" && r["line"] == 5),
            "{test}"
        );
        assert_eq!(
            rows.iter()
                .map(|r| r["cycles"].as_u64().unwrap())
                .sum::<u64>(),
            test["cycles"].as_u64().unwrap()
        );
        let spin = run(&["test", "spin", "--profile", "--trace"], 1);
        let stopped = &spin["tests"][0];
        assert_eq!(stopped["trace"].as_array().unwrap().len(), 4096);
        assert_eq!(stopped["profile"][0]["hits"], 100000);
        assert_eq!(stopped["profile"][0]["cycles"], stopped["cycles"]);
        assert!(spin["tests"][0]["error"]
            .as_str()
            .unwrap()
            .contains("did not return"));
        assert_eq!(run(&["test", "absent"], 2)["ok"], false);
        fs::remove_file(root.join("build/gazm-failed-main.json")).unwrap();
        fs::write(
            &path,
            r#"test "pointer" {
    set word $ffff, $1234
    assert $ffff == $12
    assert $0000 == $34
    assert word $ffff == $1234
}
test "overflow" {
    set word $1234, 65536
    assert word $1234 == 0
}
"#,
        )
        .unwrap();
        assert_eq!(run(&["test", "pointer"], 0)["passed"], 1);
        assert_eq!(run(&["test", "overflow"], 1)["failed"], 1);
    }
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn machine_scenarios_require_explicit_runner_support() {
    let root = std::env::temp_dir().join(format!("gazm-machine-{}", std::process::id()));
    fs::create_dir_all(root.join("tests")).unwrap();
    fs::write(
        root.join("gazm.toml"),
        "[opts]\ncpu=\"Cpu6809\"\nproject-file=\"src.gazm\"\n",
    )
    .unwrap();
    fs::write(root.join("src.gazm"), "    org $1000\nscore: fcb 0\n").unwrap();
    let runner = root.join("tests/play.sh");
    let run = |args: &[&str], success| {
        let output = Command::new(env!("CARGO_BIN_EXE_gazm"))
            .current_dir(&root)
            .args(["test", "--machine", "--json"])
            .args(args)
            .output()
            .unwrap();
        let data: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.success(), success, "{data}");
        data
    };
    fs::write(&runner, "echo 'PASS default'\n").unwrap();
    run(&[], true);
    let options = [
        "--frames",
        "20",
        "--input",
        "up@10..15",
        "--expect",
        "score=0@20",
        "--snapshot",
        "10",
        "--snapshot",
        "20",
    ];
    assert!(run(&options, false)["stderr"]
        .as_str()
        .unwrap()
        .contains("GAZM_TEST_SCENARIO"));
    fs::write(&runner, "echo 'SNAP frame.png'\necho 'PASS frames=20'\n").unwrap();
    let data = run(&options, true);
    assert_eq!(data["snapshots"][0], "frame.png");
    assert_eq!(
        fs::read_to_string(root.join("build/gazm-test-scenario.txt")).unwrap(),
        "frames 20\ninput up 10 15\nexpect score 0 20\nsnapshot 10\nsnapshot 20\n"
    );
    for (key, value) in [
        ("--input", "up@15..10"),
        ("--snapshot", "21"),
        ("--expect", "score=256@1"),
    ] {
        assert!(run(&["--frames", "20", key, value], false)["error"].is_string());
    }
    fs::remove_dir_all(root).unwrap();
}
