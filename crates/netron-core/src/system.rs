/**
 * عينات المعالج والذاكرة والشبكة، والطقس من Open-Meteo بلا مفتاح.
 */
use serde::Serialize;
use serde_json::Value;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use sysinfo::{Disks, Networks, System};

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SystemSample {
    pub cpu_percent: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub mem_percent: f32,
    /// بايت في الثانية.
    pub net_rx_bytes: u64,
    pub net_tx_bytes: u64,
    pub hostname: String,
    pub platform: String,
    pub uptime_secs: u64,
    pub disk_used: u64,
    pub disk_total: u64,
    pub disk_percent: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WeatherReport {
    pub place: String,
    pub temperature: f64,
    pub summary: String,
}

pub fn sample_system(system: &mut System) -> SystemSample {
    system.refresh_cpu_usage();
    system.refresh_memory();
    let cpus = system.cpus();
    let cpu = if cpus.is_empty() {
        0.0
    } else {
        cpus.iter().map(|cpu| cpu.cpu_usage()).sum::<f32>() / cpus.len() as f32
    };
    let total = system.total_memory();
    let used = system.used_memory();
    let (rx, tx) = network_rate();
    let (disk_total, disk_used) = disk_space();
    SystemSample {
        cpu_percent: cpu,
        mem_used: used,
        mem_total: total,
        mem_percent: if total == 0 { 0.0 } else { used as f32 / total as f32 * 100.0 },
        net_rx_bytes: rx,
        net_tx_bytes: tx,
        hostname: System::host_name().unwrap_or_default(),
        platform: System::name().unwrap_or_else(|| std::env::consts::OS.into()),
        uptime_secs: System::uptime(),
        disk_used,
        disk_total,
        disk_percent: if disk_total == 0 { 0.0 } else { disk_used as f32 / disk_total as f32 * 100.0 },
    }
}

/// آخر قراءة للأقراص: تعدادها يخاطب كل قرص، والمساحة لا تتغير كل ثانيتين.
const DISK_REFRESH: Duration = Duration::from_secs(60);

fn disk_space() -> (u64, u64) {
    static LAST: Mutex<Option<(Instant, (u64, u64))>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|err| err.into_inner());
    if let Some((at, space)) = *last {
        if at.elapsed() < DISK_REFRESH {
            return space;
        }
    }
    let disks = Disks::new_with_refreshed_list();
    let space = disks.list().iter().max_by_key(|disk| disk.total_space()).map_or((0, 0), |disk| {
        let total = disk.total_space();
        (total, total.saturating_sub(disk.available_space()))
    });
    *last = Some((Instant::now(), space));
    space
}

/// أقصر فترة تُحسب منها السرعة؛ قراءة أقرب تعيد آخر سرعة محسوبة.
const NET_WINDOW: Duration = Duration::from_millis(500);

struct NetReading {
    at: Instant,
    networks: Networks,
    rate: (u64, u64),
}

/// سرعة الشبكة بايت/ث (استقبال، إرسال) منذ القراءة السابقة، على كل الأنظمة.
fn network_rate() -> (u64, u64) {
    static LAST: Mutex<Option<NetReading>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|err| err.into_inner());
    let Some(reading) = last.as_mut() else {
        *last = Some(NetReading { at: Instant::now(), networks: Networks::new_with_refreshed_list(), rate: (0, 0) });
        return (0, 0);
    };
    let elapsed = reading.at.elapsed();
    if elapsed < NET_WINDOW {
        return reading.rate;
    }
    reading.networks.refresh(true);
    reading.at = Instant::now();
    let (rx, tx) = reading.networks.iter().filter(|(name, _)| !is_loopback(name)).fold((0, 0), |(rx, tx), (_, data)| (rx + data.received(), tx + data.transmitted()));
    reading.rate = (per_second(rx, elapsed), per_second(tx, elapsed));
    reading.rate
}

fn is_loopback(name: &str) -> bool {
    name == "lo" || name.to_lowercase().contains("loopback")
}

fn per_second(bytes: u64, elapsed: Duration) -> u64 {
    (bytes as f64 / elapsed.as_secs_f64().max(0.001)) as u64
}

pub fn format_sample(sample: &SystemSample) -> String {
    format!(
        "CPU {:.0}% · RAM {:.0}% · net down {} B/s up {} B/s",
        sample.cpu_percent, sample.mem_percent, sample.net_rx_bytes, sample.net_tx_bytes
    )
}

pub async fn fetch_weather(place: &str) -> Option<WeatherReport> {
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(5)).build().ok()?;
    let (mut name, mut lat, mut lon) = (place.trim().to_string(), 24.7136, 46.6753);
    if name.is_empty() {
        if let Ok(response) = client.get("https://ipwho.is/").send().await {
            if let Ok(data) = response.json::<Value>().await {
                if data["success"] == true {
                    if let (Some(la), Some(lo)) = (data["latitude"].as_f64(), data["longitude"].as_f64()) {
                        lat = la;
                        lon = lo;
                        name = data["city"].as_str().unwrap_or("here").to_string();
                    }
                }
            }
        }
    } else if let Ok(response) = client.get(format!("https://geocoding-api.open-meteo.com/v1/search?name={}&count=1", urlencoding::encode(&name))).send().await {
        if let Ok(data) = response.json::<Value>().await {
            let hit = &data["results"][0];
            if let (Some(la), Some(lo)) = (hit["latitude"].as_f64(), hit["longitude"].as_f64()) {
                lat = la;
                lon = lo;
                name = format!("{}{}", hit["name"].as_str().unwrap_or(&name), hit["country"].as_str().map(|c| format!(", {c}")).unwrap_or_default());
            }
        }
    }
    let url = format!("https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,weather_code");
    let response = client.get(url).send().await.ok()?;
    let data: Value = response.json().await.ok()?;
    let temperature = data["current"]["temperature_2m"].as_f64()?;
    let code = data["current"]["weather_code"].as_i64().unwrap_or(-1);
    let summary = match code {
        0 => "clear",
        1 | 2 => "partly cloudy",
        3 => "overcast",
        45 | 48 => "fog",
        51 | 61 | 63 | 80 => "rain",
        71 => "snow",
        95 => "thunderstorm",
        _ => "unknown",
    };
    Some(WeatherReport { place: if name.is_empty() { "here".into() } else { name }, temperature, summary: summary.into() })
}

pub fn format_weather(report: Option<&WeatherReport>) -> String {
    match report {
        Some(report) => format!("{:.0}°C and {} in {}", report.temperature, report.summary, report.place),
        None => "unavailable".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_is_a_rate_and_loopback_is_not_traffic() {
        assert_eq!(per_second(4_000, Duration::from_secs(2)), 2_000);
        assert!(is_loopback("lo") && is_loopback("Loopback Pseudo-Interface 1"));
        assert!(!is_loopback("wlo1") && !is_loopback("Ethernet"));
    }

    #[test]
    fn a_sample_reports_memory_and_a_repeated_one_reuses_the_disk_reading() {
        let mut system = System::new();
        let first = sample_system(&mut system);
        assert!(first.mem_total > 0 && first.mem_used <= first.mem_total);
        assert_eq!(sample_system(&mut system).disk_used, first.disk_used);
    }
}
