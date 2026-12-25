//! Pairs two computers with one short code. The sharing computer shows it and
//! the other one takes it. The code works once and for ten minutes.
//!
//! Both computers derive the same temporary SSH key from the code. OpenSSH lets
//! that key start `pair enroll` only, which exchanges the lasting public key for
//! the name of the share and a proof. The proof shows that the answer and the
//! SSH host key come from a computer that knows the code.
use crate::{alias, messages, port, sessions, shares};
use ed25519_compact::{KeyPair, Seed};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime},
};

const HELLO: &str = "PortRipple-pair";
/// Every Ed25519 public key starts like this in OpenSSH's encoding.
const ED25519: &str = "AAAAC3NzaC1lZDI1NTE5AAAAI";
const FOLDER: &str = "portripple";
/// The open code and the name of the computer that used it, in the profile.
const OPEN: &str = "pair.code";
const DONE: &str = "pair.done";
const TEMPORARY: &str = "PortRipple:pairing";
const MINUTES: u64 = 10;

pub const WRONG_CODE: &str = "This code is wrong, used or expired. Get a new one.";
pub const NO_SSH: &str = "The SSH server of this computer is off. On macOS turn on Remote Login. On Linux install openssh-server. On Windows add OpenSSH Server and start it.";
pub const NOT_ALLOWED: &str = "Windows did not allow the change. Create a new code and choose Yes.";
pub const UNREACHABLE: &str =
    "Cannot reach the other computer. Check that both are on the same network.";
pub const HIDDEN: &str = "Only an administrator can see the paired computers here. Run “portripple pair list” in a terminal that was opened as administrator.";
pub const STILL_OPEN: &str =
    "The pairing is removed. An old connection stays open until you restart this computer.";

fn err(text: &str) -> io::Error {
    io::Error::other(text)
}
fn key(text: &str) -> io::Result<&str> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'+' || b == b'/';
    if text.len() == 68 && text.starts_with(ED25519) && text.bytes().all(plain) {
        Ok(text)
    } else {
        Err(err(WRONG_CODE))
    }
}
fn word(text: &str) -> io::Result<&str> {
    match alias(text) {
        Ok(text) if text.len() <= 64 && !text.starts_with('.') => Ok(text),
        _ => Err(err(WRONG_CODE)),
    }
}
/// The account on the sharing computer. Windows allows spaces and any script.
fn account(text: &str) -> io::Result<&str> {
    let plain = |c: char| c.is_alphanumeric() || "._- ".contains(c);
    if text.is_empty()
        || text.chars().count() > 64
        || text.starts_with(['-', '.'])
        || text.trim() != text
        || !text.chars().all(plain)
    {
        return Err(err(WRONG_CODE));
    }
    Ok(text)
}
fn fields<const N: usize>(text: &str) -> io::Result<[String; N]> {
    let mut words = text.split_whitespace();
    if words.next() != Some(HELLO) || words.next() != Some("1") {
        return Err(err(WRONG_CODE));
    }
    let rest: Vec<String> = words.map(str::to_owned).collect();
    rest.try_into().map_err(|_| err(WRONG_CODE))
}
fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| err("OS randomness unavailable"))?;
    Ok(bytes)
}
fn hash(parts: &[&[u8]]) -> [u8; 32] {
    let mut sum = Sha256::new();
    for part in parts {
        sum.update(part);
    }
    sum.finalize().into()
}
/// HMAC-SHA-256.
fn hmac(key: &[u8; 32], text: &[u8]) -> [u8; 32] {
    let pad = |with: u8| {
        let mut block = [with; 64];
        for (b, k) in block.iter_mut().zip(key) {
            *b ^= k;
        }
        block
    };
    hash(&[&pad(0x5c), &hash(&[&pad(0x36), text])])
}
fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for part in bytes.chunks(3) {
        let n = part.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - part.len()));
        for i in 0..4 {
            let digit = ABC[(n >> (18 - 6 * i) & 63) as usize];
            out.push(if i <= part.len() { digit as char } else { '=' });
        }
    }
    out
}
/// A field of the SSH wire format.
fn put(out: &mut Vec<u8>, field: &[u8]) {
    out.extend((field.len() as u32).to_be_bytes());
    out.extend(field);
}
fn public(pair: &KeyPair) -> Vec<u8> {
    let mut out = vec![];
    put(&mut out, b"ssh-ed25519");
    put(&mut out, &*pair.pk);
    out
}
/// The private key file that OpenSSH reads.
fn private_key(pair: &KeyPair) -> String {
    let mut inner = vec![0; 8];
    put(&mut inner, b"ssh-ed25519");
    put(&mut inner, &*pair.pk);
    put(&mut inner, &*pair.sk);
    put(&mut inner, b"PortRipple");
    inner.extend((1u8..).take(inner.len().next_multiple_of(8) - inner.len()));
    let mut out = b"openssh-key-v1\0".to_vec();
    put(&mut out, b"none");
    put(&mut out, b"none");
    put(&mut out, b"");
    out.extend(1u32.to_be_bytes());
    put(&mut out, &public(pair));
    put(&mut out, &inner);
    let mut text = "-----BEGIN OPENSSH PRIVATE KEY-----\n".to_owned();
    for line in base64(&out).as_bytes().chunks(70) {
        text.extend(line.iter().map(|b| *b as char));
        text.push('\n');
    }
    text + "-----END OPENSSH PRIVATE KEY-----\n"
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Printer,
    Usb,
    Key,
    Folder,
    Input,
}
impl Kind {
    fn parse(text: &str) -> io::Result<Self> {
        Ok(match text {
            "ipp" => Self::Printer,
            "usbip" => Self::Usb,
            "fido" => Self::Key,
            "storage" => Self::Folder,
            "input" => Self::Input,
            _ => return Err(err(WRONG_CODE)),
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Printer => "ipp",
            Self::Usb => "usbip",
            Self::Key => "fido",
            Self::Folder => "storage",
            Self::Input => "input",
        }
    }
}

/// `me@192.168.1.20/K7QF-29XM-4TRA`: where to connect, and 60 random bits.
#[derive(Clone, PartialEq, Debug)]
struct Code {
    user: String,
    host: String,
    port: u16,
    secret: String,
}
impl Code {
    /// No I, L, O or U, which are easy to read as something else.
    const ABC: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    fn parse(text: &str) -> io::Result<Self> {
        let split = || {
            let (user, rest) = text.split_once('@')?;
            let rest: String = rest.split_whitespace().collect();
            let (host, secret) = rest.rsplit_once('/')?;
            let (host, number) = host.split_once(':').unwrap_or((host, "22"));
            let user = user.replace(['\r', '\n'], "");
            Some((user, host.to_owned(), port(number).ok()?, secret.to_owned()))
        };
        let (user, host, number, secret) = split().ok_or_else(|| err(WRONG_CODE))?;
        let secret: String = secret
            .chars()
            .filter(|c| *c != '-')
            .map(|c| match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                c => c,
            })
            .collect();
        if secret.len() != 12 || !secret.bytes().all(|b| Self::ABC.contains(&b)) {
            return Err(err(WRONG_CODE));
        }
        Ok(Self {
            user: account(user.trim())?.into(),
            host: word(&host)?.into(),
            port: number,
            secret,
        })
    }
    fn text(&self) -> String {
        let (s, port) = (
            &self.secret,
            match self.port {
                22 => String::new(),
                n => format!(":{n}"),
            },
        );
        format!(
            "{}@{}{port}/{}-{}-{}",
            self.user,
            self.host,
            &s[..4],
            &s[4..8],
            &s[8..]
        )
    }
}
fn temporary(secret: &str) -> KeyPair {
    KeyPair::from_seed(Seed::new(hash(&[b"PortRipple key\0", secret.as_bytes()])))
}
fn proof(secret: &str, host_key: &str, request: &str, answer: &str) -> String {
    let key = hash(&[b"PortRipple proof\0", secret.as_bytes()]);
    // None of the fields can hold a line break.
    let text = format!("{host_key}\n{}\n{answer}", request.trim_end());
    base64(&hmac(&key, text.as_bytes()))
}

