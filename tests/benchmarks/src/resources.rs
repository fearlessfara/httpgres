//! Best-effort process resource sampling (Linux /proc). Never invents numbers.

use std::fs;
use std::path::PathBuf;

use crate::stats::ResourceSample;

pub fn read_rss_kb(pid: u32) -> Option<u64> {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return Some(kb);
        }
    }
    None
}

/// Approximate CPU time in jiffies from /proc/<pid>/stat fields 14+15 (utime+stime).
pub fn read_cpu_jiffies(pid: u32) -> Option<u64> {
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

pub fn sample_gateway(pid: Option<u32>) -> Option<ResourceSample> {
    let pid = pid?;
    Some(ResourceSample {
        gateway_rss_kb: read_rss_kb(pid),
        gateway_cpu_jiffies: read_cpu_jiffies(pid),
    })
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
