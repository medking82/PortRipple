//! CLI and stdio MCP share a single allowlist. No subprocess command strings.
use crate::{
    desktop::{model, update},
    scheduler::Pool,
    sessions, shares,
};
use serde_json::{Map, Value, json};
use std::{
    fs,
    io::{self, BufRead, Read, Write},
    path::{Path, PathBuf},
};
const VERSION: &str = env!("CARGO_PKG_VERSION");
type JsonObject = Map<String, Value>;
fn bad() -> io::Error {
    io::Error::other("Invalid arguments. See --help or tools/list")
}
fn dir() -> io::Result<PathBuf> {
    crate::profile::default_dir()
}
fn atomic(path: &Path, mut source: impl Read, executable: bool) -> io::Result<()> {
    let mut next = tempfile::NamedTempFile::new_in(path.parent().ok_or_else(bad)?)?;
    io::copy(&mut source, &mut next)?;
    if executable {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            next.as_file()
                .set_permissions(fs::Permissions::from_mode(0o755))?;
        }
    }
    next.as_file().sync_all()?;
    next.persist(path)?;
    Ok(())
}
fn identical(a: &Path, b: &Path) -> io::Result<bool> {
    let (mut left, mut right) = (fs::File::open(a)?, fs::File::open(b)?);
    let (mut x, mut y) = ([0; 16384], [0; 16384]);
    loop {
        let n = left.read(&mut x)?;
        if n == 0 {
            return Ok(right.read(&mut y)? == 0);
        }
        right.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
    }
}
fn install(base: &Path, rollback: bool, apply: bool) -> io::Result<Value> {
    let bin = base
        .join("agent")
        .join(format!("portripple{}", std::env::consts::EXE_SUFFIX));
    let backup = bin.with_extension("previous");
    let source = if rollback {
        backup.clone()
    } else {
        std::env::current_exe()?
    };
    let _guard = if apply {
        crate::private_dir(bin.parent().unwrap())?;
        Some(crate::lease(base, "agent-install")?)
    } else {
        None
    };
    if !source.is_file() || source.is_symlink() || bin.is_symlink() {
        return Err(io::Error::other("No regular installation source or backup"));
    }
    let current = bin.try_exists()?;
    let change = !current
        || fs::metadata(&bin)?.len() != fs::metadata(&source)?.len()
        || !identical(&bin, &source)?;
    if apply && change {
        if current && !rollback {
            atomic(&backup, fs::File::open(&bin)?, true)?;
        }
        atomic(&bin, fs::File::open(&source)?, true)?;
    }
    Ok(
        json!({"command":bin,"args":["mcp"],"changed":apply && change,"would_change":change,"backup":backup.is_file(),"scope":"user-cli-mcp"}),
    )
}
fn pool_file(name: &str) -> io::Result<PathBuf> {
    if name.is_empty()
        || name.len() > 48
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(bad());
    }
    Ok(dir()?.join(format!("pool-{name}.txt")))
}
fn validate(value: &str) -> io::Result<()> {
    if value.starts_with('@') || value.len() > 1040 || value.contains(['\n', '\r']) {
        return Err(bad());
    }
    Pool::new(value).map(|_| ()).map_err(|_| bad())
}
pub fn load_pool(name: &str) -> io::Result<String> {
    let path = pool_file(name)?;
    if path.is_symlink() || fs::metadata(&path)?.len() > 1040 {
        return Err(bad());
    }
    let value = fs::read_to_string(path)?;
    validate(&value)?;
    Ok(value)
}
fn pools(base: &Path) -> io::Result<Value> {
    let mut out = JsonObject::new();
    if base.exists() {
        for item in fs::read_dir(base)? {
            let item = item?;
            if let Some(name) = item
                .file_name()
                .to_str()
                .and_then(|s| s.strip_prefix("pool-"))
                .and_then(|s| s.strip_suffix(".txt"))
            {
                out.insert(
                    name.to_owned(),
                    match load_pool(name) {
                        Ok(hosts) => {
                            json!(hosts.split(',').map(str::trim).collect::<Vec<_>>())
                        }
                        Err(_) => json!({"error":"Unreadable pool. Save it again"}),
                    },
                );
            }
        }
    }
    Ok(json!({"pools":out}))
}
fn report(base: &Path, cmd: &str) -> io::Result<Value> {
    let grants = if base.exists() {
        model::grants(base)?
    } else {
        vec![]
    };
    let mut result = json!({"version":VERSION,"platform":std::env::consts::OS,"arch":std::env::consts::ARCH,
    "shares":grants.iter().map(|g|json!({"name":g.title,"endpoint":g.detail})).collect::<Vec<_>>(),
    "clients":sessions::clients(base)});
    #[cfg(target_os = "linux")]
    {
        result["remote_keys"] = json!(
            crate::remote::keys(base)
                .into_iter()
                .map(|(host, id, online)| json!({"alias":host,"id":id,"connected":online}))
                .collect::<Vec<_>>()
        );
        result["hid_socket"] =
            json!(crate::endpoint(true).exists() || crate::endpoint(false).exists());
    }
    if cmd != "status" {
        let rows = model::devices(&grants)?;
        result["devices"]=json!(rows.iter().map(|r|json!({"name":r.title,"kind":format!("{:?}",r.kind),"detail":r.detail,"share":r.grant})).collect::<Vec<_>>());
    }
    if cmd == "doctor" {
        result["ssh_found"] =
            json!(
                std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|p| p
                    .join(format!("ssh{}", std::env::consts::EXE_SUFFIX))
                    .is_file()))
            );
        result["state_directory_exists"] = json!(base.is_dir());
        result["scheduling"] = pools(base)?;
        result["hid_enumeration"] = json!(hidapi::HidApi::new().is_ok());
    }
    Ok(result)
}
struct Op(&'static str, &'static str, &'static [&'static str], bool);
const OPS: &[Op] = &[
    Op(
        "status",
        "List granted endpoints, connected peers and Linux remote keys",
        &[],
        false,
    ),
    Op(
        "doctor",
        "Check SSH availability, HID enumeration, USB inventory, peers and pools",
        &[],
        false,
    ),
    Op(
        "devices",
        "Enumerate local USB hardware and show remote keys separately",
        &[],
        false,
    ),
    Op(
        "pools",
        "List saved failover pools of SSH aliases",
        &[],
        false,
    ),
    Op(
        "pool",
        "Save 1–8 comma-separated pinned SSH aliases in priority order. Use @name on next client or key-auto start",
        &["name", "hosts"],
        true,
    ),
    Op(
        "configure",
        "Create a local grant. Set spec to fido VID PID, ipp PORT, or usbip PORT BUS_ID. SSH pairing is separate",
        &["name", "spec"],
        true,
    ),
    Op(
        "revoke",
        "Remove a local grant for new sessions",
        &["name"],
        true,
    ),
    Op(
        "install",
        "Install the running CLI and MCP executable for this user; keep the previous copy",
        &[],
        true,
    ),
    Op(
        "rollback",
        "Restore previous user CLI and MCP executable",
        &[],
        true,
    ),
    Op(
        "update",
        "Check signed desktop updates. Applying opens an installer or replaces the running AppImage",
        &[],
        true,
    ),
];
fn execute(op: &Op, args: &JsonObject, allow: bool) -> io::Result<Value> {
    let apply = match args.get("confirm") {
        None => false,
        Some(Value::Bool(v)) if op.3 && allow => *v,
        _ => return Err(bad()),
    };
    if args
        .keys()
        .any(|k| k != "confirm" && !op.2.contains(&k.as_str()))
    {
        return Err(bad());
    }
    let get = |k: &str| {
        args.get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.len() <= 1040)
            .ok_or_else(bad)
    };
    let base = dir()?;
    let mut data = match op.0 {
        "status" | "devices" | "doctor" => report(&base, op.0)?,
        "pools" => pools(&base)?,
        "pool" => {
            let name = get("name")?;
            let path = pool_file(name)?;
            let hosts = get("hosts")?;
            validate(hosts)?;
            if apply {
                crate::private_dir(&base)?;
                atomic(&path, hosts.as_bytes(), false)?;
            }
            json!({"pool":name,"hosts":hosts,"reference":format!("@{name}"),"effective":"next_start"})
        }
        "configure" => {
            let name = get("name")?;
            let spec = get("spec")?.split_whitespace().collect::<Vec<_>>();
            if apply {
                crate::private_dir(&base)?;
                shares::add(&base, name, &spec)?;
            } else {
                shares::preview(&base, name, &spec)?;
            }
            json!({"grant":name,"endpoint":spec})
        }
        "revoke" => {
            let name = get("name")?;
            if !model::grants(&base)?.iter().any(|g| g.title == name) {
                return Err(io::Error::other("Unknown grant"));
            }
            if apply {
                shares::remove(&base, name)?;
            }
            json!({"grant":name})
        }
        "install" | "rollback" => install(&base, op.0 == "rollback", apply)?,
        "update" => update::agent_update(apply)?,
        _ => return Err(bad()),
    };
    if op.3 {
        data["mode"] = json!(if apply { "apply" } else { "preview" });
    }
    Ok(data)
}
fn message(e: io::Error) -> String {
    let text = e.to_string();
    if text.starts_with("PortRipple: LAN") {
        bad().to_string()
    } else {
        text
    }
}
fn command(args: &[&str]) -> io::Result<Value> {
    let mut words = args
        .iter()
        .copied()
        .filter(|s| *s != "--json" && *s != "--apply")
        .collect::<Vec<_>>();
    let apply = args.contains(&"--apply");
    if words.first() == Some(&"plan") {
        if apply {
            return Err(bad());
        }
        words.remove(0);
    }
    let (name, values) = words.split_first().ok_or_else(bad)?;
    let op = OPS.iter().find(|o| o.0 == *name).ok_or_else(bad)?;
    let mut input = JsonObject::new();
    if op.0 == "configure" && values.len() >= 2 {
        input.insert("name".into(), json!(values[0]));
        input.insert("spec".into(), json!(values[1..].join(" ")));
    } else {
        if values.len() != op.2.len() {
            return Err(bad());
        }
        for (key, val) in op.2.iter().zip(values) {
            input.insert((*key).into(), json!(val));
        }
    }
    if apply {
        input.insert("confirm".into(), json!(true));
    }
    execute(op, &input, true)
}
pub fn cli(args: &[&str]) -> io::Result<()> {
    match command(args) {
        Ok(value) => {
            if args.contains(&"--json") {
                crate::console::line(&crate::console::json(&value, false))
            } else {
                crate::console::line(&crate::console::json(&value, true))
            }
            Ok(())
        }
        Err(e) if args.contains(&"--json") => {
            crate::console::line(&crate::console::json(&json!({"error":message(e)}), false));
            Err(io::Error::other("Agent command failed"))
        }
        Err(e) => Err(e),
    }
}
/// Protocol versions with an `initialize` handshake, oldest first.
const HANDSHAKE: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];
/// The version that names itself in every request instead.
const STATELESS: &str = "2026-07-28";
const META: &str = "io.modelcontextprotocol/";
type Failure = (i32, String, Option<Value>);
struct Server {
    write: bool,
    ready: bool,
}
impl Server {
    /// The response to one message, or None for notifications and noise.
    fn answer(&mut self, line: &[u8]) -> Option<Value> {
        let mut message: Value = serde_json::from_slice(line).ok()?;
        let id = message.get("id").filter(|v| v.is_string() || v.is_number());
        let id = id?.clone();
        let method = message.get("method")?.as_str()?.to_owned();
        let params = message["params"].take();
        Some(match self.request(&method, &params) {
            Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
            Err((code, text, data)) => {
                let mut error = json!({"code":code,"message":text});
                if let Some(data) = data {
                    error["data"] = data;
                }
                json!({"jsonrpc":"2.0","id":id,"error":error})
            }
        })
    }
    fn request(&mut self, method: &str, params: &Value) -> Result<Value, Failure> {
        let supported = [&HANDSHAKE[..], &[STATELESS]].concat();
        let info = json!({"name":"portripple","version":VERSION});
        let capabilities = json!({"tools":{}});
        if method == "initialize" {
            let asked = params["protocolVersion"].as_str().unwrap_or_default();
            let version = HANDSHAKE.iter().find(|v| **v == asked);
            self.ready = true;
            return Ok(json!({
                "protocolVersion": version.unwrap_or(&HANDSHAKE[3]),
                "capabilities": capabilities,
                "serverInfo": info,
            }));
        }
        let meta = |key: &str| &params["_meta"][format!("{META}{key}")];
        let stateless = match meta("protocolVersion").as_str() {
            Some(version) if meta("clientCapabilities").is_object() => {
                if !supported.contains(&version) {
                    let data = json!({"requested":version,"supported":supported});
                    let text = "Unsupported protocol version".into();
                    return Err((-32022, text, Some(data)));
                }
                version == STATELESS
            }
            _ if self.ready => false,
            _ => {
                let text = format!(
                    "request _meta is missing or has malformed required fields: {META}protocolVersion, {META}clientCapabilities"
                );
                return Err((-32602, text, None));
            }
        };
        let mut result = match method {
            "ping" if !stateless => return Ok(json!({})),
            "server/discover" if stateless => json!({
                "supportedVersions": supported,
                "capabilities": capabilities,
                "_meta": {format!("{META}serverInfo"): info},
            }),
            "tools/list" => json!({"tools":self.tools()}),
            "tools/call" => self.call(params)?,
            _ => return Err((-32601, method.into(), None)),
        };
        if stateless {
            result["resultType"] = json!("complete");
            if method != "tools/call" {
                result["ttlMs"] = json!(0);
                result["cacheScope"] = json!("private");
            }
        }
        Ok(result)
    }
    fn tools(&self) -> Vec<Value> {
        let tool = |op: &Op| {
            let mut props = JsonObject::new();
            for key in op.2 {
                let text = json!({"type":"string","minLength":1,"maxLength":1040});
                props.insert((*key).into(), text);
            }
            if op.3 && self.write {
                props.insert("confirm".into(), json!({"type":"boolean","default":false,"description":"Apply only after explicit user approval"}));
            }
            let preview = if op.3 && !self.write {
                " (preview only)"
            } else {
                ""
            };
            json!({
                "name": format!("portripple_{}", op.0),
                "description": format!("{}{preview}", op.1),
                "inputSchema": {"type":"object","required":op.2,"properties":props,"additionalProperties":false},
                "annotations": {"readOnlyHint":!op.3 || !self.write},
            })
        };
        OPS.iter().map(tool).collect()
    }
    fn call(&self, params: &Value) -> Result<Value, Failure> {
        let invalid = |detail: &str| {
            let text = "invalid parameters for tools/call".into();
            (-32602, text, Some(json!({"detail":detail})))
        };
        let name = params["name"]
            .as_str()
            .ok_or_else(|| invalid("missing field `name`"))?;
        let empty = JsonObject::new();
        let args = match params.get("arguments") {
            None | Some(Value::Null) => &empty,
            Some(Value::Object(args)) => args,
            Some(_) => return Err(invalid("`arguments` is not an object")),
        };
        let op = OPS
            .iter()
            .find(|o| name.strip_prefix("portripple_") == Some(o.0))
            .ok_or_else(|| (-32602, "Unknown tool".into(), None))?;
        let (value, failed) = match execute(op, args, self.write) {
            Ok(value) => (value, false),
            Err(e) => (json!({"error":message(e)}), true),
        };
        Ok(json!({
            "content": [{"type":"text","text":value.to_string()}],
            "structuredContent": value,
            "isError": failed,
        }))
    }
}
/// Model Context Protocol over stdio: one JSON-RPC message per line.
pub fn serve(write: bool) -> io::Result<()> {
    let mut server = Server {
        write,
        ready: false,
    };
    let (mut input, mut out) = (io::stdin().lock(), io::stdout().lock());
    let mut line = vec![];
    while input.read_until(b'\n', &mut line)? > 0 {
        if let Some(answer) = server.answer(&line) {
            writeln!(out, "{}", crate::console::json(&answer, false))?;
            out.flush()?;
        }
        line.clear();
    }
    Ok(())
}
