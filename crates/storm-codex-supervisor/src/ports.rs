use std::io::Write;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

/// How long the `[::1]` probe waits for a listener to accept. Loopback accepts at once; Windows
/// can take about a second to report a refused loopback connection, hence the short cap.
const IPV6_PROBE_TIMEOUT: Duration = Duration::from_millis(250);

/// How many OS-assigned ports are tried before giving up on a port free on both loopbacks.
const FALLBACK_TRIES: usize = 16;

/// Returns `true` when `port` can be bound on `127.0.0.1` and nothing accepts on `[::1]`.
fn is_port_free(port: u16) -> bool {
    port != 0
        && TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
        && !listening_on_ipv6_loopback(port)
}

/// Allocates an OS-assigned port that is free on `127.0.0.1` and preferably also on `[::1]`.
fn pick_ephemeral_port() -> std::io::Result<u16> {
    let mut last = None;
    for _ in 0..FALLBACK_TRIES {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
            .local_addr()?
            .port();
        if !listening_on_ipv6_loopback(port) {
            return Ok(port);
        }
        last = Some(port);
    }
    // Every candidate was answered on [::1]: keep the IPv4-free one rather than fail the start.
    match last {
        Some(port) => Ok(port),
        None => Err(std::io::Error::other("no free loopback port")),
    }
}

/// Best-effort atomic write of a fallback port number to `path`.
fn write_saved_port(path: &Path, port: u16) {
    let content = format!("{port}\n");
    let wrote_atomic = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .is_some_and(|parent| {
            let tmp = parent.join(format!(".server-port.tmp-{}", std::process::id()));
            let ok = std::fs::File::create(&tmp)
                .and_then(|mut file| {
                    file.write_all(content.as_bytes())?;
                    file.sync_all()
                })
                .and_then(|()| std::fs::rename(&tmp, path))
                .is_ok();
            if !ok {
                let _ = std::fs::remove_file(&tmp);
            }
            ok
        });
    if !wrote_atomic {
        let _ = std::fs::write(path, content);
    }
}

/// Returns `preferred` if it is free, otherwise an OS-assigned free port.
///
/// Free means: it can be bound on 127.0.0.1 **and** nothing answers on `[::1]`. The server binds
/// 127.0.0.1 only, but `http://localhost:<port>` (the OBS URLs) resolves to `::1` first on
/// Windows: another program listening on `[::]:<port>` (qBittorrent's web UI on 8088, for
/// example) would answer those URLs instead of us. Binding `[::1]` is not a reliable test (Windows
/// lets the same user bind a specific address over another socket's wildcard), so `[::1]` is
/// probed with a connection attempt instead.
pub fn pick_port(preferred: u16) -> std::io::Result<u16> {
    if is_port_free(preferred) {
        return Ok(preferred);
    }
    pick_ephemeral_port()
}

/// Picks the HTTP port for the standalone server, persisting any fallback choice in
/// `saved_port_file` so the WebView origin (`localStorage`) and OBS Browser Source URLs stay
/// stable across restarts when `preferred` is permanently occupied.
pub fn pick_server_port(preferred: u16, saved_port_file: &Path) -> std::io::Result<u16> {
    if is_port_free(preferred) {
        let _ = std::fs::remove_file(saved_port_file);
        return Ok(preferred);
    }
    if let Ok(raw) = std::fs::read_to_string(saved_port_file) {
        if let Ok(saved) = raw.trim().parse::<u16>() {
            if saved >= 1024 && saved != preferred && is_port_free(saved) {
                return Ok(saved);
            }
        }
    }
    let port = pick_ephemeral_port()?;
    write_saved_port(saved_port_file, port);
    Ok(port)
}

