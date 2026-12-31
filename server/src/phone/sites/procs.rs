use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::Command;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    pub since: u64,
    pub command: String,
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
fn run(program: &str, args: &[&str]) -> String {
    Command::new(program).args(args).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

pub fn short(command: &str) -> String {
    let words: Vec<&str> = command.split_whitespace().collect();
    let mut out: Vec<String> = vec![];
    for (n, w) in words.iter().enumerate() {
        let w = if n == 0 || (n == 1 && words[0].ends_with("node")) { w.rsplit('/').next().unwrap_or(w) } else { w };
        out.push(w.to_string());
    }
    out.join(" ").chars().take(160).collect()
}

pub fn parse_stat(stat: &str, ticks: u64, boot: u64) -> Option<(u32, u64)> {
    let after = &stat[stat.rfind(')')? + 2..];
    let f: Vec<&str> = after.split_whitespace().collect();
    let ppid = f.get(1)?.parse().ok()?;
    let start: u64 = f.get(19)?.parse().ok()?;
    Some((ppid, boot + start / ticks.max(1)))
}

#[cfg(target_os = "linux")]
pub fn all() -> Vec<Proc> {
    let boot = std::fs::read_to_string("/proc/stat").ok().and_then(|s| s.lines().find_map(|l| l.strip_prefix("btime ")?.trim().parse().ok())).unwrap_or(0);
    let Ok(dir) = std::fs::read_dir("/proc") else { return vec![] };
    dir.flatten()
        .filter_map(|e| {
            let pid: u32 = e.file_name().to_str()?.parse().ok()?;
            let (ppid, since) = parse_stat(&std::fs::read_to_string(e.path().join("stat")).ok()?, 100, boot)?;
            let raw = std::fs::read(e.path().join("cmdline")).ok()?;
            let command = String::from_utf8_lossy(&raw).split('\0').filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
            (!command.is_empty()).then_some(Proc { pid, ppid, since, command })
        })
        .collect()
}

#[cfg(not(target_os = "linux"))]
pub fn all() -> Vec<Proc> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    parse_ps(&run("ps", &["-axww", "-o", "pid=,ppid=,etime=,command="]), now)
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn etime(s: &str) -> Option<u64> {
    let (days, rest) = match s.split_once('-') {
        Some((d, r)) => (d.parse::<u64>().ok()?, r),
        None => (0, s),
    };
    let parts: Vec<u64> = rest.split(':').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let secs = parts.iter().fold(0, |n, p| n * 60 + p);
    Some(days * 86_400 + secs)
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn parse_ps(text: &str, now: u64) -> Vec<Proc> {
    text.lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            let pid = w.next()?.parse().ok()?;
            let ppid = w.next()?.parse().ok()?;
            let since = now.saturating_sub(etime(w.next()?)?);
            let command = w.collect::<Vec<_>>().join(" ");
            Some(Proc { pid, ppid, since, command })
        })
        .collect()
}

#[cfg(target_os = "linux")]
pub fn cwd(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

#[cfg(not(target_os = "linux"))]
pub fn cwd(pid: u32) -> Option<PathBuf> {
    let out = run("lsof", &["-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"]);
    out.lines().find_map(|l| l.strip_prefix('n')).map(PathBuf::from)
}

pub fn parse_net(text: &str) -> Vec<(u16, u64)> {
    text.lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.get(3) != Some(&"0A") {
                return None;
            }
            let port = u16::from_str_radix(f.get(1)?.rsplit(':').next()?, 16).ok()?;
            Some((port, f.get(9)?.parse().ok()?))
        })
        .collect()
}

