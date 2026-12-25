//! The owner sees which computers are paired with a share and ends a pairing.
#![cfg(unix)]
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    os::unix::fs::{MetadataExt, PermissionsExt, chown, symlink},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Output, Stdio},
    thread,
    time::Duration,
};
const BIN: &str = env!("CARGO_BIN_EXE_portripple");
/// A home folder with a profile and the keys that can sign in.
struct Home(tempfile::TempDir);
impl Home {
    fn new() -> Self {
        let home = Self(tempfile::tempdir().unwrap());
        for folder in [home.dir(), home.keys().parent().unwrap().into()] {
            fs::create_dir(&folder).unwrap();
            fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).unwrap();
        }
        home
    }
    fn dir(&self) -> PathBuf {
        self.0.path().join(".portripple")
    }
    fn keys(&self) -> PathBuf {
        self.0.path().join(".ssh/authorized_keys")
    }
    fn run(&self, args: &[&str]) -> Output {
        let mut command = Command::new(BIN);
        command.env("HOME", self.0.path()).args(args);
        command.stdin(Stdio::null()).output().unwrap()
    }
    /// A session of a computer that signed in.
    fn serve(&self, share: &str) -> Child {
        Command::new(BIN)
            .env("HOME", self.0.path())
            .env("SSH_CONNECTION", "10.0.0.7 50000 10.0.0.2 22")
            .arg("serve")
            .arg(self.dir())
            .arg(share)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }
    /// The answer of a command that must work.
    fn json(&self, args: &[&str]) -> Value {
        let out = self.run(args);
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }
    /// The line that a pairing adds.
    fn line(&self, share: &str, computer: &str, end: &str) -> String {
        let dir = self.dir();
        let dir = dir.display();
        let key = key(end);
        format!(
            "restrict,command=\"'/opt/Port Ripple/portripple' serve '{dir}' {share}\" ssh-ed25519 {key} PortRipple:{share}:{computer}\n"
        )
    }
}
/// A public key that ends in these 8 characters.
fn key(end: &str) -> String {
    format!("AAAAC3NzaC1lZDI1NTE5AAAAI{}{end}", "A".repeat(35))
}
fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn every_computer_that_can_use_a_share_is_listed() {
    let home = Home::new();
    assert!(!home.keys().exists());
    assert_eq!(
        home.json(&["pair", "list", "--json"]),
        json!({"pairings":[]})
    );

    let (dir, end) = (home.dir().display().to_string(), key("handmade"));
    let mut lines = home.line("office", "laptop", "firstkey");
    lines += &home.line("office", "laptop", "otherkey");
    // Lines that somebody wrote by hand.
    lines += &format!("command=\"/bin/portripple serve {dir} printer\" ssh-ed25519 {end}\r\n");
    lines += &format!(
        "  from=\"10.0.0.1,10.0.0.2\",Command=\"portripple serve \\\"{dir}/\\\" scan\",no-pty\tssh-rsa AAAAB3Nzshortkey== my old phone\n"
    );
    // Nothing of this computer that a list of its shares can show.
    lines += &format!("ssh-ed25519 {} me@desk\n\n", key("personal"));
    lines += &format!("#{}", home.line("office", "comment", "comments"));
    lines += &home
        .line("office", "elsewhere", "otherdir")
        .replace(&dir, "/other/profile");
    lines += &home
        .line("office", "shell", "shellkey")
        .replace(" serve ", " echo ");
    lines += &format!(
        "restrict,command=\"portripple pair enroll '{dir}'\" ssh-ed25519 {} PortRipple:pairing\n",
        key("tempkey1")
    );
    let mut lines = lines.into_bytes();
    lines.extend(b"\xff\xfe not text\n");
    // The other computer chose this name.
    lines.extend(home.line("office", "e\x1b[2Jvil", "evilkey1").bytes());
    fs::write(home.keys(), &lines).unwrap();

    let peer = |share: &str, computer: &str, key: &str| json!({"share":share,"computer":computer,"key":key});
    let expected = [
        peer("office", "laptop", "firstkey"),
        peer("office", "laptop", "otherkey"),
        peer("printer", "unknown", "handmade"),
        peer("scan", "my old phone", "shortkey"),
        peer("office", "e\u{fffd}[2Jvil", "evilkey1"),
    ];
    assert_eq!(
        home.json(&["pair", "list", "--json"]),
        json!({"pairings":expected})
    );
    let out = home.run(&["pair", "list"]);
    assert_eq!(
        text(&out.stdout),
        "office laptop firstkey\noffice laptop otherkey\nprinter unknown handmade\nscan my old phone shortkey\noffice e\u{fffd}[2Jvil evilkey1\n"
    );
    assert_eq!(fs::read(home.keys()).unwrap(), lines);
}

