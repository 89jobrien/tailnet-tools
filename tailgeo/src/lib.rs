//! Location domain logic shared by tailnet tools: fixes from GPX or
//! OwnTracks, trip odometry, geofence transitions, driving detection,
//! check-in rendering, and slippy-map tile math.

#[derive(Debug, Clone, PartialEq)]
pub struct LocationFix {
    pub lat: f64,
    pub lon: f64,
    pub time: String,
    pub tst_epoch: Option<u64>,
    pub speed_mps: Option<f64>,
    pub course_deg: Option<f64>,
}

pub fn haversine_mi(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let r = 3958.8;
    let dlat = (lat2 - lat1).to_radians();
    let dlon = (lon2 - lon1).to_radians();
    let a = (dlat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (dlon / 2.0).sin().powi(2);
    2.0 * r * a.sqrt().asin()
}

/// (miles driven today UTC, total miles) over timestamped fixes.
pub fn trip_miles(fixes: &[LocationFix], now_epoch: u64) -> (f64, f64) {
    let mut timed: Vec<(u64, &LocationFix)> = fixes
        .iter()
        .filter_map(|f| f.tst_epoch.map(|t| (t, f)))
        .collect();
    timed.sort_by_key(|(t, _)| *t);
    let today = now_epoch / 86_400;
    let mut today_mi = 0.0;
    let mut total_mi = 0.0;
    for pair in timed.windows(2) {
        let (t2, a) = pair[0];
        let (_, b) = pair[1];
        let _ = t2;
        let d = haversine_mi(a.lat, a.lon, b.lat, b.lon);
        total_mi += d;
        if pair[1].0 / 86_400 == today {
            today_mi += d;
        }
    }
    (today_mi, total_mi)
}

pub fn compass16(deg: f64) -> &'static str {
    let dirs = [
        "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW",
        "NW", "NNW",
    ];
    let idx = ((((deg % 360.0) + 360.0) % 360.0) / 22.5).round() as usize % 16;
    dirs[idx]
}

pub fn driving_label(fix: &LocationFix, age_secs: Option<u64>) -> Option<String> {
    let speed = fix.speed_mps?;
    let age = age_secs?;
    if age > 120 || speed < 3.0 {
        return None;
    }
    let mph = speed * 2.23694;
    match fix.course_deg {
        Some(c) => Some(format!("Driving {mph:.0} mph {}", compass16(c))),
        None => Some(format!("Driving {mph:.0} mph")),
    }
}

/// Stationary near-duplicates (within 100 ft) are not recorded: they add
/// GPS-jitter miles to the odometer and bloat the history file.
pub fn is_duplicate_fix(prev: &LocationFix, cur: &LocationFix) -> bool {
    haversine_mi(prev.lat, prev.lon, cur.lat, cur.lon) * 1609.344 < 30.48
}

pub fn valid_center(
    lat: Option<f64>,
    lon: Option<f64>,
    radius_m: Option<u64>,
) -> Option<(f64, f64, u64)> {
    match (lat, lon) {
        (Some(lat), Some(lon))
            if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) =>
        {
            Some((lat, lon, radius_m.unwrap_or(500)))
        }
        _ => None,
    }
}

pub fn geofence_transition(
    prev: &LocationFix,
    cur: &LocationFix,
    center_lat: f64,
    center_lon: f64,
    radius_m: u64,
) -> Option<&'static str> {
    let radius_mi = radius_m as f64 / 1609.344;
    let was_inside = haversine_mi(prev.lat, prev.lon, center_lat, center_lon) <= radius_mi;
    let is_inside = haversine_mi(cur.lat, cur.lon, center_lat, center_lon) <= radius_mi;
    match (was_inside, is_inside) {
        (false, true) => Some("geofence-arrived"),
        (true, false) => Some("geofence-left"),
        _ => None,
    }
}

/// Extracts the last track point from GPX text (GPS Logger output).
pub fn parse_last_gpx_point(text: &str) -> Option<LocationFix> {
    let start = text.rfind("<trkpt")?;
    let segment = &text[start..];
    let attr = |name: &str| -> Option<f64> {
        let pat = format!("{name}=\"");
        let i = segment.find(&pat)? + pat.len();
        let rest = &segment[i..];
        let end = rest.find('"')?;
        rest[..end].parse().ok()
    };
    let lat = attr("lat")?;
    let lon = attr("lon")?;
    let time = segment
        .split("<time>")
        .nth(1)
        .and_then(|s| s.split("</time>").next())
        .unwrap_or("")
        .to_string();
    Some(LocationFix {
        lat,
        lon,
        time,
        tst_epoch: None,
        speed_mps: None,
        course_deg: None,
    })
}

