//! `datetime`: the current time, time zone conversion, date arithmetic,
//! differences and business days, using the IANA time zone database.

use super::{args, Tool};
use chrono::{
    DateTime, Datelike, Months, NaiveDate, NaiveDateTime, TimeDelta, TimeZone, Utc, Weekday,
};
use chrono_tz::Tz;
use serde_json::{json, Value};

pub const TOOL: Tool = Tool {
    name: "datetime",
    title: "Dates, times and time zones",
    description: "Exact calendar and clock answers. You do not know the current date or time: \
call this instead of guessing. Operations: \
`now` (current time in `tz`); \
`convert` (a `datetime` from `from_tz` into one or more `to_tz` zones); \
`add` / `subtract` (years, months, weeks, days, business_days, hours, minutes, seconds); \
`diff` (between `start` and `end`: days, weeks, calendar years/months/days, hours, business days); \
`info` (weekday, ISO week, day of year, quarter, leap year, days in month). \
Dates: YYYY-MM-DD, YYYY-MM-DD HH:MM[:SS], RFC 3339, @unix-seconds, now, today, tomorrow, yesterday. \
Time zones are IANA names such as Asia/Riyadh, Europe/London or America/New_York (default UTC); \
daylight saving time is handled. Business days skip `weekend` (default saturday and sunday; \
use [\"friday\", \"saturday\"] for most Gulf countries) and any `holidays` (YYYY-MM-DD).",
    schema,
    example,
    run,
};

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "operation": {"type": "string", "enum": ["now", "convert", "add", "subtract", "diff", "info"]},
            "tz": {"type": "string", "description": "IANA time zone for reading and showing dates (default UTC)"},
            "datetime": {"type": "string", "description": "The date or time to use (convert, add, subtract, info). Default: now"},
            "from_tz": {"type": "string", "description": "convert: the zone `datetime` is in (default `tz`)"},
            "to_tz": {"type": "array", "items": {"type": "string"}, "description": "convert: target zones"},
            "start": {"type": "string", "description": "diff: first date"},
            "end": {"type": "string", "description": "diff: second date"},
            "years": {"type": "integer"}, "months": {"type": "integer"}, "weeks": {"type": "integer"},
            "days": {"type": "integer"}, "business_days": {"type": "integer"},
            "hours": {"type": "integer"}, "minutes": {"type": "integer"}, "seconds": {"type": "integer"},
            "weekend": {"type": "array", "items": {"type": "string"}, "description": "Weekend days for business-day math (default [\"saturday\", \"sunday\"])"},
            "holidays": {"type": "array", "items": {"type": "string"}, "description": "Non-working dates, YYYY-MM-DD"}
        }
    })
}

fn example() -> Value {
    json!({"operation": "diff", "start": "2026-01-01", "end": "2026-12-31", "tz": "Asia/Riyadh", "weekend": ["friday", "saturday"]})
}

fn run(a: &Value) -> Result<Value, String> {
    let tz = parse_tz(args::opt_str(a, "tz"))?;
    let op = args::opt_str(a, "operation")
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let op = if !op.is_empty() {
        op
    } else if a.get("end").is_some() {
        "diff".into()
    } else if a.get("to_tz").is_some() {
        "convert".into()
    } else if a.get("datetime").is_some() || a.get("date").is_some() {
        "info".into()
    } else {
        "now".into()
    };
    match op.as_str() {
        "now" => Ok(describe(&Utc::now().with_timezone(&tz))),
        "convert" => convert(a, tz),
        "add" => add(a, tz, false),
        "subtract" | "sub" => add(a, tz, true),
        "diff" | "difference" | "between" => diff(a, tz),
        "info" => info(a, tz),
        other => Err(format!(
            "unknown operation '{other}': use now, convert, add, subtract, diff or info"
        )),
    }
}

fn parse_tz(s: Option<&str>) -> Result<Tz, String> {
    let s = s.unwrap_or("UTC").trim();
    if s.is_empty()
        || s.eq_ignore_ascii_case("utc")
        || s.eq_ignore_ascii_case("z")
        || s.eq_ignore_ascii_case("gmt")
    {
        return Ok(Tz::UTC);
    }
    s.parse::<Tz>().map_err(|_| {
        format!("unknown time zone '{s}'. Use an IANA name such as Asia/Riyadh, Europe/London or America/New_York")
    })
}

fn localize(n: NaiveDateTime, tz: Tz) -> Result<DateTime<Tz>, String> {
    tz.from_local_datetime(&n).earliest().ok_or_else(|| {
        format!(
            "{n} does not exist in {} (the clocks skip it for daylight saving time)",
            tz.name()
        )
    })
}

fn midnight(d: NaiveDate) -> NaiveDateTime {
    d.and_hms_opt(0, 0, 0).expect("midnight exists")
}

