//! Times written as cron writes them (minute hour day month weekday): when a script asks to be
//! called (`schedule.cron("*/15 * * * *", "quarter")`).

/// A local time to match: minute 0-59, hour 0-23, day 1-31, month 1-12, weekday 0-6 (0 Sunday).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct When {
    pub minute: u32,
    pub hour: u32,
    pub day: u32,
    pub month: u32,
    pub weekday: u32,
}

/// One cron line: "*/15 * * * *", "0 7-9 * * 1-5", "30 12 1,15 * *". Sunday is 0 or 7.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cron {
    /// a bit for every value each field takes
    fields: [u64; 5],
    day_any: bool,
    weekday_any: bool,
}

const RANGES: [(u32, u32); 5] = [(0, 59), (0, 23), (1, 31), (1, 12), (0, 7)];
const NAMES: [&str; 5] = ["minute", "hour", "day", "month", "weekday"];

impl Cron {
    pub fn parse(spec: &str) -> Result<Cron, String> {
        let parts: Vec<&str> = spec.split_whitespace().collect();
        if parts.len() != 5 {
            return Err(format!("\"{spec}\" has no five fields (minute hour day month weekday)"));
        }
        let mut fields = [0u64; 5];
        for (i, part) in parts.iter().enumerate() {
            fields[i] = field(part, RANGES[i]).ok_or_else(|| format!("\"{spec}\": {part} is no {} ({} to {})", NAMES[i], RANGES[i].0, RANGES[i].1))?;
        }
        // Sunday is 0 and 7
        if fields[4] & (1 << 7) != 0 {
            fields[4] |= 1;
        }
        Ok(Cron { fields, day_any: parts[2] == "*", weekday_any: parts[4] == "*" })
    }

    pub fn matches(&self, w: &When) -> bool {
        let has = |i: usize, v: u32| v < 64 && self.fields[i] & (1u64 << v) != 0;
        let (day, weekday) = (has(2, w.day), has(4, w.weekday));
        // as cron has it: a day and a weekday both given, either one will do
        let date = if !self.day_any && !self.weekday_any { day || weekday } else { day && weekday };
        has(0, w.minute) && has(1, w.hour) && has(3, w.month) && date
    }
}

/// The values of one field: "*", "5", "1-5", "*/15", "0-30/10", "1,15", "5/20" (5 to the end).
fn field(part: &str, (lo, hi): (u32, u32)) -> Option<u64> {
    let mut bits = 0u64;
    for item in part.split(',') {
        let (range, step) = match item.split_once('/') {
            Some((r, s)) => (r, s.parse::<u32>().ok().filter(|s| *s > 0)?),
            None => (item, 1),
        };
        let (from, to) = if range == "*" {
            (lo, hi)
        } else if let Some((a, b)) = range.split_once('-') {
            (a.parse().ok()?, b.parse().ok()?)
        } else {
            let v: u32 = range.parse().ok()?;
            (v, if item.contains('/') { hi } else { v })
        };
        if from < lo || to > hi || from > to {
            return None;
        }
        let mut v = from;
        while v <= to {
            bits |= 1 << v;
            v += step;
        }
    }
    Some(bits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(minute: u32, hour: u32, day: u32, month: u32, weekday: u32) -> When {
        When { minute, hour, day, month, weekday }
    }

    #[test]
    fn cron_lines_match_as_cron_has_them() {
        let quarter = Cron::parse("*/15 * * * *").unwrap();
        assert!(quarter.matches(&at(0, 3, 1, 1, 4)) && quarter.matches(&at(45, 23, 31, 12, 0)));
        assert!(!quarter.matches(&at(14, 3, 1, 1, 4)));
        let mornings = Cron::parse("0 7-9 * * 1-5").unwrap();
        assert!(mornings.matches(&at(0, 8, 11, 12, 5)));
        assert!(!mornings.matches(&at(0, 8, 13, 12, 6)) && !mornings.matches(&at(0, 10, 11, 12, 5)));
        let sunday = Cron::parse("30 12 * * 7").unwrap();
        assert!(sunday.matches(&at(30, 12, 14, 12, 0)));
        // a day and a weekday: either one
        let either = Cron::parse("0 0 1 * 1").unwrap();
        assert!(either.matches(&at(0, 0, 1, 12, 3)) && either.matches(&at(0, 0, 8, 12, 1)) && !either.matches(&at(0, 0, 9, 12, 2)));
        assert!(Cron::parse("5/20,1 * * * *").unwrap().matches(&at(45, 0, 1, 1, 1)));
        for bad in ["* * * *", "60 * * * *", "* 24 * * *", "*/0 * * * *", "a * * * *", "5-1 * * * *", "* * 0 * *"] {
            assert!(Cron::parse(bad).is_err(), "{bad}");
        }
    }
}
