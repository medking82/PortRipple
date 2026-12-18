//! Per-mount loopback WebDAV adapter. All file operations still go through the
//! paired, forced SSH command; never export the local filesystem.
mod fs;
mod native;
use dav_server::{DavHandler, DavMethodSet, memls::MemLs};
use hyper::{Request, Response, body::Incoming, server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use std::{
    io::{self, BufRead},
    process::{Command, Stdio},
    sync::Arc,
    time::Duration,
};

pub fn start(host: &str) -> io::Result<()> {
    let host = crate::alias(host)?;
    let mut cmd = Command::new(std::env::current_exe()?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .args(["storage", "mount-worker", host])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut line = String::new();
    io::BufReader::new(child.stdout.take().unwrap()).read_line(&mut line)?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    if line.trim() == "READY" {
        Ok(())
    } else {
        Err(io::Error::other(
            "Cannot mount share. Check SSH pairing and the system WebDAV client.",
        ))
    }
}
pub fn worker(host: &str) -> io::Result<()> {
    crate::alias(host)?;
    if host.len() > 64 || matches!(host, "." | "..") {
        return Err(crate::invalid());
    }
    let writable = crate::storage::remote(host, "list", "", std::path::Path::new(""))?
        .ok_or_else(crate::invalid)?
        .writable;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(3)
        .enable_all()
        .build()?;
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce).map_err(|_| io::Error::other("OS randomness unavailable"))?;
    let prefix = format!("/{:032x}/{host}", u128::from_le_bytes(nonce));
    let url = format!("http://127.0.0.1:{port}{prefix}/");
    let mut methods = vec!["options", "propfind", "head", "get"];
    if writable {
        methods.extend(["put", "mkcol", "lock", "unlock"]);
    }
    let mut builder = DavHandler::builder()
        .strip_prefix(&prefix)
        .methods(DavMethodSet::from_vec(methods).map_err(io::Error::other)?)
        .filesystem(Box::new(fs::Bridge::new(host.into(), writable)));
    if writable {
        builder = builder.locksystem(MemLs::new());
    }
    let handler = builder.build_handler();
    rt.spawn(async move {
        let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
            return;
        };
        let limit = Arc::new(tokio::sync::Semaphore::new(16));
        while let Ok((stream, _)) = listener.accept().await {
            let Ok(permit) = limit.clone().try_acquire_owned() else {
                continue;
            };
            let handler = handler.clone();
            let prefix = prefix.clone();
            tokio::spawn(async move {
                let _permit = permit;
                let service = service_fn(move |req: Request<Incoming>| {
                    let handler = handler.clone();
                    let method = req.method().clone();
                    let ok = allowed(&req, &prefix, port);
                    async move {
                        let resp = if req.method() == hyper::Method::OPTIONS
                            && req.uri().path() == "/"
                            && !req.headers().contains_key("origin")
                        {
                            Response::builder()
                                .header("DAV", "1, 2")
                                .header("MS-Author-Via", "DAV")
                                .body(dav_server::body::Body::empty())
                                .unwrap()
                        } else if ok {
                            handler.handle(req).await
                        } else {
                            Response::builder()
                                .status(403)
                                .body(dav_server::body::Body::empty())
                                .unwrap()
                        };
                        if std::env::var_os("PORTRIPPLE_TRACE_MOUNT").is_some() {
                            eprintln!("DAV {method} {}", resp.status());
                        }
                        Ok::<_, std::convert::Infallible>(resp)
                    }
                });
                let _ = http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
            });
        }
    });
    let volume = native::attach(host, &url, writable)?;
    println!("READY");
    loop {
        std::thread::sleep(Duration::from_secs(8));
        if !native::mounted(&volume) {
            break;
        }
    }
    Ok(())
}
fn allowed<B>(req: &Request<B>, prefix: &str, port: u16) -> bool {
    let h = req.headers();
    !h.contains_key("origin")
        && !h.contains_key("sec-fetch-site")
        && h.get("host")
            .is_some_and(|v| v == format!("127.0.0.1:{port}").as_str())
        && req
            .uri()
            .path()
            .strip_prefix(prefix)
            .is_some_and(|s| s.is_empty() || s.starts_with('/'))
}
#[test]
fn capability_is_scoped() {
    let r = |path: &str| {
        Request::builder()
            .uri(path)
            .header("Host", "127.0.0.1:3210")
            .body(())
            .unwrap()
    };
    assert!(allowed(&r("/secret/share/file"), "/secret/share", 3210));
    assert!(!allowed(&r("/secret/share2"), "/secret/share", 3210));
    assert!(!allowed(&r("/"), "/secret/share", 3210));
    let mut web = r("/secret/share/");
    web.headers_mut()
        .insert("origin", "https://example.org".parse().unwrap());
    assert!(!allowed(&web, "/secret/share", 3210));
}
