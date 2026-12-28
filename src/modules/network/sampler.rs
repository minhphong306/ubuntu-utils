use std::io;
use std::time::Instant;

/// Aggregate byte counters across all non-loopback interfaces.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IfaceTotals {
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

/// Parse the contents of `/proc/net/dev`, summing counters over every
/// interface except `lo`.
///
/// Expected line format:
/// `  eth0: <rx_bytes> <rx_packets> ... <tx_bytes> ...`
/// where rx_bytes is field 0 and tx_bytes is field 8 after the colon.
pub fn parse_proc_net_dev(input: &str) -> IfaceTotals {
    let mut totals = IfaceTotals::default();
    for line in input.lines() {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        if name.trim() == "lo" {
            continue;
        }
        let fields: Vec<&str> = rest.split_whitespace().collect();
        if fields.len() < 9 {
            continue;
        }
        let (Ok(rx), Ok(tx)) = (fields[0].parse::<u64>(), fields[8].parse::<u64>()) else {
            continue;
        };
        totals.rx_bytes += rx;
        totals.tx_bytes += tx;
    }
    totals
}

/// Compute a per-second rate from two counter samples.
pub fn compute_rate(previous: u64, current: u64, elapsed_secs: f64) -> f64 {
    if elapsed_secs <= 0.0 || current < previous {
        // Counter reset (interface went down/up); report 0 rather than garbage.
        return 0.0;
    }
    (current - previous) as f64 / elapsed_secs
}

/// Format a byte-per-second rate using binary units.
pub fn format_rate(bytes_per_sec: f64) -> String {
    const UNITS: [&str; 4] = ["B/s", "KB/s", "MB/s", "GB/s"];
    let mut value = bytes_per_sec.max(0.0);
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Reads `/proc/net/dev` once per call and derives throughput rates.
pub struct NetSampler {
    previous: Option<(IfaceTotals, Instant)>,
}

impl NetSampler {
    pub fn new() -> Self {
        Self { previous: None }
    }

    /// Take a new sample. Returns `(rx_bps, tx_bps)`; the first sample
    /// after construction reports zero.
    pub fn sample(&mut self) -> io::Result<(f64, f64)> {
        self.sample_from(&std::fs::read_to_string("/proc/net/dev")?)
            .ok_or_else(|| io::Error::other("could not parse /proc/net/dev"))
    }

    fn sample_from(&mut self, contents: &str) -> Option<(f64, f64)> {
        let now = Instant::now();
        let totals = parse_proc_net_dev(contents);
        let rates = self.previous.map(|(prev, at)| {
            let dt = at.elapsed().as_secs_f64();
            (
                compute_rate(prev.rx_bytes, totals.rx_bytes, dt),
                compute_rate(prev.tx_bytes, totals.tx_bytes, dt),
            )
        });
        self.previous = Some((totals, now));
        Some(rates.unwrap_or((0.0, 0.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 100     10    0    0    0     0          0         0      200       20    0    0    0     0       0          0
  eth0: 1000    10    0    0    0     0          0         0      3000       20    0    0    0     0       0          0
  wlan0: 5000   10    0    0    0     0          0         0      7000       20    0    0    0     0       0          0
";

    #[test]
    fn parses_and_skips_loopback() {
        let totals = parse_proc_net_dev(SAMPLE);
        assert_eq!(totals.rx_bytes, 6000);
        assert_eq!(totals.tx_bytes, 10000);
    }

    #[test]
    fn handles_empty_input() {
        assert_eq!(parse_proc_net_dev(""), IfaceTotals::default());
    }

    #[test]
    fn compute_rate_basic() {
        assert_eq!(compute_rate(1000, 2000, 2.0), 500.0);
    }

    #[test]
    fn compute_rate_counter_reset() {
        assert_eq!(compute_rate(2000, 1000, 1.0), 0.0);
    }

    #[test]
    fn compute_rate_zero_elapsed() {
        assert_eq!(compute_rate(0, 1000, 0.0), 0.0);
    }

    #[test]
    fn format_rate_units() {
        assert_eq!(format_rate(0.0), "0 B/s");
        assert_eq!(format_rate(512.0), "512 B/s");
        assert_eq!(format_rate(1536.0), "1.5 KB/s");
        assert_eq!(format_rate(2.5 * 1024.0 * 1024.0), "2.5 MB/s");
        assert_eq!(format_rate(1024.0_f64.powi(3)), "1.0 GB/s");
    }
}
