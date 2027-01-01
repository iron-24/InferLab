use super::Values;
#[cfg(not(target_os = "macos"))]
use std::time::Duration;

#[cfg(not(target_os = "macos"))]
async fn output(command: &str, args: &[&str]) -> Option<String> {
    let mut cmd = tokio::process::Command::new(command);
    cmd.args(args).kill_on_drop(true).env("LC_ALL", "C");
    let data = tokio::time::timeout(Duration::from_millis(200), cmd.output())
        .await
        .ok()?
        .ok()?;
    data.status
        .success()
        .then(|| String::from_utf8_lossy(&data.stdout).into_owned())
}

#[cfg(target_os = "macos")]
use super::apple::cpu_ticks;
#[cfg(target_os = "linux")]
fn cpu_ticks() -> Option<[u64; 2]> {
    let text = std::fs::read_to_string("/proc/stat").ok()?;
    let ticks = text
        .lines()
        .next()?
        .split_whitespace()
        .skip(1)
        .take(8)
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    Some([ticks.iter().sum(), ticks.get(3)? + ticks.get(4)?])
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn cpu_ticks() -> Option<[u64; 2]> {
    None
}

#[cfg(any(not(target_os = "macos"), test))]
fn nvidia(data: &str, values: &mut Values) {
    // Max utilization and temperature; total memory and power only for complete readings.
    let rows: Vec<_> = data.lines().filter(|s| !s.is_empty()).collect();
    if rows.is_empty() {
        return;
    }
    for (i, key) in [
        "client_gpu_pct",
        "client_vram_gib",
        "client_power_w",
        "client_gpu_c",
    ]
    .iter()
    .enumerate()
    {
        let numbers = rows
            .iter()
            .map(|row| {
                row.split(',')
                    .nth(i)?
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.)
            })
            .collect::<Option<Vec<_>>>();
        if let Some(ns) = numbers {
            let value = match i {
                1 => ns.iter().sum::<f64>() / 1024.,
                2 => ns.iter().sum(),
                _ => ns.into_iter().fold(0., f64::max),
            };
            values.insert(key.to_string(), value);
        }
    }
}

#[derive(Default)]
pub(super) struct Local {
    previous: Option<[u64; 2]>,
    #[cfg(not(target_os = "macos"))]
    missing: bool,
}
impl Local {
    pub async fn read(&mut self) -> Values {
        let mut values = Values::new();
        let now = cpu_ticks();
        if let (Some([total, idle]), Some([old, rest])) = (now, self.previous)
            && total > old
            && idle >= rest
            && idle - rest <= total - old
        {
            values.insert(
                "client_cpu_pct".into(),
                100. * (1. - (idle - rest) as f64 / (total - old) as f64),
            );
        }
        self.previous = now;
        #[cfg(target_os = "macos")]
        super::apple::read(&mut values);
        #[cfg(not(target_os = "macos"))]
        if !self.missing {
            if let Some(data) = output(
                "nvidia-smi",
                &[
                    "--query-gpu=utilization.gpu,memory.used,power.draw,temperature.gpu",
                    "--format=csv,noheader,nounits",
                ],
            )
            .await
            {
                nvidia(&data, &mut values);
            } else {
                self.missing = true
            }
        }
        values
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_counters() {
        let mut values = Values::new();
        nvidia("12, 512, 40, 50\n90, 512, N/A, 65", &mut values);
        assert_eq!(values["client_gpu_pct"], 90.);
        assert_eq!(values["client_vram_gib"], 1.);
        assert!(!values.contains_key("client_power_w"));
    }
}
