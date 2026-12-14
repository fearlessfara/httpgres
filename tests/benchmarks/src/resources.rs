//! Best-effort process resource sampling. Never invents numbers.
//!
//! Linux: `/proc/<pid>/status` (VmRSS) and `/proc/<pid>/stat` (utime+stime jiffies).
//! macOS / other Unix: `ps` RSS (kB) and cumulative CPU time parsed to
//! centiseconds so deltas remain comparable within a run (not Linux jiffies).

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use crate::stats::ResourceSample;

pub fn read_rss_kb(pid: u32) -> Option<u64> {
    if let Some(kb) = read_rss_kb_proc(pid) {
        return Some(kb);
    }
    read_rss_kb_ps(pid)
}

fn read_rss_kb_proc(pid: u32) -> Option<u64> {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return Some(kb);
        }
    }
    None
}

fn read_rss_kb_ps(pid: u32) -> Option<u64> {
    let out = Command::new("ps")
        .args(["-o", "rss=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.split_whitespace().next()?.parse().ok()
}

/// Approximate CPU time units from `/proc/<pid>/stat` fields 14+15 (utime+stime).
/// On platforms without `/proc`, falls back to `ps` cumulative CPU time in
/// centiseconds (100ths of a second) so before/after deltas still work.
pub fn read_cpu_jiffies(pid: u32) -> Option<u64> {
    if let Some(j) = read_cpu_jiffies_proc(pid) {
        return Some(j);
    }
    read_cpu_centis_ps(pid)
}

fn read_cpu_jiffies_proc(pid: u32) -> Option<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // comm may contain spaces/parens; split after last ')' of the first field group.
    let after = stat.rsplit(')').next()?.trim_start();
    let parts: Vec<&str> = after.split_whitespace().collect();
    // After ')': state is [0], utime is [11], stime is [12] (1-indexed fields 14/15).
    if parts.len() < 13 {
        return None;
    }
    let utime: u64 = parts[11].parse().ok()?;
    let stime: u64 = parts[12].parse().ok()?;
    Some(utime.saturating_add(stime))
}

fn read_cpu_centis_ps(pid: u32) -> Option<u64> {
    // macOS/BSD: `time` is [[dd-]hh:]mm:ss
    let out = Command::new("ps")
        .args(["-o", "time=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let raw = text.split_whitespace().next()?;
    parse_ps_cputime_centis(raw)
}

fn parse_ps_cputime_centis(s: &str) -> Option<u64> {
    // Forms: SS[.ff], MM:SS[.ff], HH:MM:SS[.ff], DD-HH:MM:SS[.ff]
    // Darwin `ps -o time=` uses fractional seconds (e.g. `0:00.23`).
    let (days, rest) = if let Some((d, r)) = s.split_once('-') {
        (d.parse::<u64>().ok()?, r)
    } else {
        (0u64, s)
    };
    let parts: Vec<&str> = rest.split(':').collect();
    let (h, m, sec_s) = match parts.as_slice() {
        [ss] => (0u64, 0u64, *ss),
        [mm, ss] => (0u64, mm.parse::<u64>().ok()?, *ss),
        [hh, mm, ss] => (hh.parse::<u64>().ok()?, mm.parse::<u64>().ok()?, *ss),
        _ => return None,
    };
    let sec_f: f64 = sec_s.parse().ok()?;
    let total_secs = days as f64 * 86_400.0 + h as f64 * 3_600.0 + m as f64 * 60.0 + sec_f;
    if !total_secs.is_finite() || total_secs < 0.0 {
        return None;
    }
    Some((total_secs * 100.0).round() as u64)
}

pub fn sample_gateway(pid: Option<u32>) -> Option<ResourceSample> {
    let pid = pid?;
    let rss = read_rss_kb(pid);
    Some(ResourceSample {
        gateway_rss_kb: rss,
        gateway_cpu_jiffies: read_cpu_jiffies(pid),
        gateway_cpu_delta: None,
        cpu_units_per_request: None,
        peak_rss_kb: rss,
    })
}

/// Combine start/end samples into a single resource record with CPU delta.
pub fn merge_delta(
    before: Option<ResourceSample>,
    after: Option<ResourceSample>,
    samples: usize,
) -> Option<ResourceSample> {
    let after = after?;
    let mut out = after.clone();
    if let Some(b) = before {
        if let (Some(a_cpu), Some(b_cpu)) = (after.gateway_cpu_jiffies, b.gateway_cpu_jiffies) {
            let delta = a_cpu.saturating_sub(b_cpu);
            out.gateway_cpu_delta = Some(delta);
            if samples > 0 {
                out.cpu_units_per_request = Some(delta as f64 / samples as f64);
            }
        }
        out.peak_rss_kb = match (b.gateway_rss_kb, after.gateway_rss_kb) {
            (Some(x), Some(y)) => Some(x.max(y)),
            (Some(x), None) => Some(x),
            (None, Some(y)) => Some(y),
            (None, None) => None,
        };
    }
    Some(out)
}

pub fn discover_gateway_pid(listen_hint: &str) -> Option<u32> {
    // Prefer HTTPGRES_BENCH_GATEWAY_PID when the runner started the process.
    if let Ok(s) = std::env::var("HTTPGRES_BENCH_GATEWAY_PID") {
        if let Ok(pid) = s.parse::<u32>() {
            return Some(pid);
        }
    }
    // Fallback: scan /proc for a process whose cmdline contains httpgres and listen addr.
    let hint = listen_hint.to_string();
    let proc = PathBuf::from("/proc");
    let entries = fs::read_dir(proc).ok()?;
    for ent in entries.flatten() {
        let pid: u32 = ent.file_name().to_string_lossy().parse().ok()?;
        let cmdline = fs::read(ent.path().join("cmdline")).ok()?;
        let text = String::from_utf8_lossy(&cmdline);
        if text.contains("httpgres")
            && (hint.is_empty() || text.contains(&hint) || text.contains("listen"))
        {
            return Some(pid);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::parse_ps_cputime_centis;

    #[test]
    fn parses_ps_time_forms() {
        assert_eq!(parse_ps_cputime_centis("12"), Some(1200));
        assert_eq!(parse_ps_cputime_centis("1:02"), Some(6200));
        assert_eq!(parse_ps_cputime_centis("1:01:02"), Some(366_200));
        assert_eq!(parse_ps_cputime_centis("1-00:00:01"), Some(8_640_100));
        assert_eq!(parse_ps_cputime_centis("0:00.23"), Some(23));
        assert_eq!(parse_ps_cputime_centis("1:02.50"), Some(6250));
    }
}
