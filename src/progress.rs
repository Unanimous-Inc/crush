//! One progress line, honest about whether a person is looking: a rewriting line
//! on a terminal, and period-separated lines on a pipe or a log so nothing is
//! lost to carriage returns.

use std::io::{IsTerminal, Write};
use std::time::{Duration, Instant};

pub struct Progress {
    enabled: bool,
    tty: bool,
    total: u64,
    done: u64,
    start: Instant,
    last: Instant,
    printed: bool,
}

impl Progress {
    pub fn new(enabled: bool, total: u64) -> Self {
        let now = Instant::now();
        Progress {
            enabled,
            tty: std::io::stderr().is_terminal(),
            total,
            done: 0,
            start: now,
            last: now - Duration::from_secs(10),
            printed: false,
        }
    }

    pub fn add(&mut self, n: u64) {
        self.done += n;
        self.maybe_print();
    }

    fn maybe_print(&mut self) {
        if !self.enabled {
            return;
        }
        let now = Instant::now();
        let gap = if self.tty {
            Duration::from_millis(120)
        } else {
            Duration::from_secs(5)
        };
        if now.duration_since(self.last) < gap {
            return;
        }
        self.last = now;
        let el = now.duration_since(self.start).as_secs_f64().max(1e-9);
        let rate = self.done as f64 / el / 1e6;
        let line = if self.total > 0 {
            let pct = (self.done.min(self.total) as f64) * 100.0 / self.total as f64;
            let eta = if self.done > 0 {
                let left = self.total.saturating_sub(self.done) as f64 / (self.done as f64 / el);
                format!(" ETA {:>4}s", left as u64)
            } else {
                String::new()
            };
            format!(
                "{:>5.1}%  {:>9} / {}  {:>7.1} MB/s{}",
                pct,
                human(self.done),
                human(self.total),
                rate,
                eta
            )
        } else {
            format!("{:>9}  {:>7.1} MB/s", human(self.done), rate)
        };
        let mut err = std::io::stderr();
        if self.tty {
            let _ = write!(err, "\r{line}\x1b[K");
            self.printed = true;
        } else {
            let _ = writeln!(err, "crush: {line}");
        }
        let _ = err.flush();
    }

    pub fn finish(&mut self) {
        if !self.enabled {
            return;
        }
        if self.tty && self.printed {
            let _ = write!(std::io::stderr(), "\r\x1b[K");
        }
        let _ = std::io::stderr().flush();
        self.printed = false;
    }

    /// Whether anything has been written so far.
    pub fn wrote_anything(&self) -> bool {
        self.printed
    }

    pub fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }
}

pub fn human(n: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1000.0 && i < U.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_sizes() {
        assert_eq!(human(0), "0 B");
        assert_eq!(human(999), "999 B");
        assert_eq!(human(1000), "1.0 KB");
        assert_eq!(human(1_500_000), "1.5 MB");
    }

    #[test]
    fn disabled_progress_writes_nothing() {
        let mut p = Progress::new(false, 100);
        p.add(50);
        p.finish();
        assert!(!p.wrote_anything());
    }
}
