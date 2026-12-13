//! This Mac's CPUs and memory, the most New Sandbox lets a sandbox have.

use std::path::Path;
use std::time::Duration;

use crate::cli::process;

/// What this Mac has. A zero means Pail couldn't find out, and sets no upper limit for it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Host {
    /// Logical CPUs, as sbx counts them for "all host CPUs".
    pub cpus: u32,
    /// Memory in MiB.
    pub memory_mib: u64,
}

/// Asks macOS. It runs `sysctl`, so it blocks: the app calls it from a background task.
pub fn find() -> Host {
    let cpus = std::thread::available_parallelism()
        .map_or(0, |n| u32::try_from(n.get()).unwrap_or(u32::MAX));
    let sysctl = Path::new("/usr/sbin/sysctl");
    let memory_mib = match process::output(sysctl, &["-n", "hw.memsize"], Duration::from_secs(5)) {
        Ok(out) if out.status.success() => parse_memsize(&out.stdout),
        _ => 0,
    };
    Host { cpus, memory_mib }
}

/// `sysctl -n hw.memsize` prints the memory in bytes, `17179869184` for 16 GiB.
fn parse_memsize(out: &[u8]) -> u64 {
    std::str::from_utf8(out)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map_or(0, |bytes| bytes >> 20)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_memory_in_mib() {
        assert_eq!(parse_memsize(b"17179869184\n"), 16 * 1024);
        assert_eq!(parse_memsize(b"not a number"), 0);
        assert_eq!(parse_memsize(b""), 0);
    }

    #[test]
    fn this_mac_has_cpus_and_memory() {
        let host = find();
        assert!(host.cpus >= 1, "{host:?}");
        assert!(host.memory_mib >= 1024, "{host:?}");
    }
}
