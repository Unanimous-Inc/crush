//! What the machine has: cores, memory, caches, and this process's peak RSS.

use std::fs;

/// Logical CPUs the process may run on.
pub fn cpus() -> usize {
    if let Ok(s) = fs::read_to_string("/sys/fs/cgroup/cpu.max") {
        let mut it = s.split_whitespace();
        if let (Some(q), Some(p)) = (it.next(), it.next()) {
            if q != "max" {
                if let (Ok(q), Ok(p)) = (q.parse::<u64>(), p.parse::<u64>()) {
                    if q > 0 && p > 0 {
                        return ((q / p) as usize).max(1);
                    }
                }
            }
        }
    }
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
}

/// Bytes of memory this process can plausibly use: the smaller of what the
/// cgroup allows and what is free.
pub fn memory_budget() -> u64 {
    let mut total: u64 = 0;
    if let Ok(s) = fs::read_to_string("/sys/fs/cgroup/memory.max") {
        let s = s.trim();
        if s != "max" {
            total = s.parse().unwrap_or(0);
        }
    }
    if total == 0 {
        total = meminfo_kb("MemTotal").saturating_mul(1024);
    }
    let avail = if let Ok(s) = fs::read_to_string("/sys/fs/cgroup/memory.current") {
        s.trim()
            .parse::<u64>()
            .ok()
            .map(|used| total.saturating_sub(used))
            .unwrap_or(0)
    } else {
        0
    };
    let avail = if avail > 0 {
        avail
    } else {
        meminfo_kb("MemAvailable").saturating_mul(1024)
    };
    avail.max(64 << 20)
}

fn meminfo_kb(key: &str) -> u64 {
    let Ok(s) = fs::read_to_string("/proc/meminfo") else {
        return 0;
    };
    for line in s.lines() {
        if let Some(rest) = line.strip_prefix(key) {
            let num: String = rest
                .trim_start_matches(':')
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            return num.parse().unwrap_or(0);
        }
    }
    0
}

/// Peak resident set size of this process in bytes.
pub fn peak_rss() -> u64 {
    let Ok(s) = fs::read_to_string("/proc/self/status") else {
        return 0;
    };
    for line in s.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            let num: String = rest
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            return num.parse::<u64>().unwrap_or(0) * 1024;
        }
    }
    0
}

/// Model name of the first CPU, for `crush info`.
pub fn cpu_model() -> String {
    let Ok(s) = fs::read_to_string("/proc/cpuinfo") else {
        return "unknown".into();
    };
    for line in s.lines() {
        if let Some(rest) = line.strip_prefix("model name") {
            if let Some(v) = rest.split(':').nth(1) {
                return v.trim().to_string();
            }
        }
    }
    "unknown".into()
}

/// Bytes of L2/L3 cache, for sizing match finder tables.
pub fn cache_bytes(level: &str) -> u64 {
    let Ok(entries) = fs::read_dir("/sys/devices/system/cpu/cpu0/cache") else {
        return 0;
    };
    let mut total = 0;
    for e in entries.flatten() {
        let p = e.path();
        let Ok(kind) = fs::read_to_string(p.join("level")) else {
            continue;
        };
        if kind.trim() == level {
            if let Ok(size) = fs::read_to_string(p.join("size")) {
                total = total.max(parse_size(size.trim()));
            }
        }
    }
    total
}

/// Parse a size like `32K`, `4M`, `8G`, or a plain byte count.
pub fn parse_size(s: &str) -> u64 {
    let s = s.trim();
    let (num, mult) = match s.chars().last() {
        Some(c) if c.eq_ignore_ascii_case(&'k') => (&s[..s.len() - 1], 1u64 << 10),
        Some(c) if c.eq_ignore_ascii_case(&'m') => (&s[..s.len() - 1], 1u64 << 20),
        Some(c) if c.eq_ignore_ascii_case(&'g') => (&s[..s.len() - 1], 1u64 << 30),
        _ => (s, 1),
    };
    let v: f64 = num.trim().parse().unwrap_or(0.0);
    (v * mult as f64) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_parse() {
        assert_eq!(parse_size("1024"), 1024);
        assert_eq!(parse_size("2K"), 2048);
        assert_eq!(parse_size("3M"), 3 << 20);
        assert_eq!(parse_size("1.5G"), (1.5 * (1u64 << 30) as f64) as u64);
    }

    #[test]
    fn machine_facts_are_nonzero() {
        assert!(cpus() >= 1);
        assert!(memory_budget() >= 64 << 20);
        assert!(!cpu_model().is_empty());
    }
}
