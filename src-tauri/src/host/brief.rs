//! The limits of all accounts in the fewest words, for agents' context and for being read aloud.

use super::Core;

struct Row {
    name: String,
    main: bool,
    five: Option<(f64, Option<u64>)>,
    week: Option<(f64, Option<u64>)>,
    empties_in: Option<u64>,
}

fn short(secs: u64) -> String {
    match secs {
        s if s >= 86_400 && s % 86_400 < 3600 => format!("{}d", s / 86_400),
        s if s >= 86_400 => format!("{}d{}h", s / 86_400, s % 86_400 / 3600),
        s if s >= 3600 => format!("{}h{:02}m", s / 3600, s % 3600 / 60),
        s => format!("{}m", s.div_ceil(60).max(1)),
    }
}

fn plural(n: u64, unit: &str) -> String {
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

pub(super) fn say(secs: u64) -> String {
    let parts = |big: u64, big_unit: &str, small: u64, small_unit: &str| match small {
        0 => plural(big, big_unit),
        _ => format!("{} {}", plural(big, big_unit), plural(small, small_unit)),
    };
    match secs {
        s if s >= 86_400 => parts(s / 86_400, "day", s % 86_400 / 3600, "hour"),
        s if s >= 3600 => parts(s / 3600, "hour", s % 3600 / 60, "minute"),
        s => plural(s.div_ceil(60).max(1), "minute"),
    }
}

fn bucket(used: f64) -> u8 {
    match used {
        u if u >= 100.0 => 4,
        u if u >= 90.0 => 3,
        u if u >= 75.0 => 2,
        u if u >= 50.0 => 1,
        _ => 0,
    }
}

impl Core {
    fn limit_rows(&self, now: f64) -> Vec<Row> {
        self.visible_accounts()
            .filter_map(|a| {
                let usage = self.usage.by_account.get(&a.id)?;
                let current = usage.as_of(now);
                let window = |w: &Option<crate::limits::Window>| {
                    let w = w.as_ref()?;
                    Some((w.utilization?, w.resets_in(now)))
                };
                let (five, week) = (window(&current.five_hour), window(&current.seven_day));
                five.or(week)?;
                let empties_in = crate::limits::forecast(std::iter::once(usage), now)
                    .filter(|f| f.level != "green")
                    .and_then(|f| f.at)
                    .map(|at| (at - now).max(0.0) as u64);
                Some(Row {
                    name: self.settings.name_of(&a.id),
                    main: a.id == self.settings.main_account,
                    five,
                    week,
                    empties_in,
                })
            })
            .collect()
    }

    /// One line for an agent's context and a key that changes when the line is worth repeating.
    pub(super) fn limits_brief(&self, now: f64) -> (String, String) {
        let rows = self.limit_rows(now);
        let window = |label: &str, w: Option<(f64, Option<u64>)>| {
            w.map(|(used, reset)| match (used >= 100.0, reset) {
                (true, Some(r)) => format!("{label} FULL {}", short(r)),
                (_, Some(r)) => format!("{label} {used:.0}% {}", short(r)),
                (_, None) => format!("{label} {used:.0}%"),
            })
        };
        let line = rows
            .iter()
            .map(|r| {
                let mut parts = vec![
                    window("5h", r.five),
                    window("wk", r.week),
                    r.empties_in.map(|s| format!("wk empty in {}", short(s))),
                ];
                parts.retain(Option::is_some);
                let parts: Vec<String> = parts.into_iter().flatten().collect();
                format!(
                    "{}{} {}",
                    r.name,
                    if r.main { "*" } else { "" },
                    parts.join(", ")
                )
            })
            .collect::<Vec<_>>()
            .join(" | ");
        let key = rows
            .iter()
            .map(|r| {
                let b = |w: Option<(f64, Option<u64>)>| w.map_or(9, |(u, _)| bucket(u));
                format!(
                    "{}{}{}{}",
                    r.name,
                    b(r.five),
                    b(r.week),
                    u8::from(r.empties_in.is_some())
                )
            })
            .collect::<Vec<_>>()
            .join(";");
        if line.is_empty() {
            return (String::new(), key);
        }
        let reserve = self.settings.reserve;
        let star = if rows.iter().any(|r| r.main) {
            format!("; * = main, {reserve}% reserve")
        } else {
            String::new()
        };
        (
            format!("Usage limits (percent used, time until reset{star}): {line}"),
            key,
        )
    }

    /// The same, in sentences that read well aloud.
    pub(super) fn limits_say(&self, now: f64) -> String {
        let sentence = |label: &str, w: Option<(f64, Option<u64>)>| {
            w.map(|(used, reset)| {
                let when = reset.map_or(String::new(), |r| format!(", resets in {}", say(r)));
                if used >= 100.0 {
                    format!("{label} limit reached{when}")
                } else {
                    format!("{label} {used:.0} percent used{when}")
                }
            })
        };
        let lines: Vec<String> = self
            .limit_rows(now)
            .iter()
            .map(|r| {
                let mut parts: Vec<String> =
                    [sentence("5-hour", r.five), sentence("weekly", r.week)]
                        .into_iter()
                        .flatten()
                        .collect();
                match r.empties_in {
                    Some(s) => parts.push(format!("at this pace the week runs out in {}", say(s))),
                    None if r.week.is_some() => parts.push("the week lasts at this pace".into()),
                    None => {}
                }
                format!(
                    "{}{}: {}.",
                    r.name,
                    if r.main { " (main account)" } else { "" },
                    parts.join("; ")
                )
            })
            .collect();
        if lines.is_empty() {
            "No limits are known yet.".into()
        } else {
            lines.join("\n")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_are_short_and_readable() {
        assert_eq!(short(59), "1m");
        assert_eq!(short(2400), "40m");
        assert_eq!(short(6000), "1h40m");
        assert_eq!(short(90_000), "1d1h");
        assert_eq!(say(6000), "1 hour 40 minutes");
        assert_eq!(say(3600), "1 hour");
        assert_eq!(say(172_800), "2 days");
    }

    #[test]
    fn buckets_change_at_the_thresholds() {
        assert_eq!([10.0, 50.0, 75.0, 90.0, 100.0].map(bucket), [0, 1, 2, 3, 4]);
    }
}
