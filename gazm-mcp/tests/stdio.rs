use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
};

#[test]
fn research_survives_restart() {
    let dir = std::env::temp_dir().join(format!("gazm-notes-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("project.toml"), "entries=[0x820]").unwrap();
    fs::write(dir.join("game.bin"), [0xa9, 42, 0x85, 2, 0x60]).unwrap();
    for pass in 0..2 {
        let mut child = Command::new(env!("CARGO_BIN_EXE_gazm-mcp"))
            .arg(&dir)
            .arg("0820")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        {
            let mut id = 0;
            let mut rpc = |method: &str, params: Value| {
                id += 1;
                let mut req = json!({"jsonrpc":"2.0","method":method,"params":params});
                let notify = method.starts_with("notifications/");
                if !notify {
                    req["id"] = json!(id)
                }
                writeln!(input, "{req}").unwrap();
                if notify {
                    return Value::Null;
                }
                let mut line = String::new();
                out.read_line(&mut line).unwrap();
                let res: Value = serde_json::from_str(&line).unwrap();
                assert_eq!(res["id"], id);
                assert!(res.get("error").is_none(), "{res}");
                res["result"].clone()
            };
            rpc(
                "initialize",
                json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}),
            );
            rpc("notifications/initialized", json!({}));
            assert_eq!(
                rpc("tools/list", json!({}))["tools"]
                    .as_array()
                    .unwrap()
                    .len(),
                33
            );
            let mut call = |name: &str, args: Value| {
                let r = rpc("tools/call", json!({"name":name,"arguments":args}));
                let text = r["content"][0]["text"].as_str().unwrap().to_owned();
                if r["isError"] == true {
                    Err(text)
                } else {
                    Ok(text)
                }
            };
            if pass == 0 {
                let get = |s: String| serde_json::from_str::<Value>(&s).unwrap();
                assert_eq!(get(call("record_layouts", json!({})).unwrap()), json!([]));
                fs::write(dir.join("records.toml"),"[records.channel]\ncount=2\nbase=0x820\nstride=2\n[records.channel.fields]\nvalue={offset=1}\n[records.channel.views]\nbcd={format='packed_bcd',fields=['value']}").unwrap();
                assert_eq!(
                    get(call("inspect_record", json!({"record":"channel","index":1})).unwrap())
                        ["bytes"]["value"],
                    2
                );
                for (index, valid) in [(0, false), (1, true)] {
                    let r = get(
                        call("inspect_record", json!({"record":"channel","index":index})).unwrap(),
                    );
                    if valid {
                        assert_eq!(r["decoded"]["bcd"], 2);
                    } else {
                        assert!(r["decoded"]["bcd"]["error"].is_string());
                    }
                }
                assert!(call("inspect_record", json!({"record":"channel","index":2})).is_err());
                assert_eq!(
                    get(call("routine_summary", json!({"address":"0820"})).unwrap())
                        ["instructions"],
                    3
                );
                assert_eq!(
                    get(call("memory_usage", json!({"address":"02"})).unwrap())["counts"]["write"],
                    1
                );
                assert_eq!(get(call("infer_tables", json!({})).unwrap())["total"], 0);
                let batch = json!({"cases":[
                    {"id":"ok","probe":{"start":"0820","stop":"0824","watch":["0001[Y]"],"y":1},"expected":[42],"registers":{"a":42,"cycles":5}},
                    {"id":"mismatch","probe":{"start":"0820","stop":"0824","watch":["02"],"trace":true},"expected":[43]},
                    {"id":"budget","probe":{"start":"0820","stop":"0824","steps":1}},
                    {"id":"new ram","probe":{"start":"0820","stop":"0822","watch":["02"]},"expected":[0]},
                    {"id":"bad","probe":{"start":"no_address","stop":"0824"}}
                ]});
                let report: Value =
                    serde_json::from_str(&call("probe_batch", batch).unwrap()).unwrap();
                assert_eq!(report["passed"], 2, "{report}");
                assert_eq!(report["failed"], 3);
                assert_eq!(report["results"][0]["actual"]["trace"][1]["cycles"], 3);
                assert!(call("source_quality", json!({}))
                    .unwrap()
                    .contains("generated_targets"));
                assert!(call("edit_metadata", json!({"fragment":"entries=[0]"})).is_err());
                assert!(call(
                    "edit_metadata",
                    json!({"fragment":"[names]\nvalue=2","apply_token":"stale"})
                )
                .is_err());
                assert_eq!(
                    fs::read_to_string(dir.join("project.toml")).unwrap(),
                    "entries=[0x820]"
                );
                fs::create_dir(dir.join("experiments")).unwrap();
                fs::write(dir.join("entry.vsf"), [0]).unwrap();
                let plan = dir.join("experiments/test.toml");
                fs::write(
                    &plan,
                    "name='demo'\n[[step]]\nid='one'\nuntil='0820'\ncapture=['0002[Y]']",
                )
                .unwrap();
                let preview: Value =
                    serde_json::from_str(&call("vice_experiment", json!({"slug":"test"})).unwrap())
                        .unwrap();
                assert_eq!(preview["executed"], false);
                assert!(call("vice_experiment", json!({"slug":"../test"})).is_err());
                fs::write(dir.join("entry.vsf"), [1]).unwrap();
                assert!(call(
                    "vice_experiment",
                    json!({"slug":"test","run_token":preview["run_token"]})
                )
                .unwrap_err()
                .contains("Stale"));
                fs::write(plan, "name='bad'\n[[step]]\nid='one'\nset={unknown_name=1}").unwrap();
                assert!(call("vice_experiment", json!({"slug":"test"})).is_err());
            }
            let mut n = json!({"slug":"store","title":"Store","confidence":"high","finding":"Writes $02","evidence":["0822"],"reproduction":"Step twice","open_questions":"Purpose?"});
            if pass == 0 {
                call("save_note", n.clone()).unwrap();
                assert!(call("save_note", n.clone()).is_err());
                n["slug"] = json!("../escape");
                assert!(call("save_note", n.clone()).is_err());
                n["slug"] = json!("bad");
                n["evidence"] = json!(["0821"]);
                assert!(call("save_note", n).is_err());
            } else {
                assert!(call("find_notes", json!({"query":"$0822"}))
                    .unwrap()
                    .contains("store"));
                n["slug"] = json!("correction");
                n["supersedes"] = json!("store");
                call("save_note", n).unwrap();
                let status: Value =
                    serde_json::from_str(&call("research_status", json!({})).unwrap()).unwrap();
                assert_eq!(status["with_questions"], 1);
                assert_eq!(status["backlog"][0]["slug"], "correction");
                let old = call("read_note", json!({"slug":"store"})).unwrap();
                assert!(old.contains("correction") && old.contains("sta $02"));
                let run = call(
                    "probe",
                    json!({"start":"0820","stop":"0824","initial":[],"watch":["02"]}),
                )
                .unwrap();
                assert!(run.contains("42"));
                fs::write(dir.join("game.bin"), [0xa9, 41, 0x85, 2, 0x60]).unwrap();
                assert!(call("read_note", json!({"slug":"store"}))
                    .unwrap()
                    .contains("\"same_image\":false"));
            }
        }
        drop(input);
        assert!(child.wait().unwrap().success());
    }
    fs::remove_dir_all(dir).unwrap();
}