/// Parses an OwnTracks location payload (live posts carry numeric `tst`;
/// stored lines may carry it under `time` as a string).
pub fn parse_owntracks(text: &str) -> Option<LocationFix> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let lat = v["lat"].as_f64()?;
    let lon = v["lon"].as_f64()?;
    let tst = v["tst"].as_u64().or_else(|| {
        v["time"]
            .as_str()
            .and_then(|s| s.trim().parse::<u64>().ok())
    });
    Some(LocationFix {
        lat,
        lon,
        time: tst.map(|t| t.to_string()).unwrap_or_default(),
        tst_epoch: tst,
        speed_mps: v["vel"].as_f64(),
        course_deg: v["cog"].as_f64(),
    })
}

fn escape_json(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

pub fn render_location_json(fix: &LocationFix) -> String {
    format!(
        "{{\"lat\":{},\"lon\":{},\"time\":\"{}\"}}",
        fix.lat,
        fix.lon,
        escape_json(&fix.time)
    )
}

pub fn checkin_filename(timestamp: &str) -> String {
    let sanitized: String = timestamp
        .chars()
        .map(|c| if c == ':' || c == '/' { '-' } else { c })
        .collect();
    format!("{sanitized}.md")
}

pub fn render_checkin_md(timestamp: &str, text: &str, fix: Option<&LocationFix>) -> String {
    let loc = match fix {
        Some(f) => format!("Location: {}, {} ({})\n", f.lat, f.lon, f.time),
        None => "Location: unknown\n".to_string(),
    };
    format!("# Check-in {timestamp}\n\n{text}\n\n{loc}")
}

/// Slippy-map tile coordinates: (tile_x, tile_y, frac_x, frac_y @ 0..1).
pub fn map_tile(lat: f64, lon: f64, zoom: u32) -> (u32, u32, f64, f64) {
    let n = 2f64.powi(zoom as i32);
    let lat_rad = lat.to_radians();
    let x = n * (lon + 180.0) / 360.0;
    let y = n * (1.0 - ((lat_rad.tan() + 1.0 / lat_rad.cos()).ln() / std::f64::consts::PI)) / 2.0;
    let tx = (x.floor() as u32).min(n as u32 - 1);
    let ty = (y.floor() as u32).min(n as u32 - 1);
    (tx, ty, x - x.floor(), y - y.floor())
}

pub fn valid_tile(zoom: u32, x: u32, y: u32) -> bool {
    if zoom > 19 {
        return false;
    }
    let max = 1u32 << zoom;
    x < max && y < max
}

/// Renders a static 3×3 tile grid centered on the fix. `tile_template`
/// contains `{z}`, `{x}`, `{y}` placeholders (e.g. a local proxy path like
/// `/tile/{z}/{x}/{y}.png` or a direct provider URL template).
pub fn render_map_html(fix: &LocationFix, tile_template: &str, attribution_html: &str) -> String {
    const ZOOM: u32 = 15;
    let (tx, ty, fx, fy) = map_tile(fix.lat, fix.lon, ZOOM);
    let px = fx * 256.0;
    let py = fy * 256.0;
    let mut tiles = String::new();
    for dy in -1i32..=1 {
        for dx in -1i32..=1 {
            let left = 192.0 - px + dx as f64 * 256.0;
            let top = 192.0 - py + dy as f64 * 256.0;
            let tile_x = (tx as i32 + dx).max(0);
            let tile_y = (ty as i32 + dy).max(0);
            let src = tile_template
                .replace("{z}", &ZOOM.to_string())
                .replace("{x}", &tile_x.to_string())
                .replace("{y}", &tile_y.to_string());
            tiles.push_str(&format!(
                "<img alt=\"\" loading=\"lazy\" style=\"left:{left:.0}px;top:{top:.0}px\" src=\"{src}\">"
            ));
        }
    }
    format!(
        "<div class=\"map\">{tiles}<div class=\"marker\"></div></div><p><small>{attribution_html}</small></p>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fix_at(lat: f64, lon: f64, tst: u64, vel: Option<f64>, cog: Option<f64>) -> LocationFix {
        LocationFix {
            lat,
            lon,
            time: String::new(),
            tst_epoch: Some(tst),
            speed_mps: vel,
            course_deg: cog,
        }
    }

    #[test]
    fn trip_driving_and_checkin() {
        let fixes = vec![
            fix_at(0.0, 0.0, 0, None, None),
            fix_at(0.0, 1.0, 100, None, None),
        ];
        let (today, total) = trip_miles(&fixes, 200);
        assert!((today - 69.09).abs() < 0.1);
        assert!((total - 69.09).abs() < 0.1);
        assert_eq!(
            driving_label(&fix_at(0.0, 0.0, 0, Some(27.0), Some(90.0)), Some(30)).as_deref(),
            Some("Driving 60 mph E")
        );
        assert_eq!(
            driving_label(&fix_at(0.0, 0.0, 0, Some(27.0), Some(90.0)), Some(300)),
            None
        );
        assert!(checkin_filename("2026-12-12T02:00:00-0500")
            .chars()
            .all(|c| c != ':'));
        let md = render_checkin_md("ts", "hello stop", Some(&fix_at(1.5, 2.5, 0, None, None)));
        assert!(md.contains("Location: 1.5, 2.5"));
        assert!(is_duplicate_fix(
            &fix_at(0.0, 0.0, 0, None, None),
            &fix_at(0.0, 0.00001, 0, None, None)
        ));
        assert!(!is_duplicate_fix(
            &fix_at(0.0, 0.0, 0, None, None),
            &fix_at(0.0, 0.001, 0, None, None)
        ));
    }

    #[test]
    fn gpx_and_owntracks_parsing() {
        let gpx = "<gpx><trk><trkseg>\
            <trkpt lat=\"1.5\" lon=\"2.5\"><time>2026-01-01T00:00:00Z</time></trkpt>\
            <trkpt lat=\"51.5074\" lon=\"-0.1278\"><time>2026-12-12T00:00:00Z</time></trkpt>\
            </trkseg></trk></gpx>";
        let fix = parse_last_gpx_point(gpx).unwrap();
        assert_eq!(fix.lat, 51.5074);
        assert_eq!(fix.lon, -0.1278);
        assert_eq!(fix.time, "2026-12-12T00:00:00Z");
        assert!(render_location_json(&fix).contains("\"lat\":51.5074"));
        assert!(parse_last_gpx_point("<gpx></gpx>").is_none());
        let own = parse_owntracks(
            "{\"lat\":34.5,\"lon\":-79.3,\"tst\":1797000000,\"vel\":27,\"cog\":90,\"_type\":\"location\"}",
        )
        .unwrap();
        assert_eq!(own.tst_epoch, Some(1797000000));
        assert_eq!(own.speed_mps, Some(27.0));
        assert_eq!(own.course_deg, Some(90.0));
        let stored = parse_owntracks("{\"lat\":1.5,\"lon\":2.5,\"time\":\"1797000000\"}").unwrap();
        assert_eq!(stored.tst_epoch, Some(1797000000));
    }

    #[test]
    fn geofence_and_map_tiles() {
        let at = |lat, lon| fix_at(lat, lon, 0, None, None);
        assert_eq!(
            geofence_transition(&at(35.0, -79.3), &at(34.49, -79.31), 34.49, -79.31, 1000),
            Some("geofence-arrived")
        );
        assert_eq!(
            geofence_transition(&at(34.49, -79.31), &at(35.0, -79.3), 34.49, -79.31, 1000),
            Some("geofence-left")
        );
        assert_eq!(
            valid_center(Some(34.5), Some(-79.3), None),
            Some((34.5, -79.3, 500))
        );
        assert_eq!(valid_center(Some(999.0), Some(0.0), None), None);
        assert_eq!(map_tile(0.0, 0.0, 14), (8192, 8192, 0.0, 0.0));
        assert!(valid_tile(15, 9165, 13033));
        assert!(!valid_tile(15, 32768, 0));
        assert!(!valid_tile(20, 0, 0));
        let html = render_map_html(&at(34.4995, -79.3095), "/tile/{z}/{x}/{y}.png", "attr");
        assert!(html.contains("/tile/15/"));
        assert!(html.contains("class=\"marker\""));
        assert!(html.contains("attr"));
    }
}