fn computer() -> String {
    #[cfg(unix)]
    let name = {
        let mut buffer = [0u8; 256];
        // SAFETY: the buffer is writable for its length less the final zero.
        unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len() - 1) };
        let end = buffer.iter().position(|b| *b == 0).unwrap_or(0);
        String::from_utf8_lossy(&buffer[..end]).into_owned()
    };
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").unwrap_or_default();
    let name: String = name
        .split('.')
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(40)
        .collect();
    let name = name.trim_matches('-');
    if name.is_empty() { "computer" } else { name }.to_owned()
}
pub(crate) fn ssh_folder() -> io::Result<PathBuf> {
    let home = std::env::home_dir().filter(|h| h.is_absolute());
    Ok(home
        .ok_or_else(|| err("Missing home directory"))?
        .join(".ssh"))
}
#[cfg_attr(windows, allow(clippy::needless_pass_by_ref_mut))]
fn private(options: &mut fs::OpenOptions) -> &mut fs::OpenOptions {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
}
/// Replaces a file as a whole, so a failure leaves the old one.
pub(crate) fn replace(path: &Path, content: &[u8]) -> io::Result<()> {
    // Follow a link, as dotfile managers use them.
    let path = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let folder = path.parent().ok_or_else(crate::invalid)?;
    let mut next = tempfile::NamedTempFile::new_in(folder)?;
    next.write_all(content)?;
    if let Ok(meta) = path.metadata() {
        // Only root can give a file away, and only then this matters.
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, fchown};
            let _ = fchown(next.as_file(), Some(meta.uid()), Some(meta.gid()));
        }
        next.as_file().set_permissions(meta.permissions())?;
    }
    next.as_file().sync_all()?;
    next.persist(path).map_err(|e| e.error)?;
    Ok(())
}

/// The settings of the SSH server.
fn server_folder() -> PathBuf {
    #[cfg(unix)]
    let folder = "/etc/ssh".into();
    #[cfg(windows)]
    let folder =
        PathBuf::from(std::env::var_os("ProgramData").unwrap_or_else(|| r"C:\ProgramData".into()))
            .join("ssh");
    folder
}
#[cfg(unix)]
fn keys_file() -> io::Result<PathBuf> {
    Ok(ssh_folder()?.join("authorized_keys"))
}
#[cfg(windows)]
use windows::keys_file;