/// `true` when something accepts a TCP connection on `[::1]:port` (no IPv6 loopback = `false`).
fn listening_on_ipv6_loopback(port: u16) -> bool {
    let addr = SocketAddr::from((Ipv6Addr::LOCALHOST, port));
    TcpStream::connect_timeout(&addr, IPV6_PROBE_TIMEOUT).is_ok()
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn free_port() -> u16 {
        TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .expect("bind")
            .local_addr()
            .expect("addr")
            .port()
    }

    #[test]
    fn pick_port_returns_preferred_when_free() {
        let p = free_port();
        assert_eq!(pick_port(p).expect("pick"), p);
    }

    #[test]
    fn pick_port_falls_back_when_taken() {
        let held = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
        let p = held.local_addr().expect("addr").port();
        let got = pick_port(p).expect("pick");
        assert_ne!(got, p);
        assert!(TcpListener::bind((Ipv4Addr::LOCALHOST, got)).is_ok());
    }

    /// Another program listening only on `[::1]` (or `[::]`) answers `http://localhost:<port>`
    /// (Windows resolves `localhost` to `::1` first), so that port is not ours to take even
    /// though 127.0.0.1 can still be bound.
    #[test]
    fn pick_port_falls_back_when_taken_on_ipv6_loopback_only() {
        let Ok(held) = TcpListener::bind((Ipv6Addr::LOCALHOST, 0)) else {
            eprintln!("no IPv6 loopback on this machine: test skipped");
            return;
        };
        let p = held.local_addr().expect("addr").port();
        if TcpListener::bind((Ipv4Addr::LOCALHOST, p)).is_err() {
            eprintln!("port {p} also taken on 127.0.0.1: test not meaningful, skipped");
            return;
        }
        let got = pick_port(p).expect("pick");
        assert_ne!(got, p);
    }

    #[test]
    fn pick_server_port_reuses_saved_fallback_across_launches_when_preferred_busy() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let file = tmp.path().join("server-port");
        let held = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
        let preferred = held.local_addr().expect("addr").port();

        let p1 = pick_server_port(preferred, &file).expect("launch 1");
        assert_ne!(p1, preferred);
        assert_eq!(
            std::fs::read_to_string(&file).expect("read").trim(),
            p1.to_string()
        );

        let p2 = pick_server_port(preferred, &file).expect("launch 2");
        let p3 = pick_server_port(preferred, &file).expect("launch 3");
        assert_eq!(p2, p1);
        assert_eq!(p3, p1);
    }

    #[test]
    fn pick_server_port_picks_new_fallback_when_saved_port_is_also_busy() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let file = tmp.path().join("server-port");
        let held_pref = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind pref");
        let preferred = held_pref.local_addr().expect("addr").port();

        let held_saved = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind saved");
        let saved = held_saved.local_addr().expect("addr").port();
        std::fs::write(&file, format!("{saved}\n")).expect("write saved");

        let p2 = pick_server_port(preferred, &file).expect("launch 2");
        assert_ne!(p2, preferred);
        assert_ne!(p2, saved);
        assert_eq!(
            std::fs::read_to_string(&file).expect("read").trim(),
            p2.to_string()
        );

        let p3 = pick_server_port(preferred, &file).expect("launch 3");
        assert_eq!(p3, p2);
    }

    #[test]
    fn pick_server_port_returns_preferred_and_clears_saved_file_when_preferred_freed() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let file = tmp.path().join("server-port");
        let preferred = free_port();
        std::fs::write(&file, "49152\n").expect("write saved");

        let got = pick_server_port(preferred, &file).expect("pick");
        assert_eq!(got, preferred);
        assert!(!file.exists(), "saved fallback file should be removed");
    }

    #[test]
    fn pick_server_port_ignores_corrupt_or_privileged_saved_file() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let file = tmp.path().join("server-port");
        let held = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
        let preferred = held.local_addr().expect("addr").port();

        for bad in ["not-a-port", "80"] {
            std::fs::write(&file, format!("{bad}\n")).expect("write bad");
            let got = pick_server_port(preferred, &file).expect("pick");
            assert_ne!(got, preferred);
            assert!(got >= 1024, "expected non-privileged port, got {got}");
            assert_eq!(
                std::fs::read_to_string(&file).expect("read").trim(),
                got.to_string()
            );
        }
    }
}
