use serde::{Deserialize, Serialize};

const DEMAND: f64 = 60.0;
/// How much rarer an account is asked at most after "too many requests".
const SLOWEST: f64 = 8.0;
/// Seconds until a server that was not reached is tried again; doubles up to `LATEST`.
const SOON: f64 = 10.0;
const LATEST: f64 = 120.0;
/// Seconds until an expired login is looked at again, which needs no request.
const RELOGIN: f64 = 30.0;
/// How far apart two reports of the same reset may be, in seconds.
const SAME_RESET: f64 = 60.0;
/// Percent by which reports of the same use differ through rounding.
const ROUNDING: f64 = 1.0;
const WEEK: f64 = 7.0 * 86_400.0;
const MIN_ELAPSED: f64 = 6.0 * 3600.0;
/// Percent a weekly limit falls at least when it begins anew; less is rounding.
const FELL: f64 = 2.0;
/// Milliseconds by which another computer's values must be newer to replace the ones here: more
/// than a message takes, so the same values never come back as newer ones.
const NEWER: f64 = 2000.0;

/// Seconds between two requests in the background for one account: Codex itself asks once a minute,
/// Anthropic turns down who asks that often for long, and each look at Antigravity starts its CLI.
pub fn interval(kind: &str) -> f64 {
    static EVERY: std::sync::LazyLock<Option<f64>> = std::sync::LazyLock::new(|| {
        std::env::var("SHELLRUNNER_LIMITS_EVERY")
            .ok()
            .filter(|_| cfg!(debug_assertions))
            .and_then(|v| v.parse().ok())
    });
    match kind {
        "antigravity" => crate::antigravity::LIMITS_EVERY,
        "codex" => EVERY.unwrap_or(60.0),
        _ => EVERY.unwrap_or(120.0),
    }
}

/// Why the limits of an account could not be fetched. Only the log names it.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// The login has to be renewed; `asked` if the server said so.
    Expired {
        asked: bool,
    },
    /// With the seconds to wait, if the answer named them.
    TooMany(Option<f64>),
    Unreachable,
    Other(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Failure::Expired { .. } => write!(f, "the login has expired"),
            Failure::TooMany(_) => write!(f, "too many requests"),
            Failure::Unreachable => write!(f, "the server was not reached"),
            Failure::Other(what) => write!(f, "{what}"),
        }
    }
}

impl From<&str> for Failure {
    fn from(what: &str) -> Failure {
        Failure::Other(what.into())
    }
}

/// What the answer of a limit server means if it is not the limits.
pub fn refused(answer: &reqwest::Response) -> Option<Failure> {
    match answer.status().as_u16() {
        200 => None,
        401 | 403 => Some(Failure::Expired { asked: true }),
        429 => {
            let wait = answer.headers().get("retry-after");
            let wait = wait.and_then(|v| v.to_str().ok()?.trim().parse().ok());
            Some(Failure::TooMany(wait))
        }
        status => Some(Failure::Other(format!("the server answered {status}"))),
    }
}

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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_changed_at: Option<f64>,
    pub fetched_at: Option<f64>,
    /// When the weekly limit began anew in the middle of its week, in milliseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub week_began: Option<f64>,
    /// The login has to be renewed before the limits can be fetched here again.
    pub expired: bool,
    pub loading: bool,
    /// The login the values were fetched with, if that is certain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub from_other: bool,
}

/// The limits of one login as the computers of a group give them to each other.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Reading {
    pub account: String,
    pub fetched_at: f64,
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
    pub monthly: Option<Window>,
    pub plan: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_changed_at: Option<f64>,
}

impl Window {
    fn reset(&self) -> Option<f64> {
        self.resets_at.as_deref().and_then(unix_time)
    }

    /// Seconds until the window resets, if it does and has not yet.
    pub fn resets_in(&self, now: f64) -> Option<u64> {
        self.reset().map(|at| (at - now).max(0.0) as u64)
    }
}

/// A new value, kept from falling by less than a point within its window: the servers of a
/// provider are not equally far, and the percentage would jump to and fro.
pub fn steady(known: &Option<Window>, new: Option<Window>) -> Option<Window> {
    let mut new = new?;
    if let Some(known) = known {
        let resets = known.reset().zip(new.reset());
        let same = resets.is_some_and(|(a, b)| (a - b).abs() <= SAME_RESET);
        let fell = known.utilization.zip(new.utilization);
        if same && fell.is_some_and(|(had, has)| had > has && had - has <= ROUNDING) {
            new.utilization = known.utilization;
        }
    }
    Some(new)
}

