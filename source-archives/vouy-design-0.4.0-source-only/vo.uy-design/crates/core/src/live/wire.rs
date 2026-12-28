//! The encrypted line between two computers.
//!
//! Both sides know the secret of the invite code. Each makes a fresh X25519 key for the connection, and
//! HKDF-SHA256 turns the shared value, salted with the secret, into one ChaCha20-Poly1305 key for each
//! direction. Without the secret neither side can read or forge a message. This is built from the parts
//! of `ring` and has had no outside review.

use std::io::{self, Read, Write};
use std::net::TcpStream;

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::agreement::{self, EphemeralPrivateKey, UnparsedPublicKey, X25519};
use ring::hkdf;
use ring::rand::{SecureRandom, SystemRandom};

const MAGIC: &[u8; 8] = b"VOUYLIV1";
const HELLO: usize = 8 + 32 + 32;
pub const SECRET: usize = 16;

fn broken(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

pub fn secret() -> io::Result<[u8; SECRET]> {
    let mut out = [0; SECRET];
    SystemRandom::new().fill(&mut out).map_err(|_| broken("The system gave no random numbers."))?;
    Ok(out)
}

struct Direction {
    key: LessSafeKey,
    count: u64,
}

impl Direction {
    /// Never the same twice for a key: each key is used in one direction of one connection.
    fn nonce(&mut self) -> io::Result<Nonce> {
        let mut bytes = [0; NONCE_LEN];
        bytes[4..].copy_from_slice(&self.count.to_le_bytes());
        self.count = self.count.checked_add(1).ok_or_else(|| broken("The connection is used up."))?;
        Ok(Nonce::assume_unique_for_key(bytes))
    }
}

pub struct Wire {
    pub stream: TcpStream,
    out: Direction,
    inward: Direction,
}

impl Wire {
    /// Agrees on keys. This alone does not prove that the other side knows the secret: the first
    /// message that opens does.
    pub fn new(mut stream: TcpStream, secret: &[u8; SECRET], host: bool) -> io::Result<Self> {
        let rng = SystemRandom::new();
        let failed = |_| broken("The keys could not be made.");
        let mine = EphemeralPrivateKey::generate(&X25519, &rng).map_err(failed)?;
        let mut hello = [0; HELLO];
        hello[..8].copy_from_slice(MAGIC);
        rng.fill(&mut hello[8..40]).map_err(failed)?;
        hello[40..].copy_from_slice(mine.compute_public_key().map_err(failed)?.as_ref());
        let mut other = [0; HELLO];
        if host {
            stream.read_exact(&mut other)?;
            stream.write_all(&hello)?;
        } else {
            stream.write_all(&hello)?;
            stream.read_exact(&mut other)?;
        }
        if &other[..8] != MAGIC {
            return Err(broken("The other side is not vo.uy Design, or another version of it."));
        }
        let (guest_hello, host_hello) = if host { (&other, &hello) } else { (&hello, &other) };
        let peer = UnparsedPublicKey::new(&X25519, &other[40..]);
        let keys = agreement::agree_ephemeral(mine, &peer, |shared| {
            let base = hkdf::Salt::new(hkdf::HKDF_SHA256, secret).extract(shared);
            let key = |way: &[u8]| {
                let info = [b"vouy live 1".as_slice(), guest_hello, host_hello, way];
                let okm = base.expand(&info, &CHACHA20_POLY1305).ok()?;
                Some(LessSafeKey::new(UnboundKey::from(okm)))
            };
            Some((key(b"to host")?, key(b"to guest")?))
        });
        let (to_host, to_guest) = keys.ok().flatten().ok_or_else(|| broken("The keys could not be made."))?;
        let (out, inward) = if host { (to_guest, to_host) } else { (to_host, to_guest) };
        Ok(Self { stream, out: Direction { key: out, count: 0 }, inward: Direction { key: inward, count: 0 } })
    }

    pub fn send(&mut self, mut message: Vec<u8>) -> io::Result<()> {
        let nonce = self.out.nonce()?;
        self.out.key.seal_in_place_append_tag(nonce, Aad::empty(), &mut message).map_err(|_| broken("The message could not be sealed."))?;
        let len = u32::try_from(message.len()).map_err(|_| broken("The message is too large."))?;
        self.stream.write_all(&len.to_be_bytes())?;
        self.stream.write_all(&message)
    }

    /// Reads one message of at most `limit` bytes.
    pub fn receive(&mut self, limit: usize) -> io::Result<Vec<u8>> {
        let mut len = [0; 4];
        self.stream.read_exact(&mut len)?;
        let len = u32::from_be_bytes(len) as usize;
        if len > limit.saturating_add(16) {
            return Err(broken("The message is too large."));
        }
        // Grows with what arrives, so that a number alone takes no memory.
        let mut data = Vec::new();
        (&mut self.stream).take(len as u64).read_to_end(&mut data)?;
        if data.len() != len {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let nonce = self.inward.nonce()?;
        let open =
            self.inward.key.open_in_place(nonce, Aad::empty(), &mut data).map_err(|_| broken("The message was not sealed with this invite code."))?.len();
        data.truncate(open);
        Ok(data)
    }
}
