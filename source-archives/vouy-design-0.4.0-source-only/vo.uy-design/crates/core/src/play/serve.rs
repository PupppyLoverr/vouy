//! Shows a prototype on a phone: a web server on the local network that hands out one page.
//! It runs only while the [`Share`] is kept, and answers nothing without the random part of the address.

use std::hash::{BuildHasher, RandomState};
use std::io::{self, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const MOST_AT_ONCE: usize = 8;
const PATIENCE: Duration = Duration::from_secs(10);

/// A page that is served. Dropping it stops the server.
pub struct Share {
    pub url: String,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Drop for Share {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The address of this machine on its network. Nothing is sent to find it.
pub fn local_address() -> io::Result<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0")?;
    socket.connect("192.0.2.1:9")?;
    let ip = socket.local_addr()?.ip();
    if ip.is_unspecified() || ip.is_loopback() {
        return Err(io::Error::new(io::ErrorKind::NotConnected, "no network"));
    }
    Ok(ip)
}

/// 128 bits that cannot be guessed. A new thread takes new random keys from the system.
fn token() -> String {
    let make = || {
        let keys = [RandomState::new(), RandomState::new()];
        let seed = (SystemTime::now(), std::process::id());
        format!("{:016x}{:016x}", keys[0].hash_one(seed), keys[1].hash_one(seed))
    };
    thread::spawn(make).join().unwrap_or_else(|_| make())
}

/// Serves `html` at a new address on `ip`.
pub fn share(html: String, ip: IpAddr) -> io::Result<Share> {
    let listener = TcpListener::bind((ip, 0))?;
    listener.set_nonblocking(true)?;
    let path = format!("/{}", token());
    let url = format!("http://{}{path}", listener.local_addr()?);
    let stop = Arc::new(AtomicBool::new(false));
    let (ended, page, busy) = (stop.clone(), Arc::new(html), Arc::new(AtomicUsize::new(0)));
    let thread = thread::Builder::new().name("phone preview".into()).spawn(move || {
        while !ended.load(Ordering::Relaxed) {
            let Ok((stream, _)) = listener.accept() else {
                thread::sleep(Duration::from_millis(40));
                continue;
            };
            if busy.load(Ordering::Relaxed) >= MOST_AT_ONCE {
                continue;
            }
            busy.fetch_add(1, Ordering::Relaxed);
            let (page, path, busy, ended) = (page.clone(), path.clone(), busy.clone(), ended.clone());
            thread::spawn(move || {
                let _ = answer(stream, &path, &page, &ended);
                busy.fetch_sub(1, Ordering::Relaxed);
            });
        }
    })?;
    Ok(Share { url, stop, thread: Some(thread) })
}

fn answer(mut stream: TcpStream, path: &str, page: &str, ended: &AtomicBool) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_millis(200)))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let (mut head, mut part, since) = (Vec::new(), [0; 1024], Instant::now());
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        if head.len() > 16_384 || since.elapsed() > PATIENCE || ended.load(Ordering::Relaxed) {
            return Ok(());
        }
        match stream.read(&mut part) {
            Ok(0) => return Ok(()),
            Ok(n) => head.extend_from_slice(&part[..n]),
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
            Err(e) => return Err(e),
        }
    }
    let first = head.split(|b| *b == b'\r').next().unwrap_or_default();
    let found = first == format!("GET {path} HTTP/1.1").as_bytes();
    let (status, body) = if found { ("200 OK", page) } else { ("404 Not Found", "Not found") };
    let kind = if found { "text/html" } else { "text/plain" };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
        Referrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(url: &str, path: &str) -> io::Result<String> {
        let host = url.trim_start_matches("http://").split('/').next().unwrap_or_default();
        let mut s = TcpStream::connect(host)?;
        write!(s, "GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n")?;
        let mut out = String::new();
        s.read_to_string(&mut out)?;
        Ok(out)
    }

    #[test]
    fn only_the_whole_address_gets_the_page_and_only_while_shared() {
        let share = super::share("<p>Proto</p>".into(), IpAddr::from([127, 0, 0, 1])).unwrap();
        let path = share.url[share.url.rfind('/').unwrap()..].to_string();
        assert_eq!(path.len(), 33);
        let ok = get(&share.url, &path).unwrap();
        assert!(ok.starts_with("HTTP/1.1 200") && ok.ends_with("<p>Proto</p>"), "{ok}");
        for wrong in ["/", "/index.html", "/../etc/passwd", &path[..20], &format!("{path}/x")] {
            assert!(get(&share.url, wrong).unwrap().starts_with("HTTP/1.1 404"), "{wrong}");
        }
        assert_ne!(token(), token());
        let url = share.url.clone();
        drop(share);
        assert!(get(&url, &path).is_err());
    }
}
