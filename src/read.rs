//! What widgets can ask about the computer and the web, once the user agreed.

use crate::{Result, needs::Need};
use std::{
    collections::HashMap,
    io::Read,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering::Relaxed},
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};
use sysinfo::{Disks, Networks, System};

/// The most a page, a file or a command can give.
const MOST: u64 = 1 << 20;

/// Something slow, that arrives later.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Slow {
    Web(String),
    Run(String),
}

#[derive(Default)]
struct Got {
    value: Option<String>,
    asked: Option<Instant>,
    busy: bool,
    failed: bool,
}

/// Measures the processor on its own thread: the first time takes a second.
struct Processor {
    ask: Sender<()>,
    /// The last answer, as the bits of an f32.
    percent: Arc<AtomicU32>,
    asked: Instant,
}

impl Processor {
    fn start() -> Processor {
        let (ask, asked) = channel();
        let percent = Arc::new(AtomicU32::new(0));
        let to = percent.clone();
        thread::spawn(move || {
            let Ok(mut system) = System::new() else { return };
            system.refresh_cpu_usage();
            thread::sleep(Duration::from_millis(250));
            while asked.recv().is_ok() {
                system.refresh_cpu_usage();
                to.store(system.global_cpu_usage().to_bits(), Relaxed);
            }
        });
        let _ = ask.send(());
        Processor {
            ask,
            percent,
            asked: Instant::now(),
        }
    }
}

pub struct Readings {
    system: System,
    processor: Option<Processor>,
    networks: Networks,
    network: Option<(Instant, [f64; 2])>,
    disk: Option<(Instant, [u64; 2])>,
    slow: HashMap<Slow, Got>,
    sender: Sender<(Slow, std::result::Result<String, String>)>,
    arrived: Receiver<(Slow, std::result::Result<String, String>)>,
    /// Invented values, for pictures and tests.
    pub pretend: bool,
}

/// After a failure, how long before it asks again.
pub const RETRY: Duration = Duration::from_secs(30);

fn old(t: Instant, ms: u64) -> bool {
    t.elapsed() > Duration::from_millis(ms)
}

impl Readings {
    pub fn new() -> Result<Readings> {
        let (sender, arrived) = channel();
        Ok(Readings {
            system: System::new()?,
            processor: None,
            networks: Networks::new()?,
            network: None,
            disk: None,
            slow: HashMap::new(),
            sender,
            arrived,
            pretend: false,
        })
    }

    /// Did the last try of any slow reading fail?
    pub fn failed(&self) -> bool {
        self.slow.values().any(|g| g.failed)
    }

    /// How busy the processor is, from 0 to 100.
    pub fn cpu(&mut self) -> f64 {
        if self.pretend {
            return 37.0;
        }
        // It compares two moments, so the first answer is 0.
        let p = self.processor.get_or_insert_with(Processor::start);
        if old(p.asked, 400) {
            p.asked = Instant::now();
            let _ = p.ask.send(());
        }
        f32::from_bits(p.percent.load(Relaxed)) as f64
    }

    /// Used and total, in bytes.
    pub fn memory(&mut self) -> [u64; 2] {
        if self.pretend {
            return [9_400_000_000, 16_000_000_000];
        }
        self.system.refresh_memory();
        [self.system.used_memory(), self.system.total_memory()]
    }

    /// Free and total, in bytes, of the disk that holds the user's folder.
    pub fn disk(&mut self) -> [u64; 2] {
        if self.pretend {
            return [212_000_000_000, 512_000_000_000];
        }
        if self.disk.is_none_or(|d| old(d.0, 30_000)) {
            let home = home_folder();
            let disks = Disks::new_with_refreshed_list();
            let mine = disks
                .iter()
                .flat_map(|d| d.iter())
                .filter(|d| home.starts_with(d.mount_point()))
                .max_by_key(|d| d.mount_point().as_os_str().len());
            self.disk = Some((Instant::now(), mine.map_or([0, 1], |d| [d.available_space(), d.total_space().max(1)])));
        }
        self.disk.map_or([0, 1], |d| d.1)
    }

    /// Bytes a second, down and up.
    pub fn network(&mut self) -> [f64; 2] {
        if self.pretend {
            return [2_400_000.0, 310_000.0];
        }
        let now = Instant::now();
        match self.network {
            Some((at, v)) if !old(at, 400) => v,
            before => {
                self.networks.refresh(true);
                let sum = self.networks.values().fold([0u64; 2], |a, n| [a[0] + n.received(), a[1] + n.transmitted()]);
                let v = before.map_or([0.0; 2], |b| sum.map(|s| s as f64 / (now - b.0).as_secs_f64()));
                self.network = Some((now, v));
                v
            }
        }
    }

    /// Percent, and whether it is charging. Nothing on a computer without a battery.
    pub fn battery(&mut self) -> Option<(f64, bool)> {
        if self.pretend {
            return Some((82.0, false));
        }
        let b = battery::Manager::new().ok()?.batteries().ok()?.next()?.ok()?;
        let charging = matches!(b.state(), battery::State::Charging | battery::State::Full);
        Some((b.state_of_charge().value as f64 * 100.0, charging))
    }

