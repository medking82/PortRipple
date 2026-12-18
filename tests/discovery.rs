//! Hardware smoke test. Only INIT and authenticatorGetInfo are sent.
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
#[test]
#[ignore = "set PORTRIPPLE_TEST_VID and PORTRIPPLE_TEST_PID for an idle FIDO key"]
fn discover() {
    let dir = std::env::temp_dir().join(format!("portripple-discovery-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let vid = std::env::var("PORTRIPPLE_TEST_VID").unwrap();
    let pid = std::env::var("PORTRIPPLE_TEST_PID").unwrap();
    let exe = env!("CARGO_BIN_EXE_portripple");
    assert!(
        Command::new(exe)
            .arg("share")
            .arg(&dir)
            .args(["key", "fido", &vid, &pid])
            .status()
            .unwrap()
            .success()
    );
    let start = || {
        Command::new(env!("CARGO_BIN_EXE_portripple"))
            .arg("serve")
            .arg(&dir)
            .arg("key")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let mut child = start();
    let mut input = child.stdin.take().unwrap();
    let mut output = child.stdout.take().unwrap();
    let check = thread::spawn(move || {
        let mut msg = [0u8; 64];
        msg[..7].copy_from_slice(&[255, 255, 255, 255, 0x86, 0, 8]);
        msg[7..15].copy_from_slice(
            &std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs()
                .to_be_bytes(),
        );
        input.write_all(&msg).unwrap();
        let mut r = [0; 64];
        output.read_exact(&mut r).unwrap();
        assert_eq!(r[4], 0x86);
        assert_eq!(r[7..15], msg[7..15]);
        msg.fill(0);
        msg[..4].copy_from_slice(&r[15..19]);
        msg[4..8].copy_from_slice(&[0x90, 0, 1, 4]);
        input.write_all(&msg).unwrap();
        output.read_exact(&mut r).unwrap();
        assert_eq!(r[..4], msg[..4]);
        assert_eq!(r[4], 0x90);
        assert_eq!(r[7], 0);
        let mut left = u16::from_be_bytes([r[5], r[6]]).saturating_sub(57);
        while left > 0 {
            output.read_exact(&mut r).unwrap();
            left = left.saturating_sub(59);
        }
        input
    });
    let t = Instant::now();
    while !check.is_finished() {
        if t.elapsed() > Duration::from_secs(6) {
            let _ = child.kill();
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let pipe = check.join().unwrap();
    // Leave the first SSH-equivalent session open while another discovers the key.
    let mut other = start();
    let mut msg = [0; 64];
    msg[..7].copy_from_slice(&[255, 255, 255, 255, 0x86, 0, 8]);
    msg[7..15].copy_from_slice(b"probe002");
    other.stdin.as_mut().unwrap().write_all(&msg).unwrap();
    let mut reply = [0; 64];
    other
        .stdout
        .as_mut()
        .unwrap()
        .read_exact(&mut reply)
        .unwrap();
    assert_eq!(reply[4], 0x86);
    assert_eq!(reply[7..15], msg[7..15]);
    drop(other.stdin.take());
    assert!(other.wait().unwrap().success());
    drop(pipe);
    assert!(child.wait().unwrap().success());
    std::fs::remove_file(dir.join("fido.lock")).unwrap();
    std::fs::remove_file(dir.join("share-key.conf")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
