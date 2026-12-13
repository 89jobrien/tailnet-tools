# tailnet-tools

Reusable Rust crates extracted from [phonekit](https://github.com/89jobrien/phonekit)
for tools that live on a tailnet — phones, Macs, and whatever comes next.

| Crate           | What it provides                                                                                                                                                         |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `tailgeo`       | Location fixes, GPX + OwnTracks parsing, trip odometer, geofence transitions, driving detection, 100 ft dedupe, check-in rendering, slippy-tile math and static map HTML |
| `device-status` | Battery readings, log-line formatting, threshold alerts, low-battery duty cycling, battery-log parsing, SVG sparkline, uptime parsing/formatting                         |
| `tailconfig`    | Minimal `key=value` config parsing/lookup and URL form decoding for hand-rolled HTTP servers                                                                             |

## Examples

```rust
use tailgeo::{haversine_mi, trip_miles, parse_owntracks};

let fix = parse_owntracks(r#"{"lat":34.5,"lon":-79.3,"tst":1797000000,"vel":27,"cog":90}"#)?;
let (today_mi, total_mi) = trip_miles(&[fix], 1797000100);
```

```rust
use device_status::{parse_battery_levels, render_battery_sparkline};

let levels = parse_battery_levels(&log_text);
let svg = render_battery_sparkline(&levels, 640, 80);
```

```rust
use tailconfig::{parse_kv, get};

let pairs = parse_kv("device_name=My Phone\nwatch_quiet_secs=60\n");
assert_eq!(get(&pairs, "device_name"), Some("My Phone"));
```

## Status

Extracted from phonekit's domain layer with its tests; phonekit integration
(refactoring it onto these crates) is the follow-up. All crates are pure
logic (no I/O), designed for unit testing with fakes at the edges.

## License

Dual-licensed under MIT or Apache-2.0. See `LICENSE-MIT` and `LICENSE-APACHE`.