/// Another group of this user, who may give a file to it.
fn other_group(own: u32) -> Option<u32> {
    let out = Command::new("id").arg("-G").output().unwrap();
    let all = text(&out.stdout);
    all.split_whitespace()
        .map(|id| id.parse().unwrap())
        .find(|id| *id != own)
}
#[test]
fn a_removed_pairing_leaves_the_rest_of_the_file_alone() {
    let home = Home::new();
    let before = b"ssh-rsa OLD me\r\n# my keys\n\n".to_vec();
    let gone = home.line("office", "laptop", "firstkey");
    let kept = home.line("office", "phone", "otherkey") + &home.line("scan", "laptop", "firstkey");
    let after = [kept.as_bytes(), b"\xff no text\nssh-ed25519 LAST me"].concat();
    // Some people keep the file elsewhere.
    let file = home.0.path().join("dotfile");
    fs::write(&file, [&before, gone.as_bytes(), &after].concat()).unwrap();
    symlink(&file, home.keys()).unwrap();
    let group = other_group(file.metadata().unwrap().gid());
    chown(&file, None, group).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
    let rights = |file: &PathBuf| {
        let meta = file.metadata().unwrap();
        (meta.mode(), meta.uid(), meta.gid())
    };
    let old = rights(&file);

    let out = home.run(&["pair", "remove", "office", "laptop"]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(fs::read(&file).unwrap(), [before, after].concat());
    assert_eq!(rights(&file), old);
    assert!(home.keys().is_symlink());

    let out = home.run(&["pair", "remove", "office", "laptop"]);
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("pair list"), "{out:?}");
}
#[test]
fn a_name_that_two_keys_have_is_not_enough() {
    let home = Home::new();
    let one = home.line("office", "laptop", "firstkey");
    let two = home.line("office", "laptop", "otherkey");
    fs::write(home.keys(), format!("{one}{two}")).unwrap();
    let out = home.run(&["pair", "remove", "office", "laptop"]);
    assert!(!out.status.success());
    let asked = text(&out.stderr);
    assert!(
        asked.contains("firstkey") && asked.contains("otherkey"),
        "{asked}"
    );
    assert_eq!(
        fs::read_to_string(home.keys()).unwrap(),
        format!("{one}{two}")
    );
    let out = home.run(&["pair", "remove", "office", "laptop", "otherkey"]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(fs::read_to_string(home.keys()).unwrap(), one);
}
#[test]
fn a_file_that_cannot_be_read_or_written_is_no_empty_list() {
    let home = Home::new();
    let line = home.line("office", "laptop", "firstkey");
    fs::write(home.keys(), &line).unwrap();
    // Root can open every file.
    if home.keys().metadata().unwrap().uid() == 0 {
        return;
    }
    let allow = |mode| fs::set_permissions(home.keys(), fs::Permissions::from_mode(mode));
    allow(0o400).unwrap();
    let remove = ["pair", "remove", "office", "laptop"];
    assert!(!home.run(&remove).status.success());
    allow(0o000).unwrap();
    for args in [&remove[..], &["pair", "list"], &["pair", "list", "--json"]] {
        let out = home.run(args);
        assert!(!out.status.success() && out.stdout.is_empty(), "{out:?}");
        assert!(text(&out.stderr).contains("administrator"), "{out:?}");
    }
    let status = home.json(&["status", "--json"]);
    assert!(status["pairings"]["error"].is_string(), "{status}");
    allow(0o600).unwrap();
    assert_eq!(fs::read_to_string(home.keys()).unwrap(), line);
}

/// Waits for a process that must end by itself soon.
fn ends(child: &mut Child) -> bool {
    (0..300).any(|_| {
        thread::sleep(Duration::from_millis(10));
        child.try_wait().unwrap().is_some()
    })
}
#[test]
fn a_removed_pairing_ends_the_open_sessions_of_its_share() {
    let home = Home::new();
    let printer = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = printer.local_addr().unwrap().port().to_string();
    let dir = home.dir().display().to_string();
    let mut lines = String::new();
    for share in ["office", "scan"] {
        let out = home.run(&["share", &dir, share, "ipp", &port]);
        assert!(out.status.success(), "{out:?}");
        lines += &home.line(share, "laptop", "firstkey");
    }
    fs::write(home.keys(), lines).unwrap();
    let connect = |share: &str| (home.serve(share), printer.accept().unwrap().0);
    let clients = || home.json(&["status", "--json"])["clients"].clone();
    let (mut office, mut job) = connect("office");
    let (mut scan, mut other) = connect("scan");
    assert_eq!(
        clients(),
        json!({"office":["10.0.0.7"],"scan":["10.0.0.7"]})
    );

    let out = home.run(&["pair", "remove", "office", "laptop"]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(clients(), json!({"scan":["10.0.0.7"]}));
    assert!(ends(&mut office), "the session goes on");
    assert_eq!(job.read(&mut [0]).unwrap(), 0);
    // This does not mean that the share is gone, so the others try again soon.
    let mut said = String::new();
    office.stderr.unwrap().read_to_string(&mut said).unwrap();
    assert_eq!(said, "PortRipple/IPP\n");
    // Another share, and a computer that is still paired.
    let (mut again, mut next) = connect("office");
    for (session, job) in [(&mut scan, &mut other), (&mut again, &mut next)] {
        let mut answer = [0; 2];
        job.write_all(b"OK").unwrap();
        let out = session.stdout.as_mut().unwrap();
        out.read_exact(&mut answer).unwrap();
        assert!(&answer == b"OK" && session.try_wait().unwrap().is_none());
        drop(session.stdin.take());
    }
}

#[test]
fn a_session_of_an_older_version_is_not_kept_secret() {
    let home = Home::new();
    fs::write(home.keys(), home.line("office", "laptop", "firstkey")).unwrap();
    // 0.4.7 locks an empty file and never looks for it again.
    let old = home.dir().join(".client-1-1-10.0.0.7-office");
    let held = fs::File::create(&old).unwrap();
    held.lock().unwrap();
    let out = home.run(&["pair", "remove", "office", "laptop"]);
    let said = text(&out.stderr);
    assert!(!out.status.success());
    assert!(
        said.contains("The pairing is removed.") && said.contains("stays open"),
        "{said}"
    );
    assert_eq!(
        home.json(&["pair", "list", "--json"]),
        json!({"pairings":[]})
    );
    let clients = home.json(&["status", "--json"])["clients"].clone();
    assert_eq!(clients, json!({"office":["10.0.0.7"]}));
}

/// A message to a session that serves a folder.
fn ask(to: &mut ChildStdin, request: &Value) {
    let body = request.to_string();
    to.write_all(&(body.len() as u32).to_be_bytes()).unwrap();
    to.write_all(body.as_bytes()).unwrap();
}
fn answer(from: &mut impl Read) -> Value {
    let mut size = [0; 4];
    from.read_exact(&mut size).unwrap();
    let mut body = vec![0; u32::from_be_bytes(size) as usize];
    from.read_exact(&mut body).unwrap();
    serde_json::from_slice(&body).unwrap()
}
#[test]
fn a_removed_pairing_ends_the_work_on_a_folder() {
    let home = Home::new();
    let disk = tempfile::tempdir().unwrap();
    let path = disk.path().to_str().unwrap();
    let out = home.run(&["storage", "share", "drop", "rw", path]);
    assert!(out.status.success(), "{out:?}");
    fs::write(home.keys(), home.line("drop", "laptop", "firstkey")).unwrap();
    const SIZE: u64 = 20_000_000;
    let large = fs::File::create(disk.path().join("large")).unwrap();
    large.set_len(SIZE).unwrap();
    let mut open = [(); 3].map(|()| {
        let mut session = home.serve("drop");
        let mut from = session.stdout.take().unwrap();
        from.read_exact(&mut [0; 19]).unwrap();
        (session.stdin.take().unwrap(), from, session)
    });
    // One waits, one sends a file and one gets a file.
    let [idle, up, down] = &mut open;
    ask(&mut idle.0, &json!("Session"));
    assert_eq!(answer(&mut idle.1), "Ready");
    ask(&mut up.0, &json!({"Put":["new",SIZE]}));
    assert_eq!(answer(&mut up.1), "Ready");
    up.0.write_all(&[1; 1000]).unwrap();
    ask(&mut down.0, &json!({"Get":"large"}));
    assert_eq!(answer(&mut down.1), json!({"Data":SIZE}));
    assert_eq!(fs::read_dir(disk.path()).unwrap().count(), 2);

    let out = home.run(&["pair", "remove", "drop", "laptop"]);
    assert!(out.status.success(), "{out:?}");
    // The session can end before it took all of this.
    let _ = up.0.write_all(&[1; 200_000]);
    for (_, from, session) in &mut open {
        assert!(ends(session), "a session goes on");
        // Without a word, so a computer that is still paired asks again.
        let mut rest = vec![];
        from.read_to_end(&mut rest).unwrap();
        assert!(rest.len() < SIZE as usize && !text(&rest).contains("Error"));
    }
    // Half of a file is not left.
    let files = fs::read_dir(disk.path()).unwrap();
    let names: Vec<_> = files.map(|f| f.unwrap().file_name()).collect();
    assert_eq!(names, ["large"]);
}

#[test]
fn an_agent_sees_the_pairings_and_previews_the_end_of_one() {
    let home = Home::new();
    let line = home.line("office", "laptop", "firstkey");
    fs::write(home.keys(), &line).unwrap();
    let peer = json!({"share":"office","computer":"laptop","key":"firstkey"});
    assert_eq!(home.json(&["status", "--json"])["pairings"], json!([peer]));
    // The name alone proves nothing, so the end of the key belongs to it.
    for (args, works) in [
        (["office", "laptop", "firstkey"], true),
        (["office", "laptop", "otherkey"], false),
        (["office", "phone", "firstkey"], false),
        (["scan", "laptop", "firstkey"], false),
    ] {
        let args = [&["plan", "unpair"], &args[..], &["--json"]].concat();
        assert_eq!(home.run(&args).status.success(), works, "{args:?}");
    }
    let call = |mode: &[&str], arguments: Value| {
        let mut server = Command::new(BIN)
            .env("HOME", home.0.path())
            .arg("mcp")
            .args(mode)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let params = json!({"name":"portripple_unpair","arguments":arguments,"_meta":{
            "io.modelcontextprotocol/protocolVersion":"2026-07-28",
            "io.modelcontextprotocol/clientCapabilities":{}}});
        let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":params});
        writeln!(server.stdin.take().unwrap(), "{request}").unwrap();
        let out = server.wait_with_output().unwrap();
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["result"].take()
    };
    let known = json!({"name":"office","computer":"laptop","key":"firstkey"});
    let mut sure = known.clone();
    sure["confirm"] = json!(true);
    let plan = call(&["--allow-write"], known);
    assert_eq!(plan["structuredContent"]["mode"], "preview", "{plan}");
    assert_eq!(call(&[], sure.clone())["isError"], true);
    assert_eq!(fs::read_to_string(home.keys()).unwrap(), line);
    assert_eq!(call(&["--allow-write"], sure)["isError"], false);
    assert_eq!(fs::read_to_string(home.keys()).unwrap(), "");
}