pub fn parse_when(s: &str, tz: Tz) -> Result<DateTime<Tz>, String> {
    let t = s.trim();
    let now = Utc::now().with_timezone(&tz);
    match t.to_ascii_lowercase().as_str() {
        "now" => return Ok(now),
        "today" => return localize(midnight(now.date_naive()), tz),
        "tomorrow" => return localize(midnight(now.date_naive() + TimeDelta::days(1)), tz),
        "yesterday" => return localize(midnight(now.date_naive() - TimeDelta::days(1)), tz),
        _ => {}
    }
    if let Some(rest) = t.strip_prefix('@') {
        let secs: i64 = rest
            .trim()
            .parse()
            .map_err(|_| format!("'{t}' is not @unix-seconds"))?;
        let utc = DateTime::from_timestamp(secs, 0).ok_or("timestamp out of range")?;
        return Ok(utc.with_timezone(&tz));
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(t) {
        return Ok(dt.with_timezone(&tz));
    }
    for f in [
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M",
    ] {
        if let Ok(n) = NaiveDateTime::parse_from_str(t, f) {
            return localize(n, tz);
        }
    }
    for f in [
        "%Y-%m-%d",
        "%Y/%m/%d",
        "%d %B %Y",
        "%B %d, %Y",
        "%d %b %Y",
        "%b %d, %Y",
        "%B %d %Y",
    ] {
        if let Ok(d) = NaiveDate::parse_from_str(t, f) {
            return localize(midnight(d), tz);
        }
    }
    Err(format!(
        "could not read the date '{s}'. Use YYYY-MM-DD, YYYY-MM-DD HH:MM, RFC 3339, @unix-seconds, now or today"
    ))
}

fn weekday_name(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "Monday",
        Weekday::Tue => "Tuesday",
        Weekday::Wed => "Wednesday",
        Weekday::Thu => "Thursday",
        Weekday::Fri => "Friday",
        Weekday::Sat => "Saturday",
        Weekday::Sun => "Sunday",
    }
}

fn describe(dt: &DateTime<Tz>) -> Value {
    json!({
        "iso": dt.to_rfc3339(),
        "date": dt.format("%Y-%m-%d").to_string(),
        "time": dt.format("%H:%M:%S").to_string(),
        "weekday": weekday_name(dt.weekday()),
        "time_zone": dt.timezone().name(),
        "utc_offset": dt.format("%:z").to_string(),
        "abbreviation": dt.format("%Z").to_string(),
        "unix_seconds": dt.timestamp(),
    })
}

fn when_text(a: &Value) -> &str {
    args::opt_str(a, "datetime")
        .or_else(|| args::opt_str(a, "date"))
        .unwrap_or("now")
}

fn convert(a: &Value, tz: Tz) -> Result<Value, String> {
    let from = match args::opt_str(a, "from_tz") {
        Some(s) => parse_tz(Some(s))?,
        None => tz,
    };
    let dt = parse_when(when_text(a), from)?;
    let targets = args::str_list(a, "to_tz")?;
    if targets.is_empty() {
        return Err("convert needs 'to_tz': one or more IANA time zones".into());
    }
    let mut out = Vec::new();
    for t in &targets {
        let z = parse_tz(Some(t))?;
        out.push(describe(&dt.with_timezone(&z)));
    }
    Ok(json!({"input": describe(&dt), "converted": out}))
}

fn parse_weekday(s: &str) -> Result<Weekday, String> {
    let l = s.trim().to_ascii_lowercase();
    let k = l.get(..3).unwrap_or(l.as_str());
    Ok(match k {
        "mon" => Weekday::Mon,
        "tue" => Weekday::Tue,
        "wed" => Weekday::Wed,
        "thu" => Weekday::Thu,
        "fri" => Weekday::Fri,
        "sat" => Weekday::Sat,
        "sun" => Weekday::Sun,
        _ => return Err(format!("'{s}' is not a day of the week")),
    })
}

struct Calendar {
    weekend: Vec<Weekday>,
    holidays: Vec<NaiveDate>,
}

