//! What a widget may touch. It says so in its first lines, and the user agrees once.

use crate::Result;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Need {
    Cpu,
    Memory,
    Disk,
    Battery,
    Network,
    Web(String),
    File(String),
    Run(String),
}

impl Need {
    fn read(text: &str) -> Result<Need> {
        let (kind, rest) = text.split_once(' ').unwrap_or((text, ""));
        let rest = rest.trim();
        Ok(match (kind, rest) {
            ("cpu", "") => Need::Cpu,
            ("memory", "") => Need::Memory,
            ("disk", "") => Need::Disk,
            ("battery", "") => Need::Battery,
            ("network", "") => Need::Network,
            ("web", host) if !host.is_empty() && !host.contains(['/', ':', '*', ' ', '@']) => Need::Web(host.to_lowercase()),
            ("web", _) => return Err("write only the site's name, like `web api.example.com`".into()),
            ("file", path) if !path.is_empty() => Need::File(path.into()),
            ("run", command) if !command.is_empty() => Need::Run(command.into()),
            _ => return Err(format!("`{text}` is not something a widget can need. Use cpu, memory, disk, battery, network, web, file or run").into()),
        })
    }

    /// Can this one do harm, or tell someone else about the user?
    pub fn is_strong(&self) -> bool {
        matches!(self, Need::Web(_) | Need::File(_) | Need::Run(_))
    }
}

impl fmt::Display for Need {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Need::Cpu => write!(f, "see how busy the processor is"),
            Need::Memory => write!(f, "see how much memory is in use"),
            Need::Disk => write!(f, "see how much disk is free"),
            Need::Battery => write!(f, "see the battery"),
            Need::Network => write!(f, "see how fast data comes and goes"),
            Need::Web(h) => write!(f, "connect to {h}"),
            Need::File(p) => write!(f, "read the file {p}"),
            Need::Run(c) => write!(f, "run the command {c}"),
        }
    }
}

/// The lines that start with `//!` at the top of a widget.
#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub needs: Vec<Need>,
    /// Seconds between two drawings.
    pub every: f64,
}

pub fn header(code: &str) -> Result<Header> {
    let mut h = Header { needs: vec![], every: 60.0 };
    for (i, line) in code.trim_start_matches('\u{feff}').lines().enumerate() {
        let Some(line) = line.trim().strip_prefix("//!") else { break };
        let Some((key, value)) = line.split_once(':') else { continue };
        let at = |e: Box<dyn std::error::Error + Send + Sync>| format!("line {}: {e}", i + 1);
        match key.trim() {
            "needs" => {
                for part in value.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                    h.needs.push(Need::read(part).map_err(at)?);
                }
            }
            "every" => h.every = seconds(value.trim()).map_err(at)?,
            _ => {}
        }
    }
    h.needs.sort();
    h.needs.dedup();
    Ok(h)
}

fn seconds(text: &str) -> Result<f64> {
    let split = text.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(text.len());
    let (n, unit) = text.split_at(split);
    let unit = match unit.trim() {
        "s" | "" => 1.0,
        "m" => 60.0,
        "h" => 3600.0,
        _ => return Err("write the time like 1s, 5m or 2h".into()),
    };
    let n: f64 = n.parse().map_err(|_| "write the time like 1s, 5m or 2h")?;
    Ok((n * unit).clamp(0.1, 86400.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_lines_say_what_a_widget_needs() {
        let h = header("//! needs: cpu, web API.example.com\n//! every: 5m\n\n//! needs: disk\nfn draw() {}").unwrap();
        assert_eq!(
            h,
            Header {
                needs: vec![Need::Cpu, Need::Web("api.example.com".into())],
                every: 300.0
            }
        );
    }

    #[test]
    fn a_vague_need_is_refused() {
        for bad in ["web *", "web https://a.com/x", "web a.com:22", "web", "file", "camera", "run"] {
            assert!(header(&format!("//! needs: {bad}")).is_err(), "{bad}");
        }
        assert!(header("//! name\n//! every: soon").unwrap_err().to_string().starts_with("line 2"));
    }
}
