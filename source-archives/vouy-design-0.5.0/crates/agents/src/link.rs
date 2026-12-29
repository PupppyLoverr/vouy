//! How agents reach the design tools. An agent starts this program again with [`COMMAND`], which passes
//! the messages on to the window over a connection inside this computer. Every agent has its own key,
//! and the key stops working when the agent is done.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use vouy_design_core::mcp;

use crate::desk::Desk;

pub const COMMAND: &str = "agent-link";
pub const PORT_VAR: &str = "VOUY_DESIGN_LINK";
pub const KEY_VAR: &str = "VOUY_DESIGN_KEY";
const KEY_LENGTH: usize = 64;
const PATIENCE: Duration = Duration::from_secs(10);

type Desks = Arc<Mutex<HashMap<String, Arc<Desk>>>>;

pub(crate) struct Link {
    port: u16,
    desks: Desks,
}

impl Link {
    pub fn open() -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        let desks = Desks::default();
        let known = desks.clone();
        std::thread::Builder::new().name("agent-link".into()).spawn(move || {
            for stream in listener.incoming().flatten() {
                let desks = known.clone();
                let _ = std::thread::Builder::new().name("agent-tools".into()).spawn(move || serve(stream, &desks));
            }
        })?;
        Ok(Self { port, desks })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Returns the key with which an agent reaches `desk`.
    pub fn admit(&self, desk: Arc<Desk>) -> io::Result<String> {
        let mut bytes = [0u8; KEY_LENGTH / 2];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes).map_err(|_| io::Error::other("no random numbers"))?;
        let key: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        self.desks.lock().unwrap_or_else(PoisonError::into_inner).insert(key.clone(), desk);
        Ok(key)
    }

    pub fn dismiss(&self, key: &str) {
        if let Some(desk) = self.desks.lock().unwrap_or_else(PoisonError::into_inner).remove(key) {
            desk.close();
        }
    }
}

fn serve(stream: TcpStream, desks: &Desks) {
    let _ = stream.set_read_timeout(Some(PATIENCE));
    let _ = stream.set_nodelay(true);
    let Ok(write) = stream.try_clone() else { return };
    let mut read = BufReader::new(stream);
    let mut key = String::new();
    if (&mut read).take(KEY_LENGTH as u64 + 2).read_line(&mut key).is_err() {
        return;
    }
    let desk = desks.lock().unwrap_or_else(PoisonError::into_inner).get(key.trim_end()).cloned();
    if let Some(desk) = desk {
        let _ = read.get_ref().set_read_timeout(None);
        let _ = mcp::serve(&*desk, &mut read, &write);
    }
    let _ = write.shutdown(Shutdown::Both);
}

/// Passes messages between the agent that started this process and the window. Returns when either side is done.
pub fn pump() -> Result<(), String> {
    let var = |name| std::env::var(name).map_err(|_| "This command is started by vo.uy Design when an agent works on a design.".to_string());
    let port: u16 = var(PORT_VAR)?.parse().map_err(|_| "The address of the window is wrong.".to_string())?;
    let key = var(KEY_VAR)?;
    let gone = |_| "The window of the design is closed.".to_string();
    let mut stream = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), PATIENCE).map_err(gone)?;
    let _ = stream.set_nodelay(true);
    stream.write_all(format!("{key}\n").as_bytes()).map_err(gone)?;
    let mut up = stream.try_clone().map_err(gone)?;
    std::thread::spawn(move || {
        let _ = io::copy(&mut io::stdin().lock(), &mut up);
        let _ = up.shutdown(Shutdown::Write);
    });
    let mut out = io::stdout().lock();
    let mut part = [0u8; 16 * 1024];
    loop {
        match stream.read(&mut part) {
            Ok(0) | Err(_) => return Ok(()),
            Ok(n) => out.write_all(&part[..n]).and_then(|()| out.flush()).map_err(|e| e.to_string())?,
        }
    }
}