/// The first port of the SSH server. Distributions put changes in `.d` files.
fn server_port(etc: &Path) -> u16 {
    let mut files: Vec<PathBuf> = fs::read_dir(etc.join("sshd_config.d"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| f.path())
        .filter(|f| f.extension().is_some_and(|e| e == "conf"))
        .collect();
    files.sort();
    files.push(etc.join("sshd_config"));
    files
        .iter()
        .filter_map(|f| fs::read_to_string(f).ok())
        .find_map(|text| {
            text.lines().find_map(|line| {
                let mut words = line.split_whitespace();
                let name = words.next()?;
                name.eq_ignore_ascii_case("port")
                    .then(|| port(words.next()?).ok())?
            })
        })
        .unwrap_or(22)
}
/// The program that OpenSSH starts. An AppImage runs from a temporary mount, so
/// use the file itself.
pub(crate) fn program() -> io::Result<PathBuf> {
    let path = match std::env::var_os("APPIMAGE") {
        Some(image) if cfg!(target_os = "linux") => PathBuf::from(image),
        _ => crate::program()?,
    };
    if path
        .components()
        .any(|c| c.as_os_str() == "AppTranslocation")
    {
        return Err(err("Move PortRipple to Applications and open it again."));
    }
    Ok(path)
}
/// A path as the shell of the SSH server reads it, inside `command="..."`.
pub(crate) fn quoted(path: &Path) -> io::Result<String> {
    // Between double quotes, cmd still replaces %NAME%.
    #[cfg(windows)]
    let (bad, mark) = (['"', '%', '\n', '\r'], r#"\""#);
    #[cfg(unix)]
    let (bad, mark) = (['\'', '"', '\\', '\n', '\r'], "'");
    match path.to_str() {
        Some(p) if path.is_absolute() && !p.contains(bad) && !p.ends_with('\\') => {
            Ok(format!("{mark}{p}{mark}"))
        }
        _ => Err(err(
            "The path of PortRipple or its settings has a character that SSH commands cannot hold.",
        )),
    }
}

#[cfg(unix)]
fn host_key() -> io::Result<String> {
    let text = fs::read_to_string(server_folder().join("ssh_host_ed25519_key.pub"));
    let text = text.map_err(|_| err(NO_SSH))?;
    Ok(key(text.split_whitespace().nth(1).unwrap_or_default())?.into())
}
#[cfg(windows)]
use windows::host_key;
pub(crate) fn now() -> u64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    since.map_or(u64::MAX, |t| t.as_secs())
}
/// Makes the code that lets another computer use this share.
pub fn invite(dir: &Path, share: &str) -> io::Result<String> {
    kind_of(dir, share)?;
    host_key()?;
    #[cfg(windows)]
    windows::check_shell()?;
    let number = server_port(&server_folder());
    let local = ([127, 0, 0, 1], number).into();
    TcpStream::connect_timeout(&local, Duration::from_secs(2)).map_err(|_| err(NO_SSH))?;
    let user = ["USER", "LOGNAME", "USERNAME"]
        .iter()
        .find_map(|name| std::env::var(name).ok())
        .unwrap_or_default();
    // This selects the network interface of the LAN. It sends nothing.
    let socket = std::net::UdpSocket::bind(("0.0.0.0", 0))?;
    let host = match socket.connect(("192.0.2.1", 9)) {
        Ok(()) => socket.local_addr()?.ip().to_string(),
        Err(_) => format!("{}.local", computer()),
    };
    let digit = |b: &u8| Code::ABC[usize::from(b % 32)] as char;
    let code = Code {
        user,
        host,
        port: number,
        secret: random::<12>()?.iter().map(digit).collect(),
    };
    if Code::parse(&code.text()).is_err() {
        return Err(err("This account name cannot be used for pairing."));
    }
    let keys = keys_file()?;
    let opened = open(&keys, &program()?, dir, share, &code.secret);
    #[cfg(windows)]
    let opened = match opened {
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            windows::admit_elevated(dir, &base64(&public(&temporary(&code.secret))))
        }
        done => done,
    };
    if let Err(e) = opened {
        let _ = close_in(&keys, dir);
        return Err(e);
    }
    Ok(code.text())
}
fn kind_of(dir: &Path, share: &str) -> io::Result<Kind> {
    let spec = shares::load(shares::path(dir, share)?)?;
    let spec = spec.strip_prefix("paused ").unwrap_or(&spec);
    Kind::parse(spec.split_whitespace().next().unwrap_or_default())
}
fn open(keys: &Path, program: &Path, dir: &Path, share: &str, secret: &str) -> io::Result<()> {
    close_in(keys, dir)?;
    let deadline = now() + MINUTES * 60;
    replace(
        &dir.join(OPEN),
        format!("{deadline} {share} {secret}\n").as_bytes(),
    )?;
    admit(keys, program, dir, &base64(&public(&temporary(secret))))
}
/// Lets the temporary key start `pair enroll` and nothing else.
fn admit(keys: &Path, program: &Path, dir: &Path, key: &str) -> io::Result<()> {
    let command = format!("{} pair enroll {}", quoted(program)?, quoted(dir)?);
    add_key(keys, &command, key, TEMPORARY)
}
/// Ends the open code. Without its file, the temporary key is useless even if
/// its line stays in `authorized_keys`. On Windows that file can belong to
/// administrators, and the next code or a pairing removes the line.
fn close_in(keys: &Path, dir: &Path) -> io::Result<()> {
    for name in [OPEN, DONE] {
        match fs::remove_file(dir.join(name)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    drop_temporary(keys)
}
fn drop_temporary(keys: &Path) -> io::Result<()> {
    let Ok(old) = fs::read(keys) else {
        return Ok(());
    };
    let ours = |line: &[u8]| line.trim_ascii_end().ends_with(TEMPORARY.as_bytes());
    drop_lines(keys, &old, ours)
}
/// Every other line stays as it is.
fn drop_lines(keys: &Path, old: &[u8], gone: impl Fn(&[u8]) -> bool) -> io::Result<()> {
    let lines = old.split_inclusive(|b| *b == b'\n');
    let kept = lines.filter(|l| !gone(l)).collect::<Vec<_>>().concat();
    if kept.len() < old.len() {
        // Who cannot write to the file must not replace it either.
        fs::OpenOptions::new().append(true).open(keys)?;
        replace_keys(keys, &kept)?;
    }
    Ok(())
}
#[cfg(unix)]
use replace as replace_keys;
#[cfg(windows)]
use windows::replace_keys;
pub fn close(dir: &Path) -> io::Result<()> {
    close_in(&keys_file()?, dir)
}
/// The computer that used the code, once.
pub fn finished(dir: &Path) -> Option<String> {
    let name = fs::read_to_string(dir.join(DONE)).ok()?;
    let _ = fs::remove_file(dir.join(DONE));
    word(name.trim()).ok().map(str::to_owned)
}
/// Answers a computer that signed in with the temporary key.
fn enroll(
    keys: &Path,
    program: &Path,
    dir: &Path,
    host_key: &str,
    request: &str,
) -> io::Result<String> {
    let [peer, peer_key] = fields(request)?;
    word(&peer)?;
    key(&peer_key)?;
    // Only one connection can take the file, so the code works once.
    let taken = dir.join(format!("pair.{}", std::process::id()));
    fs::rename(dir.join(OPEN), &taken).map_err(|_| err(WRONG_CODE))?;
    let state = fs::read_to_string(&taken);
    close_in(keys, dir)?;
    fs::remove_file(taken)?;
    let state = state?;
    let words: Vec<&str> = state.split_whitespace().collect();
    let [deadline, share, secret] = words[..] else {
        return Err(err(WRONG_CODE));
    };
    if deadline.parse::<u64>().map_err(|_| err(WRONG_CODE))? < now() {
        return Err(err(WRONG_CODE));
    }
    let kind = kind_of(dir, share)?.name();
    let command = format!("{} serve {} {share}", quoted(program)?, quoted(dir)?);
    add_key(
        keys,
        &command,
        &peer_key,
        &format!("PortRipple:{share}:{peer}"),
    )?;
    replace(&dir.join(DONE), peer.as_bytes())?;
    let answer = format!("{HELLO} 1 {share} {kind} {}", computer());
    Ok(format!(
        "{answer} {}",
        proof(secret, host_key, request, &answer)
    ))
}
fn add_key(keys: &Path, command: &str, key: &str, comment: &str) -> io::Result<()> {
    crate::private_dir(keys.parent().ok_or_else(crate::invalid)?)?;
    let old = match fs::read(keys) {
        Ok(old) => old,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            // OpenSSH for Windows ignores a file with the wrong permissions.
            #[cfg(windows)]
            replace_keys(keys, b"")?;
            vec![]
        }
        Err(e) => return Err(e),
    };
    // OpenSSH uses the first line with a key. A second one would be ignored.
    if old.windows(key.len()).any(|w| w == key.as_bytes()) {
        return Err(err("authorized_keys already has this key."));
    }
    let mut file = private(fs::OpenOptions::new().append(true).create(true)).open(keys)?;
    let gap = if old.is_empty() || old.ends_with(b"\n") {
        ""
    } else {
        "\n"
    };
    // One write, so another program cannot add its line in the middle.
    let line = format!("{gap}restrict,command=\"{command}\" ssh-ed25519 {key} {comment}\n");
    file.write_all(line.as_bytes())?;
    file.sync_all()
}

/// A computer that can use a share of this one.
#[derive(Clone, PartialEq, Debug, serde::Serialize)]
pub struct Peer {
    pub share: String,
    /// The other computer chose this name, so it proves nothing.
    pub computer: String,
    /// The end of its public key, because two computers can have one name.
    pub key: String,
}
impl Peer {
    /// Belongs beside the name wherever a person sees it.
    pub fn end(&self) -> String {
        format!("…{}", self.key)
    }
}
/// The last word of a command and the text before it.
fn last_word(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_end();
    match text.chars().next_back()? {
        mark @ ('\'' | '"') => text[..text.len() - 1].rsplit_once(mark),
        _ => text.rsplit_once(char::is_whitespace),
    }
}
/// Reads a line of `authorized_keys` that starts `serve DIR SHARE` for this
/// profile. A person can have written it.
fn peer(dir: &Path, line: &[u8]) -> Option<Peer> {
    // OpenSSH knows no other escape in its options.
    let line = String::from_utf8_lossy(line).replace("\\\"", "\0");
    let line = line.trim_start();
    let mut quoted = false;
    let end = line.find(|c| {
        quoted ^= c == '"';
        !quoted && matches!(c, ' ' | '\t')
    })?;
    let (options, rest) = line.split_at(end);
    let start = options.to_ascii_lowercase().find("command=\"")? + 9;
    let command = options[start..].split('"').next()?.replace('\0', "\"");
    let (before, share) = last_word(&command)?;
    let (before, folder) = last_word(before)?;
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.into());
    if line.starts_with('#')
        || last_word(before)?.1 != "serve"
        || shares::check_name(share).is_err()
        || real(Path::new(folder)) != real(dir)
    {
        return None;
    }
    let mut words = rest.split_whitespace().skip(1);
    let key = words.next()?.trim_end_matches('=');
    let comment = words.collect::<Vec<_>>().join(" ");
    let ours = comment.strip_prefix("PortRipple:");
    let name = ours.and_then(|c| c.split_once(':'));
    let name = name.map_or(&comment[..], |(_, name)| name);
    Some(Peer {
        share: share.into(),
        computer: match name {
            "" => sessions::UNKNOWN.into(),
            name => crate::printable(name),
        },
        key: crate::printable(key.get(key.len().checked_sub(8)?..)?),
    })
}
fn read_keys(dir: &Path) -> io::Result<(PathBuf, Vec<u8>)> {
    // A test must not read the keys of the person who runs it.
    let keys = if cfg!(any(test, feature = "visual-tests")) {
        dir.join("authorized_keys")
    } else {
        keys_file()?
    };
    match fs::read(&keys) {
        Ok(text) => Ok((keys, text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok((keys, vec![])),
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Err(err(HIDDEN)),
        Err(e) => Err(e),
    }
}
/// The computers that can use the shares of this profile, the latest one last.
pub fn peers(dir: &Path) -> io::Result<Vec<Peer>> {
    let mut found = vec![];
    for line in read_keys(dir)?.1.split(|b| *b == b'\n') {
        found.extend(peer(dir, line).filter(|p| !found.contains(p)));
    }
    Ok(found)
}
/// Ends pairings with a share. The SSH server looks at a key only when a
/// computer signs in, so all sessions of the share end as well. Nobody knows
/// which of them belongs to which key.
pub fn unpair(dir: &Path, share: &str, gone: impl Fn(&Peer) -> bool) -> io::Result<()> {
    let (keys, old) = read_keys(dir)?;
    drop_lines(&keys, &old, |line| {
        peer(dir, line).is_some_and(|p| p.share == share && gone(&p))
    })?;
    if sessions::end(dir, share) {
        Ok(())
    } else {
        Err(err(STILL_OPEN))
    }
}

/// A share of another computer that this one is paired with.
#[derive(Clone, PartialEq, Debug)]
pub struct Link {
    pub alias: String,
    pub share: String,
    pub computer: String,
    pub kind: Kind,
    /// Where a printer or USB device appears on this computer.
    pub port: u16,
}
fn reachable(host: &str, port: u16) -> bool {
    (host, port)
        .to_socket_addrs()
        .into_iter()
        .flatten()
        .any(|to| TcpStream::connect_timeout(&to, Duration::from_secs(3)).is_ok())
}
/// Whether this can be a code. It connects to nothing.
pub fn check(code: &str) -> io::Result<()> {
    Code::parse(code).map(drop)
}
/// Takes a code and prepares this computer to use the share.
pub fn join(code: &str) -> io::Result<Link> {
    let code = Code::parse(code)?;
    if !reachable(&code.host, code.port) {
        return Err(err(UNREACHABLE));
    }
    let ssh = ssh_folder()?;
    let folder = ssh.join(FOLDER);
    crate::private_dir(&folder)?;
    let lasting = KeyPair::from_seed(Seed::new(random()?));
    let request = format!("{HELLO} 1 {} {}\n", computer(), base64(&public(&lasting)));
    let (host_key, answer) = ask(&folder, &code, &request)?;
    let [share, kind, peer] = checked(&code.secret, &host_key, &request, &answer)?;
    // The name survives a new address. The host key is checked either way.
    let name = format!("{peer}.local");
    let host = if reachable(&name, code.port) {
        &name
    } else {
        &code.host
    };
    let link = Link {
        alias: String::new(),
        share,
        kind: Kind::parse(&kind)?,
        computer: peer,
        port: 0,
    };
    save(&ssh, &code, host, &host_key, &lasting, link)
}
/// Sends the request over SSH. Returns the host key it met and the answer.
fn ask(folder: &Path, code: &Code, request: &str) -> io::Result<(String, String)> {
    let temp = tempfile::tempdir_in(folder)?;
    let (identity, known) = (temp.path().join("key"), temp.path().join("host"));
    let text = private_key(&temporary(&code.secret));
    private(fs::OpenOptions::new().write(true).create_new(true))
        .open(&identity)?
        .write_all(text.as_bytes())?;
    let option = |name: &str, path: &Path| {
        let path = path.to_str().ok_or_else(crate::invalid)?;
        let path = if cfg!(windows) {
            path.replace('\\', "/")
        } else {
            path.to_owned()
        };
        Ok::<_, io::Error>(format!("-o{name}=\"{}\"", path.replace('%', "%%")))
    };
    let mut command = Command::new("ssh");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
        .args(["-T", "-F", "none", "-oBatchMode=yes", "-oConnectTimeout=8"])
        // The proof decides whether this new host key is the right one.
        .args([
            "-oStrictHostKeyChecking=accept-new",
            "-oHostKeyAlias=portripple",
        ])
        .args(["-oHostKeyAlgorithms=ssh-ed25519", "-oHashKnownHosts=no"])
        .args(["-oIdentitiesOnly=yes", "-oIdentityAgent=none"])
        .args(["-oPreferredAuthentications=publickey"])
        .args(["-oServerAliveInterval=5", "-oServerAliveCountMax=2"])
        .arg(option("UserKnownHostsFile", &known)?)
        .arg(option("IdentityFile", &identity)?)
        .args(["-l", &code.user, "-p", &code.port.to_string(), &code.host]);
    let answer = match messages::ask(&mut command, request.as_bytes(), 1024)? {
        Ok(answer) => String::from_utf8(answer).map_err(|_| crate::invalid())?,
        Err((reason, text)) => {
            // SSH ignores a key file that others can read, and then reports a denial.
            let ignored = text.contains("UNPROTECTED PRIVATE KEY");
            let denied = text.contains("Permission denied") || text.contains(WRONG_CODE);
            return Err(if denied && !ignored {
                err(WRONG_CODE)
            } else if ignored {
                err("SSH ignores the temporary key because others can read it.")
            } else {
                reason.into()
            });
        }
    };
    let known = fs::read_to_string(known)?;
    let mut words = known.split_whitespace();
    match (words.next(), words.next(), words.next()) {
        (Some("portripple"), Some("ssh-ed25519"), Some(found)) => Ok((key(found)?.into(), answer)),
        _ => Err(err("The SSH server has no Ed25519 host key.")),
    }
}
/// The answer, if it comes from a computer that knows the code.
fn checked(secret: &str, host_key: &str, request: &str, answer: &str) -> io::Result<[String; 3]> {
    let [share, kind, peer, sent] = fields(answer)?;
    let text = format!("{HELLO} 1 {share} {kind} {peer}");
    if sent != proof(secret, host_key, request, &text) {
        return Err(err(
            "The other computer could not prove that it made this code.",
        ));
    }
    shares::check_name(&share)?;
    word(&peer)?;
    Ok([share, kind, peer])
}
fn save(
    ssh: &Path,
    code: &Code,
    host: &str,
    host_key: &str,
    lasting: &KeyPair,
    mut link: Link,
) -> io::Result<Link> {
    let folder = ssh.join(FOLDER);
    crate::private_dir(&folder)?;
    let mut base = format!("{}-{}", link.share, link.computer.to_lowercase());
    base.truncate(45);
    let known = |name: &str| folder.join(format!("{name}.known_hosts"));
    let line = |name: &str| format!("{name} ssh-ed25519 {host_key}\n");
    // Another computer with the same name gets its own entry.
    let name = (1..100)
        .map(|n| {
            if n == 1 {
                base.clone()
            } else {
                format!("{base}-{n}")
            }
        })
        .find(|name| match fs::read_to_string(known(name)) {
            Ok(old) => old == line(name),
            Err(e) => e.kind() == io::ErrorKind::NotFound,
        })
        .ok_or_else(crate::invalid)?;
    let paired = links_in(ssh);
    link.port = match paired.iter().find(|l| l.alias == name) {
        Some(old) => old.port,
        None => {
            let first = if link.kind == Kind::Usb { 13240 } else { 18631 };
            (first..first + 200)
                .find(|n| paired.iter().all(|l| l.port != *n))
                .ok_or_else(crate::invalid)?
        }
    };
    replace(&folder.join(&name), private_key(lasting).as_bytes())?;
    replace(&known(&name), line(&name).as_bytes())?;
    let config = format!(
        "# PortRipple {} {} {} {}\n\
         Host {name}\n    HostName {host}\n    Port {}\n    User \"{}\"\n    HostKeyAlias {name}\n    \
         HostKeyAlgorithms ssh-ed25519\n    UserKnownHostsFile ~/.ssh/{FOLDER}/{name}.known_hosts\n    \
         IdentityFile ~/.ssh/{FOLDER}/{name}\n    IdentitiesOnly yes\n",
        link.share,
        link.kind.name(),
        link.computer,
        link.port,
        code.port,
        code.user,
    );
    replace(&folder.join(format!("{name}.conf")), config.as_bytes())?;
    include(ssh)?;
    link.alias = name;
    Ok(link)
}
/// `Include` must be above the first `Host`, or it would belong to that host.
fn include(ssh: &Path) -> io::Result<()> {
    let line = format!("Include {FOLDER}/*.conf");
    let path = ssh.join("config");
    let old = match fs::read(&path) {
        Ok(old) => old,
        Err(e) if e.kind() == io::ErrorKind::NotFound => vec![],
        Err(e) => return Err(e),
    };
    if old
        .split(|b| *b == b'\n')
        .any(|l| l.trim_ascii() == line.as_bytes())
    {
        return Ok(());
    }
    let mut text = format!("{line}\n\n").into_bytes();
    text.extend(&old);
    replace(&path, &text)
}
fn links_in(ssh: &Path) -> Vec<Link> {
    let mut links: Vec<Link> = fs::read_dir(ssh.join(FOLDER))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|file| {
            let name = file.file_name();
            let name = name.to_str()?.strip_suffix(".conf")?;
            alias(name).ok()?;
            let text = fs::read_to_string(file.path()).ok()?;
            let head = text.lines().next()?.strip_prefix("# PortRipple ")?;
            let mut words = head.split(' ');
            Some(Link {
                alias: name.into(),
                share: words.next()?.into(),
                kind: Kind::parse(words.next()?).ok()?,
                computer: words.next()?.into(),
                port: port(words.next()?).ok()?,
            })
        })
        .collect();
    links.sort_by(|a, b| a.alias.cmp(&b.alias));
    links
}
pub fn links() -> Vec<Link> {
    ssh_folder().map(|ssh| links_in(&ssh)).unwrap_or_default()
}

/// Ends the use of a share of another computer. An entry that was set up by
/// hand only leaves the list, because its SSH settings belong to the user.
pub fn forget(dir: &Path, host: &str) -> io::Result<()> {
    #[cfg(feature = "desktop")]
    crate::mount::stop(host)?;
    crate::storage::close_idle(host);
    forget_in(&ssh_folder()?, dir, host)
}
fn forget_in(ssh: &Path, dir: &Path, host: &str) -> io::Result<()> {
    alias(host)?;
    let folder = ssh.join(FOLDER);
    if links_in(ssh).iter().any(|l| l.alias == host) {
        // The settings go last, so a failure leaves the entry on the page.
        for name in [
            host.to_owned(),
            format!("{host}.known_hosts"),
            format!("{host}.conf"),
        ] {
            match fs::remove_file(folder.join(name)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
    }
    let _ = fs::remove_file(dir.join(format!("link-{host}.lock")));
    let path = dir.join("storage-hosts");
    match fs::read_to_string(&path) {
        Ok(old) if old.lines().any(|l| l == host) => {
            let kept: String = old
                .lines()
                .filter(|l| *l != host)
                .map(|l| format!("{l}\n"))
                .collect();
            replace(&path, kept.as_bytes())
        }
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

pub fn cli(args: &[&str]) -> io::Result<()> {
    match args {
        ["invite", share] => {
            crate::print!("{}", invite(&crate::profile::default_dir()?, share)?);
            crate::eprint!("This code works once and for {MINUTES} minutes.");
        }
        ["join", code] => {
            let link = join(code)?;
            crate::print!("Paired with {}. SSH alias: {}", link.computer, link.alias);
        }
        ["list"] => {
            for p in peers(&crate::profile::default_dir()?)? {
                crate::print!("{} {} {}", p.share, p.computer, p.key);
            }
        }
        ["list", "--json"] => {
            let all = peers(&crate::profile::default_dir()?)?;
            let all = serde_json::json!({"pairings":all});
            crate::console::line(&crate::console::json(&all, false));
        }
        ["remove", share, computer, end @ ..] if end.len() < 2 => {
            let dir = crate::profile::default_dir()?;
            let mut found = peers(&dir)?;
            found.retain(|p| {
                p.share == *share && p.computer == *computer && end.iter().all(|end| p.key == *end)
            });
            match &found[..] {
                [] => return Err(err("No such pairing. See “portripple pair list”.")),
                [one] => unpair(&dir, share, |p| p == one)?,
                several => {
                    let keys: Vec<_> = several.iter().map(|p| &p.key[..]).collect();
                    return Err(io::Error::other(format!(
                        "Several computers have this name. Add the end of the key: {}",
                        keys.join(" or ")
                    )));
                }
            }
            crate::print!("{computer} can no longer use {share}.");
        }
        #[cfg(windows)]
        ["admit", dir, new] => {
            let keys = keys_file()?;
            drop_temporary(&keys)?;
            admit(&keys, &program()?, Path::new(dir), key(new)?)?;
        }
        ["enroll", dir] => {
            use std::io::BufRead;
            let mut request = String::new();
            io::stdin().lock().take(512).read_line(&mut request)?;
            let host_key = host_key()?;
            let dir = Path::new(dir);
            let answer = enroll(&keys_file()?, &program()?, dir, &host_key, &request)?;
            crate::print!("{answer}");
        }
        _ => return Err(crate::invalid()),
    }
    Ok(())
}

#[cfg(windows)]
mod windows {
    //! OpenSSH for Windows keeps the keys of administrators in one file that
    //! only they can open, and starts commands with cmd.
    use super::{NO_SSH, NOT_ALLOWED, err, key, quoted, server_folder, server_port, ssh_folder};
    use std::{
        fs,
        io::{self, Write},
        os::windows::{ffi::OsStrExt, process::CommandExt},
        path::{Path, PathBuf},
        process::Command,
        ptr::{null, null_mut},
    };
    const ADMINISTRATORS: &str = "S-1-5-32-544";
    const SYSTEM: &str = "S-1-5-18";
    const SHARED: &str = "administrators_authorized_keys";

    fn hidden(program: &str) -> Command {
        let mut command = Command::new(program);
        command.creation_flags(0x08000000);
        command
    }
    /// The file that the SSH server reads for this account. The group is listed
    /// for an administrator even while Windows withholds its rights.
    pub fn keys_file() -> io::Result<PathBuf> {
        let config = fs::read_to_string(server_folder().join("sshd_config")).unwrap_or_default();
        let shared = config
            .lines()
            .any(|l| !l.trim_start().starts_with('#') && l.contains(SHARED));
        if shared {
            let out = hidden("whoami")
                .args(["/groups", "/fo", "csv", "/nh"])
                .output()?;
            if String::from_utf8_lossy(&out.stdout).contains(&format!("\"{ADMINISTRATORS}\"")) {
                return Ok(server_folder().join(SHARED));
            }
        }
        Ok(ssh_folder()?.join("authorized_keys"))
    }
    /// Only administrators can read the key file, so ask the server itself.
    pub fn host_key() -> io::Result<String> {
        let number = server_port(&server_folder()).to_string();
        let out = hidden("ssh-keyscan")
            .args(["-T", "3", "-t", "ed25519", "-p", &number, "127.0.0.1"])
            .output()
            .map_err(|_| err(NO_SSH))?;
        let text = String::from_utf8_lossy(&out.stdout);
        let found = text
            .lines()
            .find_map(|l| l.split_once(" ssh-ed25519 ").map(|(_, k)| k.trim()));
        Ok(key(found.ok_or_else(|| err(NO_SSH))?)?.into())
    }
    pub fn check_shell() -> io::Result<()> {
        let out = hidden("reg")
            .args(["query", r"HKLM\SOFTWARE\OpenSSH", "/v", "DefaultShell"])
            .output()?;
        let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
        if out.status.success() && !text.trim_end().ends_with("cmd.exe") {
            return Err(err(
                "The SSH server uses another shell than cmd.exe. Remove DefaultShell from HKLM\\SOFTWARE\\OpenSSH, or pair by hand.",
            ));
        }
        Ok(())
    }
    /// Replaces the keys. The shared file must be closed to other accounts, and
    /// is so before it holds anything.
    pub fn replace_keys(path: &Path, content: &[u8]) -> io::Result<()> {
        if !path.ends_with(SHARED) {
            return super::replace(path, content);
        }
        let folder = path.parent().ok_or_else(crate::invalid)?;
        let mut next = tempfile::NamedTempFile::new_in(folder)?;
        let done = hidden("icacls")
            .arg(next.path())
            .args(["/inheritance:r", "/grant:r"])
            .args([format!("*{SYSTEM}:F"), format!("*{ADMINISTRATORS}:F")])
            .output()?;
        if !done.status.success() {
            return Err(err(NOT_ALLOWED));
        }
        next.write_all(content)?;
        next.as_file().sync_all()?;
        next.persist(path).map_err(|e| e.error)?;
        Ok(())
    }

    #[repr(C)]
    struct Execute {
        size: u32,
        mask: u32,
        window: *mut (),
        verb: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show: i32,
        instance: *mut (),
        list: *mut (),
        class: *const u16,
        class_key: *mut (),
        hot_key: u32,
        icon: *mut (),
        process: *mut (),
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteExW(info: *mut Execute) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn WaitForSingleObject(handle: *mut (), milliseconds: u32) -> u32;
        fn GetExitCodeProcess(handle: *mut (), code: *mut u32) -> i32;
        fn CloseHandle(handle: *mut ()) -> i32;
    }
    fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
        text.encode_wide().chain([0]).collect()
    }
    /// Runs `pair admit` after Windows asked the user. The key is public.
    pub fn admit_elevated(dir: &Path, key: &str) -> io::Result<()> {
        quoted(dir)?;
        let program = wide(super::program()?.as_os_str());
        let verb = wide("runas".as_ref());
        let line = wide(format!("pair admit \"{}\" {key}", dir.display()).as_ref());
        let mut info = Execute {
            size: size_of::<Execute>() as u32,
            // Keep the process handle and return only when the prompt is done.
            mask: 0x40 | 0x100,
            window: null_mut(),
            verb: verb.as_ptr(),
            file: program.as_ptr(),
            parameters: line.as_ptr(),
            directory: null(),
            show: 0,
            instance: null_mut(),
            list: null_mut(),
            class: null(),
            class_key: null_mut(),
            hot_key: 0,
            icon: null_mut(),
            process: null_mut(),
        };
        let mut code = 1;
        // SAFETY: the strings end in zero and outlive the call. The handle is
        // valid after success and closed once.
        unsafe {
            if ShellExecuteExW(&mut info) == 0 || info.process.is_null() {
                return Err(err(NOT_ALLOWED));
            }
            WaitForSingleObject(info.process, 30_000);
            GetExitCodeProcess(info.process, &mut code);
            CloseHandle(info.process);
        }
        if code == 0 {
            Ok(())
        } else {
            Err(err(NOT_ALLOWED))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const HOST: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    fn link(kind: Kind) -> Link {
        Link {
            alias: String::new(),
            share: "office".into(),
            computer: "Studio".into(),
            kind,
            port: 0,
        }
    }
    #[test]
    fn codes_reject_anything_else() {
        let code = Code::parse("me@10.0.0.5/K7QF-29XM-4TRA").unwrap();
        assert_eq!(code.text(), "me@10.0.0.5/K7QF-29XM-4TRA");
        assert_eq!(Code::parse(" me@10.0.0.5/\nk7qf 29xm4tra ").unwrap(), code);
        let other = Code::parse("me@studio.local:2200/OIL0-0000-0000").unwrap();
        assert_eq!(other.text(), "me@studio.local:2200/0110-0000-0000");
        // Windows account names can hold spaces and other scripts.
        for user in ["Marie Curie", "小明"] {
            let text = format!("{user}@10.0.0.5/K7QF-29XM-4TRA");
            let code = Code::parse(&format!(" {text}\n")).unwrap();
            assert_eq!((code.user.as_str(), code.text()), (user, text));
        }
        for bad in [
            "",
            "K7QF-29XM-4TRA",
            "me@10.0.0.5/K7QF-29XM-4TR",
            "me@10.0.0.5/K7QF-29XM-4TRAA",
            "me@10.0.0.5/K7QF-29XM-4TRU",
            "me@10.0.0.5:0/K7QF-29XM-4TRA",
            "-oProxyCommand=x@10.0.0.5/K7QF-29XM-4TRA",
            "me@-x/K7QF-29XM-4TRA",
            "a;b@10.0.0.5/K7QF-29XM-4TRA",
            "me@a%h/K7QF-29XM-4TRA",
            "me\\you@10.0.0.5/K7QF-29XM-4TRA",
            "%h@10.0.0.5/K7QF-29XM-4TRA",
            "@10.0.0.5/K7QF-29XM-4TRA",
            "a\"b@10.0.0.5/K7QF-29XM-4TRA",
        ] {
            assert!(Code::parse(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn standard_encodings() {
        for (text, out) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v")] {
            assert_eq!(base64(text.as_bytes()), out);
        }
        // RFC 4231, test case 1. Zeros fill the short key to the block size.
        let mut key = [0; 32];
        key[..20].fill(0x0b);
        let mac = hmac(&key, b"Hi There");
        assert_eq!(mac[..4], [0xb0, 0x34, 0x4c, 0x61]);
        assert_eq!(mac[28..], [0x2e, 0x32, 0xcf, 0xf7]);
        assert!(super::key(&base64(&public(&temporary("x")))).is_ok());
    }
    #[test]
    fn saving_keeps_the_ssh_config() {
        let t = tempfile::tempdir().unwrap();
        let ssh = t.path();
        fs::write(ssh.join("config"), "Host other\n    User me").unwrap();
        let code = Code::parse("me@10.0.0.5/K7QF-29XM-4TRA").unwrap();
        let pair = temporary("a");
        let add = |host_key: &str, kind| {
            save(ssh, &code, "10.0.0.5", host_key, &pair, link(kind)).unwrap()
        };
        let first = add(HOST, Kind::Printer);
        assert_eq!((first.alias.as_str(), first.port), ("office-studio", 18631));
        // Pairing again keeps the entry.
        assert_eq!(add(HOST, Kind::Printer), first);
        assert_eq!(
            fs::read_to_string(ssh.join("config")).unwrap(),
            "Include portripple/*.conf\n\nHost other\n    User me"
        );
        // Another computer with the same name does not replace it.
        let second = add(&HOST.replace("AAAAAAAA", "BBBBBBBB"), Kind::Printer);
        assert_eq!(
            (second.alias.as_str(), second.port),
            ("office-studio-2", 18632)
        );
        assert_eq!(links_in(ssh), [first.clone(), second.clone()]);
        // OpenSSH can read the key.
        let out = Command::new("ssh-keygen")
            .args(["-y", "-P", "", "-f"])
            .arg(ssh.join("portripple/office-studio"))
            .output()
            .unwrap();
        let found = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(found.contains(&base64(&public(&pair))), "{out:?}");
        #[cfg(feature = "desktop")]
        {
            let dir = tempfile::tempdir().unwrap();
            let list = dir.path().join("storage-hosts");
            fs::write(&list, "by-hand\nother\n").unwrap();
            forget_in(ssh, dir.path(), &first.alias).unwrap();
            assert_eq!(links_in(ssh), [second]);
            assert_eq!(fs::read_dir(ssh.join(FOLDER)).unwrap().count(), 3);
            assert_eq!(fs::read_to_string(&list).unwrap(), "by-hand\nother\n");
            // A key that PortRipple did not make stays.
            fs::write(ssh.join(FOLDER).join("by-hand"), "key").unwrap();
            forget_in(ssh, dir.path(), "by-hand").unwrap();
            assert_eq!(fs::read_to_string(&list).unwrap(), "other\n");
            assert!(ssh.join(FOLDER).join("by-hand").exists());
            assert!(forget_in(ssh, dir.path(), "../config").is_err());
        }
    }
    #[test]
    fn a_code_opens_one_share_once() {
        let t = tempfile::tempdir().unwrap();
        let (ssh, dir) = (t.path().join("ssh"), t.path().join("profile"));
        crate::private_dir(&ssh).unwrap();
        crate::private_dir(&dir).unwrap();
        fs::write(dir.join("share-office.conf"), "ipp 8631\n").unwrap();
        let keys = ssh.join("authorized_keys");
        fs::write(&keys, "ssh-rsa OLD me").unwrap();
        #[cfg(unix)]
        let (program, mark) = (Path::new("/opt/Port Ripple/portripple"), "'");
        #[cfg(windows)]
        let (program, mark) = (Path::new(r"C:\Port Ripple\portripple.exe"), r#"\""#);
        let secret = "K7QF29XM4TRA";
        let peer = base64(&public(&temporary("peer")));
        let request = format!("{HELLO} 1 laptop {peer}\n");
        let run = |request: &str| enroll(&keys, program, &dir, HOST, request);

        assert!(run(&request).is_err(), "no open code");
        open(&keys, program, &dir, "office", secret).unwrap();
        open(&keys, program, &dir, "office", secret).unwrap();
        let text = fs::read_to_string(&keys).unwrap();
        assert_eq!(text.matches("pair enroll").count(), 1);
        assert!(run("PortRipple-pair 1 a\"b x\n").is_err());
        let answer = run(&request).unwrap();
        assert!(run(&request).is_err(), "used code");
        assert_eq!(
            fs::read_to_string(&keys).unwrap(),
            format!(
                "ssh-rsa OLD me\nrestrict,command=\"{mark}{}{mark} serve {mark}{}{mark} office\" ssh-ed25519 {peer} PortRipple:office:laptop\n",
                program.display(),
                dir.display()
            )
        );
        assert_eq!(fs::read_to_string(dir.join(DONE)).unwrap(), "laptop");

        // Only the computer that knows the code can answer, with its own key.
        let good = checked(secret, HOST, &request, &answer).unwrap();
        assert_eq!(good[..2], ["office", "ipp"]);
        let fake = HOST.replace("AAAAAAAA", "BBBBBBBB");
        assert!(checked(secret, &fake, &request, &answer).is_err());
        assert!(checked("K7QF29XM4TRB", HOST, &request, &answer).is_err());
        let changed = answer.replace(" ipp ", " fido ");
        assert!(checked(secret, HOST, &request, &changed).is_err());

        open(&keys, program, &dir, "office", secret).unwrap();
        fs::write(dir.join(OPEN), format!("1 office {secret}\n")).unwrap();
        assert!(run(&request).is_err(), "expired code");
        assert!(!fs::read_to_string(&keys).unwrap().contains("enroll"));
        let bad = if cfg!(windows) { r"C:\%a%" } else { "/a'b" };
        assert!(open(&keys, Path::new(bad), &dir, "office", secret).is_err());
    }
    #[test]
    fn a_new_pairing_is_listed_until_it_is_removed() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path();
        fs::write(dir.join("share-office.conf"), "ipp 8631\n").unwrap();
        let (keys, _) = read_keys(dir).unwrap();
        let program = Path::new(if cfg!(windows) {
            r"C:\Port Ripple\portripple.exe"
        } else {
            "/opt/Port Ripple/portripple"
        });
        open(&keys, program, dir, "office", "K7QF29XM4TRA").unwrap();
        assert_eq!(peers(dir).unwrap(), []);
        let key = base64(&public(&temporary("peer")));
        let request = format!("{HELLO} 1 laptop {key}\n");
        enroll(&keys, program, dir, HOST, &request).unwrap();
        let laptop = Peer {
            share: "office".into(),
            computer: "laptop".into(),
            key: key[key.len() - 8..].into(),
        };
        assert_eq!(peers(dir).unwrap(), [laptop]);
        unpair(dir, "office", |_| true).unwrap();
        assert_eq!(fs::read(&keys).unwrap(), b"");
    }
    #[test]
    fn finds_the_server_port() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(server_port(t.path()), 22);
        fs::write(t.path().join("sshd_config"), "#Port 22\nPort 2200\n").unwrap();
        assert_eq!(server_port(t.path()), 2200);
        fs::create_dir(t.path().join("sshd_config.d")).unwrap();
        fs::write(t.path().join("sshd_config.d/a.conf"), "port 2300\n").unwrap();
        assert_eq!(server_port(t.path()), 2300);
    }
}