impl Usage {
    fn windows(&self) -> impl Iterator<Item = &Window> {
        [&self.five_hour, &self.seven_day, &self.monthly]
            .into_iter()
            .flatten()
    }

    /// The limits at a moment: a window whose reset has passed is unused, its next reset unknown.
    pub fn as_of(&self, now: f64) -> Usage {
        let mut usage = self.clone();
        usage.owner = None;
        usage.from_other = false;
        usage.plan_changed_at = None;
        usage.week_began = None;
        for window in [
            &mut usage.five_hour,
            &mut usage.seven_day,
            &mut usage.monthly,
        ]
        .into_iter()
        .flatten()
        {
            if window.reset().is_some_and(|reset| reset <= now) {
                window.utilization = window.utilization.map(|_| 0.0);
                window.resets_at = None;
            }
        }
        usage
    }

    /// The values for the other computers, if they were fetched with this login.
    pub fn reading(&self, owner: &str) -> Option<Reading> {
        if self.owner.as_deref() != Some(owner) {
            return None;
        }
        Some(Reading {
            account: owner.into(),
            fetched_at: self.fetched_at?,
            five_hour: self.five_hour.clone(),
            seven_day: self.seven_day.clone(),
            monthly: self.monthly.clone(),
            plan: self.plan.clone(),
            plan_changed_at: self.plan_changed_at,
        })
    }

    /// Takes the values of another computer, fetched at `at` by this computer's clock, if they
    /// are newer.
    pub fn take(&mut self, reading: &Reading, at: f64) -> bool {
        let same = self.owner.as_ref().is_none_or(|o| *o == reading.account);
        if same && self.fetched_at.is_some_and(|have| at <= have + NEWER) {
            return false;
        }
        if !same || reading.five_hour.is_some() {
            self.five_hour = reading.five_hour.clone();
        }
        if !same {
            (self.seven_day, self.week_began) = (None, None);
        }
        if reading.seven_day.is_some() {
            self.set_week(reading.seven_day.clone());
        }
        if !same || reading.monthly.is_some() {
            self.monthly = reading.monthly.clone();
        }
        let changed_at = reading
            .plan_changed_at
            .filter(|changed| *changed <= reading.fetched_at)
            .map(|changed| at - (reading.fetched_at - changed));
        self.set_plan(reading.plan.clone(), at, changed_at);
        self.fetched_at = Some(at);
        self.owner = Some(reading.account.clone());
        self.from_other = true;
        true
    }

    /// Whether values are from before the known ones, however late they arrive: a session repeats
    /// what its own last answer said, and within a window the use only grows.
    pub fn is_ahead_of(&self, windows: &[Option<Window>; 2]) -> bool {
        let of = |w: &Option<Window>| w.as_ref().and_then(|w| Some((w.utilization?, w.reset()?)));
        [&self.five_hour, &self.seven_day]
            .into_iter()
            .zip(windows)
            .filter_map(|(known, new)| Some((of(known)?, of(new)?)))
            .any(|((known, reset), (new, next))| {
                let later = reset - next;
                later > SAME_RESET || later >= -SAME_RESET && known - new > ROUNDING
            })
    }

    /// Takes new values of the weekly limit, before `fetched_at` is set to their time. If much
    /// less is used though the next reset is the same, the limit began anew since the last ones.
    pub fn set_week(&mut self, week: Option<Window>) {
        let of = |w: &Option<Window>| w.as_ref().and_then(|w| Some((w.utilization?, w.reset()?)));
        if let (Some((had, reset)), Some((used, next))) = (of(&self.seven_day), of(&week)) {
            let same_week = (reset - next).abs() < 3600.0;
            if same_week && had - used > FELL && used < had / 2.0 {
                self.week_began = self.fetched_at;
            }
        }
        self.seven_day = week;
    }

    pub fn set_plan(&mut self, plan: Option<String>, at: f64, changed_at: Option<f64>) {
        let Some(plan) = plan else { return };
        let since = match &self.plan {
            Some(before) if *before == plan => self.plan_changed_at,
            Some(_) => Some(changed_at.unwrap_or(at)),
            None => None,
        };
        self.plan_changed_at = since.into_iter().chain(changed_at).reduce(f64::max);
        self.plan = Some(plan);
    }

    /// Whether a window reset after `from` and by `to`.
    pub fn reset_between(&self, from: f64, to: f64) -> bool {
        self.windows()
            .filter_map(Window::reset)
            .any(|reset| reset > from && reset <= to)
    }
}