impl Calendar {
    fn from_args(a: &Value) -> Result<Calendar, String> {
        let weekend = match a.get("weekend") {
            None | Some(Value::Null) => vec![Weekday::Sat, Weekday::Sun],
            Some(_) => args::str_list(a, "weekend")?
                .iter()
                .map(|n| parse_weekday(n))
                .collect::<Result<Vec<_>, _>>()?,
        };
        if weekend.len() >= 7 {
            return Err("every day of the week is marked as weekend".into());
        }
        let holidays = args::str_list(a, "holidays")?
            .iter()
            .map(|h| {
                NaiveDate::parse_from_str(h.trim(), "%Y-%m-%d")
                    .map_err(|_| format!("holiday '{h}' must be written YYYY-MM-DD"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Calendar { weekend, holidays })
    }

    fn is_workday(&self, d: NaiveDate) -> bool {
        !self.weekend.contains(&d.weekday()) && !self.holidays.contains(&d)
    }

    fn weekend_names(&self) -> Vec<&'static str> {
        self.weekend.iter().map(|w| weekday_name(*w)).collect()
    }
}

fn add(a: &Value, tz: Tz, subtract: bool) -> Result<Value, String> {
    let start = parse_when(when_text(a), tz)?;
    let get = |k: &str, limit: u64| -> Result<i64, String> {
        let v = args::opt_i64(a, k)?.unwrap_or(0);
        if v.unsigned_abs() > limit {
            return Err(format!("'{k}' is too large"));
        }
        Ok(if subtract { -v } else { v })
    };
    let years = get("years", 10_000)?;
    let months = get("months", 120_000)?;
    let weeks = get("weeks", 520_000)?;
    let days = get("days", 3_650_000)?;
    let bdays = get("business_days", 1_000_000)?;
    let secs = get("hours", 87_600_000)? * 3600
        + get("minutes", 5_256_000_000)? * 60
        + get("seconds", 315_360_000_000)?;

    let mut local = start.naive_local();
    let mut notes = Vec::new();
    let total_months = years * 12 + months;
    if total_months != 0 {
        let m = Months::new(total_months.unsigned_abs() as u32);
        let shifted = if total_months > 0 {
            local.checked_add_months(m)
        } else {
            local.checked_sub_months(m)
        }
        .ok_or("date out of range")?;
        if shifted.day() != local.day() {
            notes.push(format!(
                "{} has no day {}, so the result is the last day of that month",
                shifted.format("%B %Y"),
                local.day()
            ));
        }
        local = shifted;
    }
    let d = weeks * 7 + days;
    if d != 0 {
        local = local
            .checked_add_signed(TimeDelta::try_days(d).ok_or("date out of range")?)
            .ok_or("date out of range")?;
    }
    if bdays != 0 {
        let cal = Calendar::from_args(a)?;
        let mut date = local.date();
        let mut left = bdays.unsigned_abs();
        while left > 0 {
            date = if bdays > 0 {
                date.succ_opt()
            } else {
                date.pred_opt()
            }
            .ok_or("date out of range")?;
            if cal.is_workday(date) {
                left -= 1;
            }
        }
        local = date.and_time(local.time());
        notes.push(format!(
            "business days skip {}",
            cal.weekend_names().join(" and ")
        ));
    }
    let mut result = localize(local, tz)?;
    if secs != 0 {
        result = result
            .checked_add_signed(TimeDelta::try_seconds(secs).ok_or("time out of range")?)
            .ok_or("time out of range")?;
    }
    let mut v = json!({"start": describe(&start), "result": describe(&result)});
    if !notes.is_empty() {
        v["notes"] = json!(notes);
    }
    Ok(v)
}

fn diff(a: &Value, tz: Tz) -> Result<Value, String> {
    let start_s = args::opt_str(a, "start")
        .or_else(|| args::opt_str(a, "datetime"))
        .ok_or("diff needs 'start' and 'end'")?;
    let start = parse_when(start_s, tz)?;
    let end = parse_when(args::req_str(a, "end")?, tz)?;
    let secs = end.signed_duration_since(start).num_seconds();
    let (sd, ed) = (start.date_naive(), end.date_naive());
    let days = ed.signed_duration_since(sd).num_days();

    // calendar difference: whole months first, then the remaining days
    let (lo, hi, sign) = if end >= start {
        (start.naive_local(), end.naive_local(), 1)
    } else {
        (end.naive_local(), start.naive_local(), -1)
    };
    let add_months = |m: i64| lo.checked_add_months(Months::new(m.max(0) as u32));
    let mut months = (hi.year() - lo.year()) as i64 * 12 + hi.month() as i64 - lo.month() as i64;
    let mut anchor = add_months(months).ok_or("date out of range")?;
    while months > 0 && anchor > hi {
        months -= 1;
        anchor = add_months(months).ok_or("date out of range")?;
    }
    let rest = hi.signed_duration_since(anchor).num_days();

    let mut v = json!({
        "start": describe(&start),
        "end": describe(&end),
        "days": days,
        "weeks_and_days": {"weeks": days / 7, "days": days % 7},
        "calendar": {"years": sign * (months / 12), "months": sign * (months % 12), "days": sign * rest},
        "total_hours": secs as f64 / 3600.0,
        "total_seconds": secs,
    });

    let cal = Calendar::from_args(a)?;
    let (from, to, bsign) = if sd <= ed { (sd, ed, 1) } else { (ed, sd, -1) };
    if to.signed_duration_since(from).num_days() <= 366 * 1000 {
        let mut count = 0i64;
        let mut d = from;
        while d < to {
            if cal.is_workday(d) {
                count += 1;
            }
            d = d.succ_opt().ok_or("date out of range")?;
        }
        let inclusive = count + i64::from(cal.is_workday(to));
        v["business_days"] = json!({
            "from_start_excluding_end": bsign * count,
            "including_both_dates": bsign * inclusive,
            "weekend": cal.weekend_names(),
            "holidays_skipped": cal.holidays.iter().filter(|h| **h >= from && **h <= to).count(),
        });
    }
    Ok(v)
}

fn info(a: &Value, tz: Tz) -> Result<Value, String> {
    let dt = parse_when(when_text(a), tz)?;
    let d = dt.date_naive();
    let (y, m) = (d.year(), d.month());
    let first = NaiveDate::from_ymd_opt(y, m, 1).ok_or("date out of range")?;
    let next = if m == 12 {
        NaiveDate::from_ymd_opt(y + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(y, m + 1, 1)
    }
    .ok_or("date out of range")?;
    let leap = NaiveDate::from_ymd_opt(y, 2, 29).is_some();
    let w = d.iso_week();
    let mut v = describe(&dt);
    v["day_of_year"] = json!(d.ordinal());
    v["days_in_year"] = json!(if leap { 366 } else { 365 });
    v["iso_week"] = json!(format!("{}-W{:02}", w.year(), w.week()));
    v["quarter"] = json!((m - 1) / 3 + 1);
    v["is_leap_year"] = json!(leap);
    v["days_in_month"] = json!(next.signed_duration_since(first).num_days());
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_days_and_business_days() {
        let v =
            run(&json!({"operation": "diff", "start": "2027-01-01", "end": "2027-12-31"})).unwrap();
        assert_eq!(v["days"], 364);
        assert_eq!(v["calendar"], json!({"years": 0, "months": 11, "days": 30}));
        let v = run(&json!({"start": "2026-12-14", "end": "2026-12-21"})).unwrap();
        assert_eq!(v["business_days"]["from_start_excluding_end"], 5);
        assert_eq!(v["business_days"]["including_both_dates"], 6);
        let v = run(&json!({"start": "2026-12-14", "end": "2026-12-21", "weekend": ["fri", "sat"], "holidays": ["2026-12-15"]})).unwrap();
        assert_eq!(v["business_days"]["from_start_excluding_end"], 4);
    }

    #[test]
    fn add_months_clamps_and_business_days() {
        let v = run(&json!({"operation": "add", "datetime": "2024-01-31", "months": 1})).unwrap();
        assert_eq!(v["result"]["date"], "2024-02-29");
        assert!(v["notes"][0].as_str().unwrap().contains("no day 31"));
        let v = run(&json!({"operation": "add", "datetime": "2026-12-17", "business_days": 2}))
            .unwrap();
        assert_eq!(v["result"]["date"], "2026-12-21");
        let v = run(&json!({"operation": "add", "datetime": "2026-12-17", "business_days": 1, "weekend": ["friday", "saturday"]})).unwrap();
        assert_eq!(v["result"]["date"], "2026-12-20");
        let v =
            run(&json!({"operation": "subtract", "datetime": "2027-03-01", "days": 1})).unwrap();
        assert_eq!(v["result"]["date"], "2027-02-28");
    }

    #[test]
    fn time_zones_and_dst() {
        let v = run(&json!({"operation": "convert", "datetime": "2027-03-14 12:00", "from_tz": "Asia/Riyadh", "to_tz": ["UTC", "America/New_York"]})).unwrap();
        assert_eq!(v["converted"][0]["time"], "09:00:00");
        assert_eq!(v["converted"][1]["time"], "05:00:00");
        assert_eq!(v["converted"][1]["utc_offset"], "-04:00");
        let err = run(
            &json!({"operation": "info", "datetime": "2027-03-14 02:30", "tz": "America/New_York"}),
        )
        .unwrap_err();
        assert!(err.contains("does not exist"));
        assert!(run(&json!({"tz": "Mars/Olympus"})).is_err());
    }

    #[test]
    fn info_and_now() {
        let v = run(&json!({"operation": "info", "datetime": "2027-03-14"})).unwrap();
        assert_eq!(v["weekday"], "Sunday");
        assert_eq!(v["day_of_year"], 73);
        assert_eq!(v["quarter"], 1);
        assert_eq!(v["is_leap_year"], false);
        assert_eq!(v["days_in_month"], 31);
        let v = run(&json!({"operation": "info", "datetime": "2028-02-10"})).unwrap();
        assert_eq!(v["days_in_month"], 29);
        let v = run(&json!({"tz": "Asia/Riyadh"})).unwrap();
        assert_eq!(v["utc_offset"], "+03:00");
    }
}
