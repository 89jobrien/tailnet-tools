//! Battery and uptime telemetry: readings, log-line formatting, threshold
//! alerts, low-battery duty cycling, log parsing, and sparkline rendering.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChargeStatus {
    Charging,
    Discharging,
    Full,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatteryHealth {
    Good,
    Overheat,
    Dead,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatteryReading {
    pub percentage: u8,
    pub status: ChargeStatus,
    pub health: BatteryHealth,
}

pub fn format_battery_line(reading: &BatteryReading, timestamp: &str) -> String {
    format!(
        "{timestamp} level={}% status={:?} health={:?}",
        reading.percentage, reading.status, reading.health
    )
}

/// Threshold crossings worth surfacing.
pub fn battery_alert(prev: &BatteryReading, cur: &BatteryReading) -> Option<&'static str> {
    if cur.status == ChargeStatus::Discharging && prev.percentage >= 20 && cur.percentage < 20 {
        return Some("low-battery");
    }
    if cur.status == ChargeStatus::Full && prev.status != ChargeStatus::Full {
        return Some("charged-full");
    }
    None
}

/// Watch-loop poll interval: stretch when discharging low (boondocking).
pub fn duty_poll_secs(battery: Option<&BatteryReading>) -> u64 {
    match battery {
        Some(b) if b.status == ChargeStatus::Discharging && b.percentage < 20 => 120,
        Some(b) if b.status == ChargeStatus::Discharging && b.percentage < 50 => 60,
        _ => 20,
    }
}

/// At critical battery, skip hourly log writes (probe reads still happen
/// so alerts keep working).
pub fn duty_skip_logs(battery: &BatteryReading) -> bool {
    battery.status == ChargeStatus::Discharging && battery.percentage < 20
}

pub fn parse_battery_levels(text: &str) -> Vec<u8> {
    let mut levels = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.split("level=").nth(1) {
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(n) = digits.parse::<u8>() {
                levels.push(n);
            }
        }
    }
    levels
}

pub fn render_battery_sparkline(levels: &[u8], width: u32, height: u32) -> String {
    if levels.len() < 2 {
        return String::new();
    }
    let recent = &levels[levels.len().saturating_sub(48)..];
    let mut points = String::new();
    for (i, level) in recent.iter().enumerate() {
        let x = i as f64 * width as f64 / (recent.len() - 1) as f64;
        let y = height as f64 - (*level as f64 / 100.0) * height as f64;
        points.push_str(&format!("{x:.0},{y:.0} "));
    }
    format!(
        "<svg viewBox=\"0 0 {width} {height}\" width=\"100%\" height=\"{height}\" role=\"img\" aria-label=\"battery trend\"><polyline fill=\"none\" stroke=\"#8ab4ff\" stroke-width=\"2\" points=\"{}\"/></svg>",
        points.trim_end()
    )
}

pub fn format_uptime(secs: u64) -> String {
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3_600;
    let minutes = (secs % 3_600) / 60;
    if days > 0 {
        format!("{days}d {hours}h {minutes}m")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else {
        format!("{minutes}m")
    }
}

/// Parses procps `uptime` output ("up 21:12,", "up 2 days, 3:04,",
/// "up 5 min,") into seconds. /proc/uptime is SELinux-denied on Android,
/// so the command is the reliable source.
pub fn parse_uptime_output(text: &str) -> u64 {
    let Some(after) = text.split(" up ").nth(1) else {
        return 0;
    };
    let mut parts = after.split(',');
    let first = parts.next().unwrap_or("").trim();
    let parse_hm = |s: &str| -> u64 {
        let mut it = s.split(':');
        let h: u64 = it.next().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        let m: u64 = it.next().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        h * 3_600 + m * 60
    };
    if first.contains("day") {
        let days: u64 = first
            .split_whitespace()
            .next()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let rest = parts.next().unwrap_or("").trim();
        days * 86_400 + parse_hm(rest)
    } else if first.contains(':') {
        parse_hm(first)
    } else if first.contains("min") {
        first
            .split_whitespace()
            .next()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
            * 60
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_line_alerts_duty() {
        let reading = BatteryReading {
            percentage: 82,
            status: ChargeStatus::Charging,
            health: BatteryHealth::Good,
        };
        assert_eq!(
            format_battery_line(&reading, "2026-12-11T14:00:00+0000"),
            "2026-12-11T14:00:00+0000 level=82% status=Charging health=Good"
        );
        let mk = |percentage, status| BatteryReading {
            percentage,
            status,
            health: BatteryHealth::Good,
        };
        assert_eq!(
            battery_alert(
                &mk(25, ChargeStatus::Discharging),
                &mk(19, ChargeStatus::Discharging)
            ),
            Some("low-battery")
        );
        assert_eq!(
            battery_alert(
                &mk(19, ChargeStatus::Discharging),
                &mk(10, ChargeStatus::Discharging)
            ),
            None
        );
        assert_eq!(
            battery_alert(
                &mk(99, ChargeStatus::Charging),
                &mk(100, ChargeStatus::Full)
            ),
            Some("charged-full")
        );
        let low = mk(10, ChargeStatus::Discharging);
        assert_eq!(duty_poll_secs(Some(&low)), 120);
        assert!(duty_skip_logs(&low));
        assert_eq!(duty_poll_secs(None), 20);
    }

    #[test]
    fn levels_sparkline_uptime() {
        assert_eq!(
            parse_battery_levels("x level=44% y\nlevel=88%"),
            vec![44, 88]
        );
        let svg = render_battery_sparkline(&[0, 50, 100], 100, 40);
        assert!(svg.contains("0,40 50,20 100,0"));
        assert_eq!(format_uptime(0), "0m");
        assert_eq!(format_uptime(3661), "1h 1m");
        assert_eq!(format_uptime(90_061), "1d 1h 1m");
        assert_eq!(
            parse_uptime_output(" 14:35:04 up 21:12,  load average: 9.89"),
            21 * 3600 + 12 * 60
        );
        assert_eq!(
            parse_uptime_output(" 09:00:00 up 2 days,  3:04,  load average: 1"),
            2 * 86_400 + 3 * 3600 + 4 * 60
        );
        assert_eq!(
            parse_uptime_output(" 09:00:00 up 5 min,  load average: 1"),
            300
        );
    }
}
