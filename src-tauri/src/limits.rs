use serde::{Deserialize, Serialize};

const DEMAND: f64 = 60.0;
const BACKGROUND: f64 = 300.0;
const PAUSE: f64 = 600.0;
const WEEK: f64 = 7.0 * 86_400.0;
const MIN_ELAPSED: f64 = 6.0 * 3600.0;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    pub utilization: Option<f64>,
    pub resets_at: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Usage {
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
    pub monthly: Option<Window>,
    /// The subscription as the limits answer names it.
    pub plan: Option<String>,
    pub fetched_at: Option<f64>,
    pub error: Option<String>,
    pub loading: bool,
}

/// When an account may be asked for its limits again.
#[derive(Default, Clone, Debug)]
pub struct Budget {
    last: Option<f64>,
    blocked_until: f64,
}

impl Budget {
    pub fn due(&self, now: f64) -> bool {
        self.allows(now, BACKGROUND)
    }

    pub fn on_demand(&self, now: f64) -> bool {
        self.allows(now, DEMAND)
    }

    fn allows(&self, now: f64, gap: f64) -> bool {
        now >= self.blocked_until && self.last.is_none_or(|l| now - l >= gap)
    }

    pub fn used(&mut self, now: f64) {
        self.last = Some(now);
    }

    pub fn too_many(&mut self, now: f64) {
        self.blocked_until = now + PAUSE;
    }
}

/// Seconds since 1970 of an ISO 8601 time.
pub fn unix_time(iso: &str) -> Option<f64> {
    let num = |range: std::ops::Range<usize>| iso.get(range)?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, min, s) = (num(11..13)?, num(14..16)?, num(17..19)?);
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let tail = &iso[19..];
    let offset = tail
        .find(['+', '-'])
        .and_then(|i| {
            let sign = if &tail[i..i + 1] == "+" { 1 } else { -1 };
            let hours: i64 = tail.get(i + 1..i + 3)?.parse().ok()?;
            let minutes: i64 = tail.get(i + 4..i + 6)?.parse().ok()?;
            Some(sign * (hours * 3600 + minutes * 60))
        })
        .unwrap_or(0);
    Some((days * 86_400 + h * 3600 + min * 60 + s - offset) as f64)
}

/// Until when an account is used up, if it is.
pub fn full_until(usage: &Usage, now: f64) -> Option<f64> {
    let window = [&usage.five_hour, &usage.seven_day, &usage.monthly]
        .into_iter()
        .flatten()
        .find(|w| w.utilization.unwrap_or(0.0) >= 100.0)?;
    let reset = window.resets_at.as_deref().and_then(unix_time);
    Some(reset.filter(|r| *r > now).unwrap_or(now + 1800.0))
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Forecast {
    pub level: &'static str,
    pub text: String,
    pub at: Option<f64>,
}

/// Whether the weekly limit of all accounts together lasts until a reset.
pub fn forecast<'a>(accounts: impl Iterator<Item = &'a Usage>, now: f64) -> Option<Forecast> {
    let mut remaining = 0.0;
    let mut rate = 0.0;
    let mut first_reset = f64::INFINITY;
    for usage in accounts {
        let Some(w) = &usage.seven_day else { continue };
        let (Some(used), Some(reset)) = (w.utilization, w.resets_at.as_deref()) else {
            continue;
        };
        let Some(reset) = unix_time(reset).filter(|r| *r > now) else {
            continue;
        };
        let elapsed = f64::max(MIN_ELAPSED, now - (reset - WEEK));
        remaining += f64::max(0.0, 100.0 - used);
        rate += used / elapsed;
        first_reset = first_reset.min(reset);
    }
    if first_reset == f64::INFINITY {
        return None;
    }
    let say = |level, text: &str, at| {
        Some(Forecast {
            level,
            text: text.into(),
            at,
        })
    };
    if remaining <= 0.0 {
        return say("red", "You have hit your limit", None);
    }
    let empty = if rate > 0.0 {
        now + remaining / rate
    } else {
        f64::INFINITY
    };
    if empty >= first_reset {
        return say(
            "green",
            "You will have room to spare until your reset",
            None,
        );
    }
    let level = if empty - now < 86_400.0 {
        "red"
    } else {
        "amber"
    };
    say(level, "You will hit your limit at", Some(empty))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn week(used: f64, resets_at: &str) -> Usage {
        Usage {
            seven_day: Some(Window {
                utilization: Some(used),
                resets_at: Some(resets_at.into()),
            }),
            ..Default::default()
        }
    }

    #[test]
    fn requests_stay_in_budget() {
        let mut b = Budget::default();
        assert!(b.due(0.0) && b.on_demand(0.0));
        b.used(1000.0);
        assert!(!b.on_demand(1059.0));
        assert!(b.on_demand(1060.0));
        assert!(!b.due(1299.0));
        assert!(b.due(1300.0));
        b.too_many(1300.0);
        assert!(!b.on_demand(1899.0));
        assert!(b.on_demand(1900.0));
    }

    #[test]
    fn times_are_read() {
        assert_eq!(unix_time("1970-01-01T00:00:00Z"), Some(0.0));
        assert_eq!(unix_time("2025-12-07T00:00:00Z"), Some(1_765_065_600.0));
        assert_eq!(
            unix_time("2025-12-07T02:00:00.123456+02:00"),
            Some(1_765_065_600.0)
        );
        assert_eq!(unix_time("soon"), None);
    }

    #[test]
    fn the_week_is_forecast_for_all_accounts_together() {
        let now = unix_time("2026-01-04T00:00:00Z").unwrap();
        let reset = "2026-01-08T00:00:00Z";
        let f = |list: &[Usage]| forecast(list.iter(), now);
        assert_eq!(f(&[]), None);
        assert_eq!(f(&[week(10.0, reset)]).unwrap().level, "green");
        assert_eq!(f(&[week(100.0, reset)]).unwrap().level, "red");
        let hit = f(&[week(80.0, reset)]).unwrap();
        assert_eq!((hit.level, hit.at.is_some()), ("red", true));
        assert_eq!(
            f(&[week(80.0, reset), week(0.0, reset)]).unwrap().level,
            "green"
        );
    }

    #[test]
    fn a_full_account_stays_out_until_its_reset() {
        let now = unix_time("2026-01-04T00:00:00Z").unwrap();
        let u = week(100.0, "2026-01-05T00:00:00Z");
        assert_eq!(full_until(&u, now), Some(now + 86_400.0));
        assert_eq!(full_until(&week(99.0, "2026-01-05T00:00:00Z"), now), None);
        assert_eq!(full_until(&week(100.0, "2026-01-03T00:00:00Z"), now), None);
    }
}