/// When an account may be asked for its limits again.
#[derive(Clone, Debug)]
pub struct Budget {
    last: Option<f64>,
    /// When a computer of the group last fetched the limits of the same login.
    shared: Option<f64>,
    blocked_until: f64,
    /// By how much the gaps are longer since the server had too many requests.
    slower: f64,
    /// When to try again after a request that did not count, and how long that waited.
    again: Option<(f64, f64)>,
}

impl Default for Budget {
    fn default() -> Budget {
        Budget {
            last: None,
            shared: None,
            blocked_until: 0.0,
            slower: 1.0,
            again: None,
        }
    }
}

impl Budget {
    pub fn due_after(&self, now: f64, gap: f64) -> bool {
        self.allows(now, gap) && self.shared_before(now, gap)
    }

    /// After a turn: as on demand, but another computer's request counts too.
    pub fn after_turn(&self, now: f64) -> bool {
        self.due_after(now, DEMAND)
    }

    pub fn on_demand(&self, now: f64) -> bool {
        self.allows(now, DEMAND)
    }

    fn allows(&self, now: f64, gap: f64) -> bool {
        let waited = match self.again {
            Some((at, _)) if self.last.is_none_or(|l| l < at) => now >= at,
            _ => self.last.is_none_or(|l| now - l >= gap * self.slower),
        };
        now >= self.blocked_until && waited
    }

    fn shared_before(&self, now: f64, gap: f64) -> bool {
        self.shared.is_none_or(|at| now - at >= gap)
    }

    pub fn shared(&mut self, at: f64) {
        self.shared = Some(self.shared.map_or(at, |have| have.max(at)));
    }

    pub fn used_since(&self, since: f64) -> bool {
        self.last.is_some_and(|last| last >= since)
    }

    pub fn requested_at(&self, at: f64) -> bool {
        self.last == Some(at)
    }

    pub fn used(&mut self, now: f64) {
        self.last = Some(now);
    }

    /// Lets the next request go out at once.
    pub fn at_once(&mut self) {
        (self.last, self.again) = (None, None);
    }