    /// The last answer, or nothing yet. Asks again when it is older than `every`.
    pub fn slow(&mut self, what: Slow, every: Duration) -> Option<String> {
        let got = self.slow.entry(what.clone()).or_default();
        // After a failure it asks again soon, but not at every drawing.
        let every = if got.failed { every.min(RETRY) } else { every };
        if !self.pretend && !got.busy && got.asked.is_none_or(|a| a.elapsed() >= every) {
            (got.busy, got.asked) = (true, Some(Instant::now()));
            let sender = self.sender.clone();
            thread::spawn(move || {
                let r = match &what {
                    Slow::Web(u) => web(u),
                    Slow::Run(c) => run(c),
                };
                let _ = sender.send((what, r.map_err(|e| e.to_string())));
            });
        }
        got.value.clone()
    }

    /// Takes in what arrived: true when something did. Problems are printed.
    pub fn collect(&mut self) -> bool {
        let mut any = false;
        while let Ok((what, r)) = self.arrived.try_recv() {
            any = true;
            let got = self.slow.entry(what.clone()).or_default();
            (got.busy, got.failed) = (false, r.is_err());
            match r {
                Ok(v) => got.value = Some(v),
                // The last good answer stays.
                Err(e) => println!("{what:?}: {e}"),
            }
        }
        any
    }

    pub fn waiting(&self) -> bool {
        self.slow.values().any(|g| g.busy)
    }

    /// Puts an answer in place, for pictures and tests.
    pub fn put(&mut self, what: Slow, value: String) {
        self.slow.insert(
            what,
            Got {
                value: Some(value),
                asked: Some(Instant::now()),
                busy: false,
                failed: false,
            },
        );
    }
}

pub fn home_folder() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

pub fn file(path: &str) -> Result<String> {
    let full = path.strip_prefix("~/").map_or_else(|| PathBuf::from(path), |rest| home_folder().join(rest));
    // A pipe or a device could make everything wait.
    if full.exists() && !full.is_file() {
        return Err(format!("{path} is not a file").into());
    }
    let mut text = Vec::new();
    std::fs::File::open(full)
        .map_err(|e| format!("{path}: {e}"))?
        .take(MOST)
        .read_to_end(&mut text)?;
    Ok(String::from_utf8_lossy(&text).into_owned())
}

/// The site's name in an address, only for plain https.
pub fn host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let host = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    // A user name or a port could hide where it really goes.
    (!host.is_empty() && !host.contains(['@', ':', '\\', '%']) && !host.contains(char::is_whitespace)).then(|| host.to_lowercase())
}

fn web(url: &str) -> Result<String> {
    // It never follows a redirect: that could lead to a site nobody agreed to.
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .max_redirects(0)
        .max_redirects_will_error(true)
        .https_only(true)
        .user_agent("cubbyhole")
        .build()
        .into();
    Ok(agent.get(url).call()?.body_mut().with_config().limit(MOST).read_to_string()?)
}

/// Runs a program directly: no shell reads the line, so `;` and `|` mean nothing.
fn run(command: &str) -> Result<String> {
    let mut words = command.split_whitespace();
    let mut c = Command::new(words.next().ok_or("an empty command")?);
    c.args(words).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // no black window
    let mut child = c.spawn()?;
    let out = child.stdout.take().ok_or("no output")?;
    let reader = thread::spawn(move || {
        let mut text = Vec::new();
        let _ = out.take(MOST).read_to_end(&mut text);
        text
    });
    let end = Instant::now() + Duration::from_secs(15);
    while child.try_wait()?.is_none() {
        if Instant::now() > end {
            child.kill()?;
            child.wait()?;
            return Err("it took more than 15 seconds".into());
        }
        thread::sleep(Duration::from_millis(30));
    }
    Ok(String::from_utf8_lossy(&reader.join().map_err(|_| "the output could not be read")?)
        .trim_end()
        .to_string())
}

/// Is this address among the needs?
pub fn may_visit(needs: &[Need], url: &str) -> bool {
    host(url).is_some_and(|h| needs.contains(&Need::Web(h)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_site_that_was_agreed() {
        let needs = [Need::Web("api.example.com".into())];
        assert!(may_visit(&needs, "https://api.example.com/v1?q=1") && may_visit(&needs, "https://API.example.com"));
        for bad in [
            "http://api.example.com/",
            "https://example.com/",
            "https://api.example.com.evil.net/",
            concat!("https://api.example.com", "@evil.net/"),
            "https://evil.net/?api.example.com",
            "https://evil.net\\@api.example.com/",
            "https://api.example.com:8443/",
            "file:///etc/passwd",
        ] {
            assert!(!may_visit(&needs, bad), "{bad}");
        }
    }

    #[test]
    fn a_command_is_not_read_by_a_shell() {
        let out = run("cargo --version ; echo hacked").unwrap_or_default();
        assert!(!out.contains("hacked") || out.contains("error"));
    }
}