#[cfg(target_os = "linux")]
pub fn listening() -> Vec<(u16, u32)> {
    let mut socks: HashMap<u64, u16> = HashMap::new();
    for file in ["/proc/net/tcp", "/proc/net/tcp6"] {
        for (port, inode) in parse_net(&std::fs::read_to_string(file).unwrap_or_default()) {
            socks.insert(inode, port);
        }
    }
    let mut out: HashSet<(u16, u32)> = HashSet::new();
    let Ok(dir) = std::fs::read_dir("/proc") else { return vec![] };
    for e in dir.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
        let Ok(fds) = std::fs::read_dir(e.path().join("fd")) else { continue };
        for fd in fds.flatten() {
            let Ok(link) = std::fs::read_link(fd.path()) else { continue };
            let inode = link.to_str().and_then(|l| l.strip_prefix("socket:[")?.strip_suffix(']')?.parse::<u64>().ok());
            if let Some(port) = inode.and_then(|i| socks.get(&i)) {
                out.insert((*port, pid));
            }
        }
    }
    let mut v: Vec<(u16, u32)> = out.into_iter().collect();
    v.sort();
    v
}

#[cfg(not(target_os = "linux"))]
pub fn listening() -> Vec<(u16, u32)> {
    parse_lsof(&run("lsof", &["-nP", "-iTCP", "-sTCP:LISTEN", "-Fpn"]))
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn parse_lsof(text: &str) -> Vec<(u16, u32)> {
    let (mut pid, mut out) = (0u32, HashSet::new());
    for l in text.lines() {
        if let Some(p) = l.strip_prefix('p') {
            pid = p.parse().unwrap_or(0);
        } else if let Some(port) = l.strip_prefix('n').and_then(|n| n.rsplit(':').next()?.parse::<u16>().ok()) {
            out.insert((port, pid));
        }
    }
    let mut v: Vec<(u16, u32)> = out.into_iter().filter(|(_, p)| *p > 0).collect();
    v.sort();
    v
}

pub fn below(all: &[Proc], root: u32) -> Vec<Proc> {
    let mut kids: HashMap<u32, Vec<&Proc>> = HashMap::new();
    for p in all {
        kids.entry(p.ppid).or_default().push(p);
    }
    let (mut out, mut todo) = (vec![], vec![root]);
    while let Some(pid) = todo.pop() {
        for k in kids.get(&pid).into_iter().flatten() {
            if k.pid != root && out.len() < 2_000 {
                out.push((*k).clone());
                todo.push(k.pid);
            }
        }
    }
    out
}

pub fn stop(all: &[Proc], pid: u32) -> bool {
    let mut tree: Vec<u32> = below(all, pid).iter().map(|p| p.pid).collect();
    tree.push(pid);
    let ids: Vec<String> = tree.iter().map(u32::to_string).collect();
    let mut args = vec!["-TERM", "--"];
    args.extend(ids.iter().map(String::as_str));
    Command::new("kill").args(&args).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_tables_read_right() {
        assert_eq!(parse_stat("4121 (node (dev)) S 4000 4121 4000 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 5000 0 0", 100, 1_000), Some((4000, 1_050)));
        let net = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 00000000:0BB8 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 77 1\n   1: 0100007F:1F90 0100007F:9C40 01 00000000:00000000 00:00000000 00000000  1000        0 78 1\n";
        assert_eq!(parse_net(net), vec![(3000, 77)]);
        assert_eq!(parse_lsof("p4121\nf21\nn*:3000\np90\nn127.0.0.1:5173\nn[::1]:5173\n"), vec![(3000, 4121), (5173, 90)]);
        assert_eq!(etime("1-02:03:04"), Some(93_784));
        assert_eq!(etime("05:07"), Some(307));
        let ps = parse_ps("  10     1   01:00 /usr/local/bin/node /w/aurora/node_modules/.bin/vite --port 3000\n  11    10 00:10 sh -c x\n", 1_000);
        assert_eq!((ps[0].since, ps[1].ppid), (940, 10));
        assert_eq!(short(&ps[0].command), "node vite --port 3000");
        assert_eq!(below(&ps, 1).len(), 2);
        assert_eq!(below(&ps, 10).iter().map(|p| p.pid).collect::<Vec<_>>(), [11]);
    }
}