    /// Learns from how a request went. The gaps double when the server had too many and shrink
    /// slowly again, so that they settle where it takes them.
    pub fn learn(&mut self, now: f64, gap: f64, failure: Option<&Failure>) {
        let waited = self.again.take().map(|(_, waited)| waited);
        match failure {
            None => self.slower = (self.slower * 0.9).max(1.0),
            Some(Failure::TooMany(wait)) => {
                self.slower = (self.slower * 2.0).min(SLOWEST);
                let most = gap * SLOWEST;
                let wait = wait.unwrap_or(0.0).clamp(0.0, most);
                self.blocked_until = now + wait.max(gap * self.slower);
            }
            Some(Failure::Unreachable) => {
                let wait = waited.map_or(SOON, |w| w * 2.0).min(gap.min(LATEST));
                self.again = Some((now + wait, wait));
            }
            Some(Failure::Expired { asked: false }) => {
                let wait = RELOGIN.min(gap);
                self.again = Some((now + wait, 0.5 * SOON));
            }
            Some(_) => {}
        }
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
    let usage = usage.as_of(now);
    usage
        .windows()
        .filter(|w| w.utilization.unwrap_or(0.0) >= 100.0)
        .map(|w| w.reset().unwrap_or(now + 1800.0))
        .reduce(f64::max)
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
        let Some(reset) = unix_time(reset) else {
            continue;
        };
        if reset <= now {
            remaining += 100.0;
            continue;
        }
        let began = usage.week_began.map_or(0.0, |ms| ms / 1000.0);
        let elapsed = f64::max(MIN_ELAPSED, now - f64::max(reset - WEEK, began));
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
    fn a_value_does_not_jump_to_and_fro() {
        let of = |used: f64, reset: &str| {
            Some(Window {
                utilization: Some(used),
                resets_at: Some(reset.into()),
            })
        };
        let (reset, next) = ("2026-01-08T00:00:00Z", "2026-01-15T00:00:00Z");
        let known = of(10.4, reset);
        for (new, shown) in [
            (of(9.5, reset), 10.4),
            (of(10.9, reset), 10.9),
            (of(5.0, reset), 5.0),
            (of(10.0, next), 10.0),
        ] {
            assert_eq!(steady(&known, new).unwrap().utilization, Some(shown));
        }
        assert!(steady(&known, None).is_none() && steady(&None, known).is_some());
    }

    #[test]
    fn requests_stay_in_budget() {
        let mut b = Budget::default();
        assert!(b.due_after(0.0, 120.0) && b.on_demand(0.0));
        b.used(1000.0);
        assert!(!b.on_demand(1059.0) && b.on_demand(1060.0));
        assert!(!b.due_after(1119.0, 120.0) && b.due_after(1120.0, 120.0));
        assert!(!b.due_after(2799.0, 1800.0) && b.due_after(2800.0, 1800.0));
    }

    #[test]
    fn too_many_requests_make_them_rarer_until_they_are_taken_again() {
        let mut b = Budget::default();
        let full = |b: &mut Budget, now: f64, wait: Option<f64>| {
            b.used(now);
            b.learn(now, 120.0, Some(&Failure::TooMany(wait)));
        };
        full(&mut b, 0.0, Some(0.0));
        assert!(!b.on_demand(239.0) && b.on_demand(240.0));
        full(&mut b, 240.0, Some(600.0));
        assert!(
            !b.on_demand(839.0) && b.on_demand(840.0),
            "as long as asked"
        );
        for now in [1000.0, 2000.0, 3000.0] {
            full(&mut b, now, Some(1e9));
        }
        assert!(
            !b.on_demand(3959.0) && b.on_demand(3960.0),
            "never for good"
        );
        let gap_after = |b: &mut Budget, taken: usize| {
            for _ in 0..taken {
                b.used(9000.0);
                b.learn(9000.0, 120.0, None);
            }
            (1..).find(|s| b.due_after(9000.0 + f64::from(*s), 120.0))
        };
        assert_eq!(gap_after(&mut b, 1), Some(864));
        assert_eq!(gap_after(&mut b, 30), Some(120));
    }

    #[test]
    fn a_server_that_was_not_reached_is_tried_again_soon_and_then_less_often() {
        let mut b = Budget::default();
        let mut now = 1000.0;
        for wait in [10.0, 20.0, 40.0, 80.0, 120.0, 120.0] {
            b.used(now);
            b.learn(now, 1800.0, Some(&Failure::Unreachable));
            assert!(!b.due_after(now + wait - 1.0, 1800.0));
            assert!(b.due_after(now + wait, 1800.0), "after {wait}");
            now += wait;
        }
        b.used(now);
        b.learn(now, 1800.0, None);
        assert!(!b.due_after(now + 1799.0, 1800.0), "reached again");
    }

    #[test]
    fn a_retry_goes_out_once_while_its_answer_is_awaited() {
        let mut b = Budget::default();
        b.used(1000.0);
        b.learn(1000.0, 120.0, Some(&Failure::Unreachable));
        b.used(1010.0);
        assert!(!b.due_after(1015.0, 120.0));
        b.learn(1025.0, 120.0, Some(&Failure::Unreachable));
        assert!(!b.due_after(1044.0, 120.0) && b.due_after(1045.0, 120.0));
    }

    #[test]
    fn an_expired_login_is_looked_at_soon_unless_the_server_refused_it() {
        for (asked, wait) in [(false, 30.0), (true, 120.0)] {
            let mut b = Budget::default();
            b.used(1000.0);
            b.learn(1000.0, 120.0, Some(&Failure::Expired { asked }));
            assert!(!b.due_after(999.0 + wait, 120.0) && b.due_after(1000.0 + wait, 120.0));
        }
    }

    #[test]
    fn what_an_older_answer_said_is_recognized() {
        let window = |used: f64, reset: &str| week(used, reset).seven_day;
        let (now, later) = ("2026-01-04T05:00:00Z", "2026-01-04T10:00:00Z");
        let known = Usage {
            five_hour: window(40.0, now),
            ..week(20.0, "2026-01-08T00:00:00Z")
        };
        let ahead = |five, week| known.is_ahead_of(&[five, week]);
        assert!(!ahead(window(40.0, now), None), "the same");
        assert!(
            !ahead(window(39.4, "2026-01-04T04:59:59Z"), None),
            "rounded"
        );
        assert!(
            ahead(window(38.0, now), None),
            "used less in the same window"
        );
        assert!(!ahead(window(1.0, later), None), "a new window");
        assert!(
            ahead(None, window(90.0, "2026-01-01T00:00:00Z")),
            "the week before"
        );
        assert!(!Usage::default().is_ahead_of(&[window(1.0, now), None]));
    }

    #[test]
    fn a_request_of_another_computer_counts_in_the_same_interval() {
        let mut b = Budget::default();
        b.shared(1000.0);
        b.shared(900.0);
        assert!(!b.due_after(1119.0, 120.0) && b.due_after(1120.0, 120.0));
        assert!(!b.after_turn(1059.0) && b.after_turn(1060.0));
        assert!(b.on_demand(1001.0), "a click fetches at once");
    }

    #[test]
    fn only_newer_values_of_the_same_login_are_taken() {
        let reading = |account: &str, used: f64| Reading {
            account: account.into(),
            seven_day: week(used, "2026-01-08T00:00:00Z").seven_day,
            ..Default::default()
        };
        let mut u = Usage {
            fetched_at: Some(100_000.0),
            owner: Some("a".into()),
            expired: true,
            ..week(10.0, "2026-01-08T00:00:00Z")
        };
        let used = |u: &Usage| u.seven_day.as_ref().unwrap().utilization;
        assert!(!u.take(&reading("a", 5.0), 50_000.0), "older");
        assert!(
            !u.take(&reading("a", 5.0), 100_100.0),
            "the same, sent back"
        );
        assert_eq!(used(&u), Some(10.0));
        assert!(u.take(&reading("a", 20.0), 160_000.0));
        assert_eq!(used(&u), Some(20.0));
        assert_eq!(u.fetched_at, Some(160_000.0));
        assert!(u.expired, "the login here is no better for it");
        let stored = serde_json::to_string(&u).unwrap();
        assert!(serde_json::from_str::<Usage>(&stored).unwrap().from_other);
        assert!(!u.as_of(0.0).from_other, "never shown");
        assert!(u.reading("a").is_some());
        assert!(u.reading("b").is_none(), "values of another login");
        assert!(u.as_of(0.0).owner.is_none(), "never shown");
        let unknown = Usage {
            owner: None,
            ..u.clone()
        };
        assert!(unknown.reading("a").is_none());
    }

    #[test]
    fn a_week_that_began_anew_in_its_middle_is_forecast_from_there() {
        let reset = "2026-01-08T00:00:00Z";
        let at = |iso: &str| unix_time(iso).unwrap() * 1000.0;
        let mut u = Usage {
            fetched_at: Some(at("2026-01-05T00:00:00Z")),
            ..week(80.0, reset)
        };
        u.set_week(week(79.0, reset).seven_day);
        assert_eq!(u.week_began, None, "rounding");
        u.set_week(week(1.0, "2026-01-08T00:00:01Z").seven_day);
        assert_eq!(u.week_began, u.fetched_at);
        u.fetched_at = Some(at("2026-01-06T00:00:00Z"));
        u.set_week(week(50.0, reset).seven_day);
        let now = unix_time("2026-01-06T00:00:00Z").unwrap();
        let said = |u: &Usage| forecast([u].into_iter(), now).unwrap();
        assert_eq!(said(&u).at, Some(now + 86_400.0), "half of it in one day");
        assert_eq!(said(&week(50.0, reset)).level, "green");
        assert_eq!(u.as_of(now).week_began, None, "never shown");
        u.set_week(week(3.0, "2026-01-15T00:00:00Z").seven_day);
        let next = unix_time("2026-01-10T00:00:00Z").unwrap();
        assert_eq!(
            forecast([&u].into_iter(), next),
            forecast([&week(3.0, "2026-01-15T00:00:00Z")].into_iter(), next),
            "the next week counts from its start"
        );
    }

    #[test]
    fn an_account_is_full_until_its_last_full_limit_resets() {
        let now = unix_time("2026-01-04T00:00:00Z").unwrap();
        let mut u = week(100.0, "2026-01-08T00:00:00Z");
        u.five_hour = week(100.0, "2026-01-04T03:00:00Z").seven_day;
        assert_eq!(full_until(&u, now), unix_time("2026-01-08T00:00:00Z"));
        u.seven_day = week(20.0, "2026-01-08T00:00:00Z").seven_day;
        assert_eq!(full_until(&u, now), unix_time("2026-01-04T03:00:00Z"));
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
    fn a_window_that_has_reset_is_unused() {
        let now = unix_time("2026-01-04T00:00:00Z").unwrap();
        let past = week(100.0, "2026-01-03T00:00:00Z");
        let seen = past.as_of(now).seven_day.unwrap();
        assert_eq!((seen.utilization, seen.resets_at), (Some(0.0), None));
        let running = week(100.0, "2026-01-05T00:00:00Z");
        assert_eq!(running.as_of(now).seven_day, running.seven_day);
        assert!(past.reset_between(now - 2.0 * 86_400.0, now));
        assert!(!past.reset_between(now, now + 1.0));
        let both = [week(80.0, "2026-01-08T00:00:00Z"), past];
        assert_eq!(forecast(both.iter(), now).unwrap().level, "green");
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
