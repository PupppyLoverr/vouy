use std::collections::HashMap;
use std::net::Ipv6Addr;
use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Handle;
use tokio::task::AbortHandle;
use tokio::time::{Duration, sleep};

use crate::link::{self, Address};

pub type Ask = Arc<dyn Fn() -> Option<(Address, String)> + Send + Sync>;

pub struct Door {
    pub at: u16,
    waits: Vec<AbortHandle>,
    shut: std::sync::mpsc::Receiver<()>,
}

impl Drop for Door {
    fn drop(&mut self) {
        for w in &self.waits {
            w.abort();
        }
        let _ = self.shut.recv_timeout(Duration::from_millis(500));
    }
}

pub type Doors = HashMap<(String, u16), Door>;

fn listen(on: std::net::IpAddr, at: u16) -> std::io::Result<std::net::TcpListener> {
    let l = std::net::TcpListener::bind((on, at))?;
    l.set_nonblocking(true)?;
    Ok(l)
}

pub fn open(rt: &Handle, port: u16, at: u16, ask: Ask) -> Result<Door, String> {
    let first = listen(std::net::Ipv4Addr::LOCALHOST.into(), at).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => format!("iPhone doesn't let apps open port {port}. Run your site on a port above 1023, like 3000."),
        std::io::ErrorKind::AddrInUse => format!("Something else on this phone is using port {port}. Close it, or run your site on another port."),
        _ => format!("This phone could not open port {port}. Try again in a moment."),
    })?;
    let at = first.local_addr().map_err(|e| e.to_string())?.port();
    let second = listen(Ipv6Addr::LOCALHOST.into(), at).ok();
    let gates = [Some(first), second].into_iter().flatten();
    let (held, shut) = std::sync::mpsc::channel::<()>();
    let waits = gates
        .map(|l| {
            let (ask, held) = (ask.clone(), held.clone());
            let work = async move {
                let _held = held;
                serve(l, port, ask).await;
            };
            rt.spawn(work).abort_handle()
        })
        .collect();
    Ok(Door { at, waits, shut })
}

async fn serve(l: std::net::TcpListener, port: u16, ask: Ask) {
    let Ok(l) = TcpListener::from_std(l) else { return };
    let mut open = tokio::task::JoinSet::new();
    let mut way: Option<(Address, tokio_rustls::TlsConnector)> = None;
    loop {
        tokio::select! {
            got = l.accept() => {
                let Ok((page, _)) = got else {
                    sleep(Duration::from_millis(100)).await;
                    continue;
                };
                let Some((to, key)) = ask() else { continue };
                if way.as_ref().is_none_or(|(a, _)| *a != to) {
                    way = link::tls(to.pin.as_deref()).ok().map(|c| (to.clone(), c));
                }
                let Some((_, tls)) = &way else { continue };
                open.spawn(carry(page, tls.clone(), to, key, port));
            }
            Some(_) = open.join_next() => {}
        }
    }
}

const HEAD: usize = 64 << 10;

fn at_home(head: &[u8]) -> Option<bool> {
    if head.first() == Some(&0x16) {
        return Some(true);
    }
    let text = String::from_utf8_lossy(head);
    let whole = text.contains("\r\n\r\n");
    let mut lines = text.split("\r\n").collect::<Vec<_>>();
    lines.pop();
    let host = lines.iter().skip(1).find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("host")).map(|(_, v)| v.trim().to_ascii_lowercase()));
    match host {
        Some(h) => {
            let name = h.rsplit_once(':').filter(|(_, p)| p.bytes().all(|b| b.is_ascii_digit())).map_or(h.as_str(), |(n, _)| n);
            Some(["localhost", "127.0.0.1", "[::1]"].contains(&name))
        }
        None if whole || head.len() >= HEAD => Some(false),
        None => None,
    }
}

async fn carry(mut page: TcpStream, tls: tokio_rustls::TlsConnector, to: Address, key: String, port: u16) {
    let _ = page.set_nodelay(true);
    let mut head = Vec::new();
    loop {
        match page.read_buf(&mut head).await {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        match at_home(&head) {
            Some(true) => break,
            Some(false) => return,
            None => {}
        }
    }
    if let Some(mut far) = link::tunnel(&tls, &to, &key, port).await {
        if far.write_all(&head).await.is_err() || far.flush().await.is_err() {
            return;
        }
        let _ = tokio::io::copy_bidirectional(&mut page, &mut far).await;
    }
}

#[cfg(test)]
mod tests {
    use super::at_home;

    #[test]
    fn only_pages_that_ask_for_this_phone_get_through() {
        for good in ["GET / HTTP/1.1\r\nHost: localhost:3000\r\n", "GET / HTTP/1.1\r\nAccept: */*\r\nhost: 127.0.0.1\r\n", "GET / HTTP/1.1\r\nHost: [::1]:3000\r\n\r\n", "\u{16}\u{3}\u{1}"] {
            assert_eq!(at_home(good.as_bytes()), Some(true), "{good:?}");
        }
        for bad in ["GET / HTTP/1.1\r\nHost: 127.0.0.1.nip.io:3000\r\n", "GET / HTTP/1.1\r\nHost: evil.example\r\n", "GET / HTTP/1.0\r\n\r\n"] {
            assert_eq!(at_home(bad.as_bytes()), Some(false), "{bad:?}");
        }
        for short in ["", "GET / HT", "GET / HTTP/1.1\r\nHost: localh"] {
            assert_eq!(at_home(short.as_bytes()), None, "{short:?}");
        }
    }
}
