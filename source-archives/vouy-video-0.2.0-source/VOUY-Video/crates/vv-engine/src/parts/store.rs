//! Finished parts on disk. A file holds the pictures as the encoder gave them out, each with a check sum, so that a damaged
//! one is noticed and made again.

use super::plan::Print;
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufReader, BufWriter, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};
use vv_media::Packet;

const MARK: &[u8; 8] = b"VVPART1\n";
/// A part that is still written has another ending, and may be removed when nobody touched it for this long.
const FRESH: Duration = Duration::from_secs(3600);

/// A sum that notices damage. It keeps no secrets.
fn sum(mut h: u64, data: &[u8]) -> u64 {
    let mut mix = |x: u64| h = (h ^ x).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
    let (words, rest) = data.as_chunks::<8>();
    words.iter().for_each(|w| mix(u64::from_le_bytes(*w)));
    rest.iter().for_each(|b| mix(*b as u64 + 1));
    mix(data.len() as u64);
    h
}

/// The part cannot be used.
#[derive(Debug, PartialEq)]
pub struct Broken;

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Store {
        Store { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn file(&self, p: &Print) -> PathBuf {
        self.dir.join(format!("{p}.vvp"))
    }

    /// Bytes of a finished part. None when it is not there.
    pub fn size(&self, p: &Print) -> Option<u64> {
        std::fs::metadata(self.file(p)).ok().map(|m| m.len())
    }

    pub fn remove(&self, p: &Print) {
        let _ = std::fs::remove_file(self.file(p));
    }

    fn whole(&self) -> impl Iterator<Item = (PathBuf, u64)> {
        let all = std::fs::read_dir(&self.dir).into_iter().flatten().flatten();
        all.filter(|e| e.path().extension().is_some_and(|x| x == "vvp")).filter_map(|e| Some((e.path(), e.metadata().ok().filter(|m| m.is_file())?.len())))
    }

    /// How many finished parts there are, and their bytes.
    pub fn space(&self) -> (usize, u64) {
        self.whole().fold((0, 0), |a, p| (a.0 + 1, a.1 + p.1))
    }

    /// Removes the finished parts. Gives how many could not be removed.
    pub fn clear(&self) -> usize {
        self.whole().filter(|p| std::fs::remove_file(&p.0).is_err_and(|e| e.kind() != ErrorKind::NotFound)).count()
    }

    pub fn create(&self, print: Print, head: &[u8]) -> std::io::Result<PartFile> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        std::fs::create_dir_all(&self.dir)?;
        let unfinished = self.dir.join(format!("{print}.{}-{}.new", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        let mut out = PartFile { file: Some(BufWriter::with_capacity(1 << 20, File::create(&unfinished)?)), unfinished, name: self.file(&print), sum: 0, count: 0, bytes: 0 };
        out.put(MARK)?;
        out.put(&print.0)?;
        out.block(head)?;
        Ok(out)
    }

    /// Reads a part from its beginning. `head` is what the encoder of the film says before the first picture.
    pub fn open(&self, print: &Print, head: &[u8]) -> Result<Reading, Broken> {
        let path = self.file(print);
        let file = File::options().read(true).write(true).open(&path).or_else(|_| File::open(&path)).map_err(|_| Broken)?;
        // Those that were used last are kept longest.
        let _ = file.set_modified(SystemTime::now());
        let left = file.metadata().map_err(|_| Broken)?.len();
        let mut r = Reading { file: BufReader::with_capacity(1 << 20, file), sum: 0, left, count: 0, light: [0.0; 2] };
        if &r.array::<8>()? != MARK || r.array::<32>()? != print.0 || r.block()? != head {
            return Err(Broken);
        }
        Ok(r)
    }

    /// Removes what nobody finished, and the parts used longest ago until the rest is smaller than `limit`.
    pub fn tidy(&self, limit: u64, keep: &BTreeSet<Print>) {
        let keep: BTreeSet<PathBuf> = keep.iter().map(|p| self.file(p)).collect();
        let mut all = vec![];
        let mut total = 0;
        for f in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let (path, Ok(m)) = (f.path(), f.metadata()) else { continue };
            let time = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            match path.extension().and_then(|e| e.to_str()) {
                Some("new") if time.elapsed().is_ok_and(|t| t > FRESH) => _ = std::fs::remove_file(path),
                Some("vvp") => {
                    total += m.len();
                    if !keep.contains(&path) {
                        all.push((time, m.len(), path));
                    }
                }
                _ => {}
            }
        }
        all.sort();
        for (_, size, path) in all {
            if total <= limit {
                break;
            }
            if std::fs::remove_file(path).is_ok() {
                total -= size;
            }
        }
    }
}

/// A part that is being written. Dropping it before `finish` removes it.
pub struct PartFile {
    file: Option<BufWriter<File>>,
    unfinished: PathBuf,
    name: PathBuf,
    sum: u64,
    count: u32,
    pub bytes: u64,
}

impl PartFile {
    fn put(&mut self, data: &[u8]) -> std::io::Result<()> {
        self.bytes += data.len() as u64;
        self.file.as_mut().expect("open until it is finished").write_all(data)
    }

    fn block(&mut self, data: &[u8]) -> std::io::Result<()> {
        self.sum = sum(self.sum, data);
        self.put(&(data.len() as u32).to_le_bytes())?;
        self.put(data)?;
        self.put(&self.sum.to_le_bytes())
    }

    pub fn write(&mut self, p: &Packet) -> std::io::Result<()> {
        let mut head = [0; 10];
        head[0] = 1;
        head[1] = p.key as u8;
        head[2..].copy_from_slice(&p.shown.to_le_bytes());
        self.put(&head)?;
        self.sum = sum(self.sum, &head);
        self.block(&p.data)?;
        self.block(&p.beside)?;
        self.count += 1;
        Ok(())
    }

    /// `light` is the brightest pixel and the brightest average.
    pub fn finish(mut self, light: [f32; 2]) -> std::io::Result<u64> {
        self.put(&[0; 10])?;
        let mut end = self.count.to_le_bytes().to_vec();
        light.iter().for_each(|l| end.extend_from_slice(&l.to_le_bytes()));
        self.block(&end)?;
        self.file.take().expect("open until it is finished").into_inner().map_err(|e| e.into_error())?;
        std::fs::rename(&self.unfinished, &self.name)?;
        Ok(self.bytes)
    }
}

impl Drop for PartFile {
    fn drop(&mut self) {
        // Windows removes no open file.
        drop(self.file.take());
        let _ = std::fs::remove_file(&self.unfinished);
    }
}

pub struct Reading {
    file: BufReader<File>,
    sum: u64,
    left: u64,
    count: u32,
    /// Known after the last picture.
    pub light: [f32; 2],
}

impl Reading {
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Broken> {
        let mut b = [0; N];
        self.left = self.left.checked_sub(N as u64).ok_or(Broken)?;
        self.file.read_exact(&mut b).map_err(|_| Broken)?;
        Ok(b)
    }

    fn block(&mut self) -> Result<Vec<u8>, Broken> {
        let n = u32::from_le_bytes(self.array()?) as u64;
        self.left = self.left.checked_sub(n).ok_or(Broken)?;
        let mut b = vec![0; n as usize];
        self.file.read_exact(&mut b).map_err(|_| Broken)?;
        self.sum = sum(self.sum, &b);
        if u64::from_le_bytes(self.array()?) != self.sum { Err(Broken) } else { Ok(b) }
    }

    /// The next picture in the order of decoding. None after the last one.
    pub fn next(&mut self) -> Result<Option<Packet>, Broken> {
        let head: [u8; 10] = self.array()?;
        if head == [0; 10] {
            let end = self.block()?;
            let (end, _) = end.as_chunks::<4>();
            if end.len() != 3 || u32::from_le_bytes(end[0]) != self.count || self.left != 0 {
                return Err(Broken);
            }
            self.light = [f32::from_le_bytes(end[1]), f32::from_le_bytes(end[2])];
            return Ok(None);
        }
        self.sum = sum(self.sum, &head);
        self.count += 1;
        let mut shown = [0; 8];
        shown.copy_from_slice(&head[2..]);
        Ok(Some(Packet { shown: i64::from_le_bytes(shown), key: head[1] != 0, data: self.block()?, beside: self.block()? }))
    }
}

pub fn is_full(e: &std::io::Error) -> bool {
    matches!(e.kind(), ErrorKind::StorageFull | ErrorKind::QuotaExceeded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(s: &Store, p: &Print) -> Result<Vec<Packet>, Broken> {
        let mut r = s.open(p, b"head")?;
        let mut all = vec![];
        while let Some(p) = r.next()? {
            all.push(p);
        }
        assert_eq!(r.light, [900.0, 120.5]);
        Ok(all)
    }

    #[test]
    fn every_damage_is_noticed() {
        let dir = std::env::temp_dir().join(format!("vv-parts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Store::new(dir.clone());
        let print = Print([7; 32]);
        let list: Vec<Packet> = (0..5).map(|n| Packet { shown: n, key: n == 0, data: vec![n as u8; 20 + n as usize], beside: vec![1; n as usize] }).collect();
        let write = || {
            let mut f = s.create(print, b"head").unwrap();
            list.iter().for_each(|p| f.write(p).unwrap());
            assert!(s.size(&print).is_none(), "it has its name only when it is whole");
            f.finish([900.0, 120.5]).unwrap()
        };
        let bytes = write();
        assert_eq!((read(&s, &print).unwrap(), s.size(&print)), (list.clone(), Some(bytes)));
        assert!(s.open(&print, b"another").is_err(), "made with other settings");
        let path = s.file(&print);
        let good = std::fs::read(&path).unwrap();
        for at in 0..good.len() {
            let mut bad = good.clone();
            bad[at] ^= 0x10;
            std::fs::write(&path, &bad).unwrap();
            assert_eq!(read(&s, &print), Err(Broken), "byte {at}");
            std::fs::write(&path, &good[..at]).unwrap();
            assert_eq!(read(&s, &print), Err(Broken), "cut at {at}");
        }
        drop(s.create(Print([9; 32]), b"").unwrap());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "nothing stays of a part that was given up");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_finished_parts_are_counted_and_cleared() {
        let dir = std::env::temp_dir().join(format!("vv-parts-clear-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Store::new(dir.clone());
        assert_eq!((s.space(), s.clear()), ((0, 0), 0));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, bytes) in [("a.vvp", 700), ("b.vvp", 300), ("c.1-0.new", 50), ("notes.txt", 5)] {
            std::fs::write(dir.join(name), vec![0; bytes]).unwrap();
        }
        assert_eq!((s.space(), s.clear(), s.space()), ((2, 1000), 0, (0, 0)));
        assert!(dir.join("c.1-0.new").exists() && dir.join("notes.txt").exists(), "what is being written stays");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_oldest_go_first() {
        let dir = std::env::temp_dir().join(format!("vv-parts-tidy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Store::new(dir.clone());
        let one = |n: u8| {
            let p = Print([n; 32]);
            let bytes = s.create(p, &[0; 1000]).unwrap().finish([0.0; 2]).unwrap();
            File::options().write(true).open(s.file(&p)).unwrap().set_modified(SystemTime::now() - Duration::from_secs(100 - n as u64)).unwrap();
            bytes
        };
        let bytes = (1..=5).map(one).last().unwrap();
        s.tidy(bytes * 3, &[Print([1; 32])].into());
        let left: Vec<u8> = (1..=5).filter(|n| s.size(&Print([*n; 32])).is_some()).collect();
        assert_eq!(left, [1, 4, 5]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
