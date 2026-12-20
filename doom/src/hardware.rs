//! Hardware detection for safe concurrent local GGUF slot recommendations (1..=6).
use std::path::Path;
use std::thread;

#[derive(Clone, Debug)]
pub struct HardwareInfo {
    pub cpu_cores: usize,
    pub total_ram_mb: u64,
    pub avail_ram_mb: u64,
    pub max_recommended_slots: usize,
}

impl HardwareInfo {
    pub fn detect() -> Self {
        let cpu_cores = thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        let (total_ram_mb, avail_ram_mb) = detect_ram_mb();
        let max_recommended_slots = recommend_slots(cpu_cores, total_ram_mb);
        Self { cpu_cores, total_ram_mb, avail_ram_mb, max_recommended_slots }
    }

    pub fn summary(&self) -> String {
        if self.total_ram_mb > 0 {
            format!(
                "{} cores | {:.1} GB RAM ({:.1} GB free) | recommends up to {} local GGUF model(s)",
                self.cpu_cores,
                self.total_ram_mb as f64 / 1024.0,
                self.avail_ram_mb as f64 / 1024.0,
                self.max_recommended_slots
            )
        } else {
            format!(
                "{} cores | RAM unknown | recommends up to {} local GGUF model(s)",
                self.cpu_cores, self.max_recommended_slots
            )
        }
    }

    /// Estimate whether the PC can comfortably hold `total_file_mb` for local GGUF inference.
    pub fn can_fit_mb(&self, total_file_mb: u64) -> bool {
        if self.avail_ram_mb == 0 && self.total_ram_mb == 0 {
            return true;
        }
        // Leave ~2 GB headroom for OS/GUI and KV cache overhead (~1.35x weights).
        let needed = (total_file_mb as f64 * 1.35) as u64 + 1024;
        let budget = if self.avail_ram_mb > 0 { self.avail_ram_mb } else { self.total_ram_mb };
        budget >= needed
    }
}

pub fn recommend_slots(cpu_cores: usize, total_ram_mb: u64) -> usize {
    if total_ram_mb == 0 {
        return (cpu_cores / 2).clamp(1, 3);
    }
    let gb = total_ram_mb / 1024;
    let by_ram = if gb >= 48 {
        6
    } else if gb >= 32 {
        5
    } else if gb >= 24 {
        4
    } else if gb >= 16 {
        3
    } else if gb >= 8 {
        2
    } else {
        1
    };
    let by_cpu = (cpu_cores / 2).max(1);
    by_ram.min(by_cpu).clamp(1, 6)
}

pub fn file_size_mb(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len() / (1024 * 1024)).unwrap_or(0)
}

fn detect_ram_mb() -> (u64, u64) {
    #[cfg(target_os = "linux")]
    {
        if let Ok(txt) = std::fs::read_to_string("/proc/meminfo") {
            let mut total_kb = 0u64;
            let mut avail_kb = 0u64;
            for line in txt.lines() {
                if let Some(rest) = line.strip_prefix("MemTotal:") {
                    total_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
                } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                    avail_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
                }
            }
            if total_kb > 0 {
                return (total_kb / 1024, avail_kb / 1024);
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("sysctl").args(["-n", "hw.memsize"]).output() {
            if let Ok(bytes) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>() {
                let mb = bytes / (1024 * 1024);
                return (mb, mb * 6 / 10);
            }
        }
    }
    #[cfg(windows)]
    {
        if let Ok(out) = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "$o=Get-CimInstance Win32_OperatingSystem; Write-Output \"$($o.TotalVisibleMemorySize) $($o.FreePhysicalMemory)\"",
            ])
            .output()
        {
            let s = String::from_utf8_lossy(&out.stdout);
            let mut it = s.split_whitespace();
            let total_kb: u64 = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
            let free_kb: u64 = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
            if total_kb > 0 {
                return (total_kb / 1024, free_kb / 1024);
            }
        }
    }
    (0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_recommendations_scale_with_ram_and_cpu() {
        assert_eq!(recommend_slots(8, 4 * 1024), 1);
        assert_eq!(recommend_slots(8, 8 * 1024), 2);
        assert_eq!(recommend_slots(8, 16 * 1024), 3);
        assert_eq!(recommend_slots(16, 32 * 1024), 5);
        assert_eq!(recommend_slots(16, 64 * 1024), 6);
        assert_eq!(recommend_slots(2, 64 * 1024), 1);
    }
}
