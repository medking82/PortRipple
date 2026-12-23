use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
};
fn bin(home: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_portripple"));
    c.env("HOME", home).env("USERPROFILE", home);
    c
}
#[test]
fn local_changes_require_apply() {
    let tmp = tempfile::tempdir().unwrap();
    let run = |args: &[&str], ok: bool| {
        let out = bin(tmp.path()).args(args).arg("--json").output().unwrap();
        assert_eq!(out.status.success(), ok, "{:?}", out);
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    run(&["plan", "pool", "lab", "one,two"], true);
    assert!(!tmp.path().join(".portripple").exists());
    for bad in ["one,ONE", "@loop", "-oProxyCommand", "one,,two"] {
        run(&["pool", "lab", bad, "--apply"], false);
    }
    run(&["pool", "../bad", "one", "--apply"], false);
    run(&["plan", "install", "--apply"], false);
    run(&["configure", "printer", "ipp", "631", "--apply"], true);
    run(&["configure", "printer", "ipp", "632", "--apply"], false);
    assert_eq!(run(&["status"], true)["shares"][0]["name"], "printer");
    run(&["revoke", "printer", "--apply"], true);
    assert_eq!(run(&["status"], true)["shares"], json!([]));
}
#[test]
fn stdio_tools_and_permissions() {
    for write in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = bin(tmp.path());
        c.arg("mcp");
        if write {
            c.arg("--allow-write");
        }
        let mut p = c
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = p.stdin.take().unwrap();
        let mut output = BufReader::new(p.stdout.take().unwrap());
        let mut call = |id: u64, method: &str, params: Value| {
            writeln!(
                input,
                "{}",
                json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
            )
            .unwrap();
            let mut line = String::new();
            output.read_line(&mut line).unwrap();
            let value: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(value["id"], id, "{value}");
            if id == 1 {
                writeln!(
                    input,
                    "{}",
                    json!({"jsonrpc":"2.0","method":"notifications/initialized"})
                )
                .unwrap();
            }
            value["result"].clone()
        };
        assert_eq!(
            call(
                1,
                "initialize",
                json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}})
            )["serverInfo"]["version"],
            env!("CARGO_PKG_VERSION")
        );
        let tools = call(2, "tools/list", json!({}));
        assert!(
            tools["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == "portripple_pool")
        );
        for (i, args) in [
            json!({"name":"lab","hosts":"one,two"}),
            json!({"name":"lab","hosts":"one,two","path":"/tmp/unsafe"}),
            json!({"name":"lab","hosts":"one,two","confirm":true}),
        ]
        .into_iter()
        .enumerate()
        {
            let result = call(
                3 + i as u64,
                "tools/call",
                json!({"name":"portripple_pool","arguments":args}),
            );
            assert_eq!(
                result["isError"].as_bool().unwrap_or_default(),
                i == 1 || i == 2 && !write,
                "{result}"
            );
            assert_eq!(
                tmp.path().join(".portripple/pool-lab.txt").exists(),
                write && i == 2
            );
        }
        let actual = call(
            6,
            "tools/call",
            json!({"name":"portripple_pools","arguments":{}}),
        );
        assert_eq!(
            actual["structuredContent"]["pools"]["lab"].is_array(),
            write
        );
        drop(input);
        assert!(p.wait().unwrap().success());
    }
}

#[test]
fn a_preview_changes_nothing_and_shows_no_code() {
    let tmp = tempfile::tempdir().unwrap();
    let run = |args: &[&str], ok: bool| {
        let out = bin(tmp.path()).args(args).arg("--json").output().unwrap();
        assert_eq!(out.status.success(), ok, "{args:?} {out:?}");
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    run(&["configure", "queue", "ipp", "631", "--apply"], true);
    let state = |tmp: &Path| {
        let files = std::fs::read_dir(tmp.join(".portripple")).unwrap();
        let mut names: Vec<_> = files.map(|f| f.unwrap().file_name()).collect();
        names.sort();
        names
    };
    let before = state(tmp.path());
    let invite = run(&["plan", "invite", "queue"], true);
    assert_eq!(invite["mode"], "preview");
    assert!(invite.get("code").is_none(), "{invite}");
    run(&["plan", "invite", "other"], false);
    run(&["plan", "join", "not a code"], false);
    // A printer has no single user, and a command keeps nothing open.
    run(&["plan", "switching", "queue", "on"], false);
    run(&["plan", "give", "queue", "local"], false);
    run(&["plan", "take", "one,-oProxyCommand=x"], false);
    run(&["plan", "connect", "nobody"], false);
    run(&["plan", "disconnect", "nobody"], false);
    run(&["forget", "nobody", "--apply"], false);
    assert_eq!(run(&["links"], true)["links"], json!([]));
    assert_eq!(state(tmp.path()), before);
    assert!(!tmp.path().join(".ssh").exists());
}

#[test]
fn user_install_and_restore() {
    let tmp = tempfile::tempdir().unwrap();
    let run = |cmd: &str| {
        let out = bin(tmp.path())
            .args([cmd, "--apply", "--json"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let dst = tmp
        .path()
        .join(".portripple/agent")
        .join(format!("portripple{}", std::env::consts::EXE_SUFFIX));
    std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
    std::fs::write(&dst, b"old").unwrap();
    assert_eq!(run("install")["changed"], true);
    assert_eq!(run("install")["changed"], false);
    assert_eq!(run("rollback")["changed"], true);
    assert_eq!(std::fs::read(dst).unwrap(), b"old");
}
