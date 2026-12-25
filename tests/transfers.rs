//! Downloads and uploads of the command line over a network that breaks.
#![cfg(unix)]
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Child, Command, Output, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
const BIN: &str = env!("CARGO_BIN_EXE_portripple");
/// The largest part of a file that one request reads.
const PART: usize = 8 << 20;
/// A home folder with the share `s` of the folder `data` and a stand-in for ssh.
struct Net(tempfile::TempDir);
impl Net {
    fn new() -> Self {
        let net = Self(tempfile::tempdir().unwrap());
        for folder in ["data", "here"] {
            fs::create_dir(net.path(folder)).unwrap();
        }
        let ssh = net.path("ssh");
        fs::write(&ssh, include_str!("common/ssh.py")).unwrap();
        fs::set_permissions(ssh, fs::Permissions::from_mode(0o700)).unwrap();
        let mut share = net.command(BIN);
        share.args(["storage", "share", "s", "rw"]);
        assert!(share.arg(net.path("data")).status().unwrap().success());
        net
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }
    fn set(&self, name: &str, text: &str) {
        // The stand-in reads all the time and must not see an empty file.
        fs::write(self.path("next"), text).unwrap();
        fs::rename(self.path("next"), self.path(name)).unwrap();
    }
    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        // Without the real ssh, also when this folder is gone after a failure.
        command.env_clear().env("PATH", self.0.path());
        command.env("HOME", self.0.path()).env("PROGRAM", BIN);
        command.current_dir(self.path("here"));
        command.stderr(Stdio::piped());
        command
    }
    /// Moves the file `film` between the folder `here` and the share.
    fn start(&self, op: &str) -> Child {
        let mut command = self.command(BIN);
        command.args(["storage", op, "s", "film", "film"]);
        command.spawn().unwrap()
    }
    fn run(&self, op: &str) -> Output {
        self.start(op).wait_with_output().unwrap()
    }
    fn calls(&self) -> usize {
        fs::read(self.path("calls")).unwrap().len()
    }
    /// How often a request had this text.
    fn asked(&self, text: &str) -> usize {
        let requests = fs::read(self.path("requests")).unwrap_or_default();
        String::from_utf8_lossy(&requests).matches(text).count()
    }
    fn names(&self, folder: &str) -> Vec<String> {
        let entries = fs::read_dir(self.path(folder)).unwrap();
        let name = |e: std::io::Result<fs::DirEntry>| e.unwrap().file_name();
        entries.map(|e| name(e).into_string().unwrap()).collect()
    }
    /// A download that stands still in its second part.
    fn halfway(&self) -> Child {
        fs::write(self.path("data/film"), film()).unwrap();
        self.set("answer", "hold 10000000");
        let child = self.start("get");
        let files = || fs::read_dir(self.path("here")).unwrap().flatten();
        soon(|| files().any(|f| f.metadata().is_ok_and(|m| m.len() > PART as u64)));
        child
    }
}
/// One and a half parts, and no two places are the same.
fn film() -> Vec<u8> {
    let word = |i: u64| i.wrapping_mul(0x9e37_79b9_7f4a_7c15).to_le_bytes();
    (0..PART as u64 * 3 / 16).flat_map(word).collect()
}
fn soon(mut what: impl FnMut() -> bool) {
    let start = Instant::now();
    while !what() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "it takes too long"
        );
        sleep(Duration::from_millis(5));
    }
}
fn said(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}
#[test]
fn a_download_goes_on_where_it_stopped() {
    let net = Net::new();
    fs::write(net.path("data/film"), film()).unwrap();
    net.set("answer", "cut 10000000");
    let output = net.run("get");
    assert!(output.status.success(), "{}", said(&output));
    assert!(fs::read(net.path("here/film")).unwrap() == film());
    assert_eq!(net.names("here"), ["film"]);
    assert_eq!((net.calls(), net.asked("\"offset\":0,")), (2, 1));
    // The person who waits for the command learns why it takes longer.
    let why = "Connection lost, trying again: Connection reset by 10.0.0.5 port 22\n";
    assert_eq!(said(&output), why);
}
#[test]
fn an_upload_starts_again() {
    let net = Net::new();
    fs::write(net.path("here/film"), film()).unwrap();
    net.set("request", "cut 5000000");
    let output = net.run("put");
    assert!(output.status.success(), "{}", said(&output));
    assert!(fs::read(net.path("data/film")).unwrap() == film());
    assert_eq!((net.calls(), net.asked("\"Put\"")), (2, 2));
    soon(|| net.names("data") == ["film"]);
}
#[test]
fn an_upload_has_arrived_when_only_the_answer_was_lost() {
    let net = Net::new();
    net.set("here/film", "short");
    // The last of the answers: the start of the session, ready, ready, done.
    net.set("answer", "cut 45");
    let output = net.run("put");
    assert!(output.status.success(), "{}", said(&output));
    assert_eq!(net.names("data"), ["film"]);
    assert_eq!(net.calls(), 2);
}
#[test]
fn a_first_failure_is_reported_at_once() {
    let net = Net::new();
    let why = "ssh: connect to host studio port 22: Host is down\n";
    net.set("down", why);
    net.set("here/film", "short");
    for (op, calls) in [("put", 1), ("get", 2)] {
        let output = net.run(op);
        assert_eq!(output.status.code(), Some(1));
        assert!(said(&output).contains(why.trim()), "{}", said(&output));
        assert_eq!(net.calls(), calls);
        fs::remove_file(net.path("here/film")).ok();
    }
}
#[test]
fn a_file_that_changed_meanwhile_is_not_put_together() {
    // The second time, the server notices it in the middle of a part.
    for (left, rule) in [(film().len() - 8, "cut 0"), (PART, "hold 99999999")] {
        let net = Net::new();
        let child = net.halfway();
        fs::write(net.path("data/film"), &film()[..left]).unwrap();
        net.set("answer", rule);
        let output = child.wait_with_output().unwrap();
        let text = "Source changed during download";
        assert!(said(&output).contains(text), "{}", said(&output));
        assert_eq!((output.status.code(), net.calls()), (Some(1), 2));
        assert!(net.names("here").is_empty());
    }
}
#[test]
fn a_file_that_the_other_computer_cannot_read_ends_a_download() {
    let net = Net::new();
    fs::write(net.path("data/film"), film()).unwrap();
    net.set("answer", "end 3000000");
    let mut child = net.start("get");
    soon(|| child.try_wait().unwrap().is_some());
    let output = child.wait_with_output().unwrap();
    let text = "The other computer cannot go on with this file";
    assert!(said(&output).contains(text), "{}", said(&output));
    assert_eq!((output.status.code(), net.calls()), (Some(1), 2));
    assert!(net.names("here").is_empty());
}
#[test]
fn a_transfer_ends_when_the_other_computer_refuses() {
    for (paused, text) in [
        (true, "This share is paused."),
        (false, "me@studio: Permission denied (publickey)."),
    ] {
        let net = Net::new();
        let child = net.halfway();
        if paused {
            let share = net.path(".portripple/share-s.conf");
            let spec = fs::read_to_string(&share).unwrap();
            fs::write(share, format!("paused {spec}")).unwrap();
        } else {
            net.set("down", text);
        }
        net.set("answer", "cut 0");
        let output = child.wait_with_output().unwrap();
        assert!(said(&output).contains(text), "{}", said(&output));
        assert_eq!((output.status.code(), net.calls()), (Some(1), 2));
        assert!(net.names("here").is_empty());
    }
}
#[test]
fn an_older_server_sends_the_whole_file_again() {
    let net = Net::new();
    fs::write(net.path("data/film"), film()).unwrap();
    net.set("old", "");
    net.set("answer", "cut 10000000");
    let output = net.run("get");
    assert!(output.status.success(), "{}", said(&output));
    assert!(fs::read(net.path("here/film")).unwrap() == film());
    assert_eq!(net.names("here"), ["film"]);
    // It ends the first session, because it does not know the request.
    assert_eq!(net.calls(), 3);
}
/// Downloads with a limit for the size of a file, which stands for a full disk.
fn limited(net: &Net) -> Output {
    let script = "trap '' XFSZ; ulimit -f 8000; exec $PROGRAM storage get s film film";
    let mut command = net.command("/bin/sh");
    command.args(["-c", script]).output().unwrap()
}
#[test]
fn a_full_disk_ends_a_download() {
    let net = Net::new();
    fs::write(net.path("data/film"), film()).unwrap();
    let output = limited(&net);
    assert!(said(&output).contains("(os error 27)"), "{}", said(&output));
    assert_eq!((output.status.code(), net.calls()), (Some(1), 1));
    assert!(net.names("here").is_empty());
}
#[cfg(target_os = "linux")]
#[test]
fn a_file_that_does_not_fit_is_refused_at_once() {
    let net = Net::new();
    // Without data, so it needs no space itself.
    let file = fs::File::create(net.path("data/film")).unwrap();
    file.set_len(8 << 40).unwrap();
    let output = limited(&net);
    let text = "Not enough space on this computer";
    assert!(said(&output).contains(text), "{}", said(&output));
    assert!(net.names("here").is_empty());
}
