//! calendar dates as day numbers, and the local clock.

use std::time::{SystemTime, UNIX_EPOCH};
use std::ffi::{c_char, c_int, c_long};
use std::mem::zeroed;

/// days since 1970-01-01. plain integers sort and subtract without surprises.
pub type Day = i64;

/// glibc's broken-down time.
#[repr(C)]
struct Tm {
    sec: c_int,
    min: c_int,
    hour: c_int,
    mday: c_int,
    mon: c_int,
    year: c_int,
    wday: c_int,
    yday: c_int,
    isdst: c_int,
    gmtoff: c_long,
    zone: *const c_char,
}

unsafe extern "C" {
    fn tzset();
    fn localtime_r(time: *const i64, out: *mut Tm) -> *mut Tm;
}

/// day number of a calendar date (howard hinnant's algorithm).
pub fn from_ymd(year: i64, month: i64, day: i64) -> Day {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let shifted = (month + 9) % 12;
    let day_of_year = (153 * shifted + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// calendar date of a day number.
pub fn to_ymd(day: Day) -> (i64, i64, i64) {
    let shifted = day + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day_of_year - (153 * month_index + 2) / 5 + 1)
}

/// reads yyyy-mm-dd, rejecting dates that don't exist.
pub fn parse(text: &str) -> Option<Day> {
    let mut parts = text.splitn(3, '-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    if !(1900..=9999).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    let result = from_ymd(year, month, day);
    (to_ymd(result) == (year, month, day)).then_some(result)
}

/// writes yyyy-mm-dd.
pub fn format(day: Day) -> String {
    let (year, month, date) = to_ymd(day);
    format!("{year:04}-{month:02}-{date:02}")
}

/// first day of the month that is `offset` months from this day's month.
pub fn month_start(day: Day, offset: i64) -> Day {
    let (year, month, _) = to_ymd(day);
    let index = year * 12 + (month - 1) + offset;
    from_ymd(index.div_euclid(12), index.rem_euclid(12) + 1, 1)
}

/// seconds since 1970.
pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// today's local date and minutes since local midnight, following the TZ variable.
pub fn local_now() -> (Day, i64) {
    let now = unix_now();
    // safety: `tm` is plain data that localtime_r fills in, and `now` outlives the call
    let tm = unsafe {
        let mut tm: Tm = zeroed();
        tzset();
        localtime_r(&now, &mut tm);
        tm
    };
    let day = from_ymd(
        i64::from(tm.year) + 1900,
        i64::from(tm.mon) + 1,
        i64::from(tm.mday),
    );
    (day, i64::from(tm.hour) * 60 + i64::from(tm.min))
}

#[cfg(test)]
mod tests {
    use super::{Day, format, month_start, parse};

    /// parses a date that is known to be valid.
    fn day(text: &str) -> Day {
        parse(text).expect("valid date")
    }

    #[test]
    fn round_trips_every_day_for_years() {
        for number in day("1999-12-01")..day("2032-03-02") {
            assert_eq!(day(&format(number)), number);
        }
        assert_eq!(day("1970-01-01"), 0);
        assert_eq!(day("2026-12-26"), 20_813);
    }

    #[test]
    fn rejects_dates_that_do_not_exist() {
        for text in [
            "2026-02-29",
            "2026-13-01",
            "2026-00-10",
            "2026-04-31",
            "nope",
            "2026-1",
        ] {
            assert_eq!(parse(text), None, "should reject {text}");
        }
        assert!(parse("2028-02-29").is_some());
    }

    #[test]
    fn months_cross_years() {
        assert_eq!(format(month_start(day("2026-01-31"), -1)), "2025-12-01");
        assert_eq!(format(month_start(day("2026-12-26"), 1)), "2027-01-01");
        assert_eq!(format(month_start(day("2026-12-26"), -24)), "2024-12-01");
    }
}
