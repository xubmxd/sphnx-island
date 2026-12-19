//! Local time via libc. No chrono, no tz crates.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Now {
    pub year: i32,
    pub mon: u32,  // 0..11
    pub mday: u32, // 1..31
    pub hour: u32,
    pub min: u32,
    pub sec: u32,
    pub wday: u32, // 0 = Sunday
}

pub const MONTHS_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
pub const WEEKDAYS_SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
pub const MONTHS_FULL: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub fn now() -> Now {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        Now {
            year: tm.tm_year + 1900,
            mon: tm.tm_mon as u32,
            mday: tm.tm_mday as u32,
            hour: tm.tm_hour as u32,
            min: tm.tm_min as u32,
            sec: tm.tm_sec as u32,
            wday: tm.tm_wday as u32,
        }
    }
}

static CLOCK_24H: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CLOCK_SECONDS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Live-applied from the settings (affects every clock the shell draws).
pub fn set_24h(on: bool) {
    CLOCK_24H.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn is_24h() -> bool {
    CLOCK_24H.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_seconds(on: bool) {
    CLOCK_SECONDS.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn show_seconds() -> bool {
    CLOCK_SECONDS.load(std::sync::atomic::Ordering::Relaxed)
}

impl Now {
    /// Dashboard style: `9:41 pm` (12 h, lower case, no leading zero) or `21:41`.
    pub fn dash_time(&self) -> String {
        if is_24h() {
            return if show_seconds() {
                format!("{:02}:{:02}:{:02}", self.hour, self.min, self.sec)
            } else {
                format!("{:02}:{:02}", self.hour, self.min)
            };
        }
        let h12 = match self.hour % 12 {
            0 => 12,
            h => h,
        };
        if show_seconds() {
            format!(
                "{}:{:02}:{:02} {}",
                h12,
                self.min,
                self.sec,
                if self.hour >= 12 { "pm" } else { "am" }
            )
        } else {
            format!(
                "{}:{:02} {}",
                h12,
                self.min,
                if self.hour >= 12 { "pm" } else { "am" }
            )
        }
    }

    pub fn time_string(&self) -> String {
        if is_24h() {
            return if show_seconds() {
                format!("{:02}:{:02}:{:02}", self.hour, self.min, self.sec)
            } else {
                format!("{:02}:{:02}", self.hour, self.min)
            };
        }
        let h12 = match self.hour % 12 {
            0 => 12,
            h => h,
        };
        let ap = if self.hour >= 12 { "PM" } else { "AM" };
        if show_seconds() {
            format!("{:02}:{:02}:{:02} {}", h12, self.min, self.sec, ap)
        } else {
            format!("{:02}:{:02} {}", h12, self.min, ap)
        }
    }

    pub fn date_string(&self) -> String {
        format!("{} {}", MONTHS_SHORT[self.mon as usize], self.mday)
    }
}

pub fn days_in_month(year: i32, mon: u32) -> u32 {
    match mon {
        0 | 2 | 4 | 6 | 7 | 9 | 11 => 31,
        3 | 5 | 8 | 10 => 30,
        _ => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
    }
}

/// Weekday of the 1st, Monday-first (0 = Monday .. 6 = Sunday).
pub fn first_weekday_monday_first(year: i32, mon: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let m = mon as usize;
    let mut y = year;
    if mon < 2 {
        y -= 1;
    }
    let sunday_first = ((y + y / 4 - y / 100 + y / 400 + T[m] + 1) % 7 + 7) % 7;
    ((sunday_first + 6) % 7) as u32
}

pub const WEEKDAYS_FULL: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// Days since 1970-01-01 (proleptic Gregorian). `m` is 1..=12.
pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = (if m <= 2 { y - 1 } else { y }) as i64;
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 } as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// 0 = Sunday. `m0` is 0..=11.
pub fn weekday_sun0(y: i32, m0: u32, d: u32) -> u32 {
    (days_from_civil(y, m0 + 1, d) + 4).rem_euclid(7) as u32
}

fn weeks_in_year(y: i32) -> i64 {
    let p = |y: i32| (y + y / 4 - y / 100 + y / 400).rem_euclid(7);
    if p(y) == 4 || p(y - 1) == 3 {
        53
    } else {
        52
    }
}

pub fn iso_week(y: i32, m0: u32, d: u32) -> u32 {
    let wd = match weekday_sun0(y, m0, d) {
        0 => 7,
        n => n as i64,
    };
    let ordinal = days_from_civil(y, m0 + 1, d) - days_from_civil(y, 1, 1) + 1;
    let mut w = (ordinal - wd + 10) / 7;
    if w < 1 {
        w = weeks_in_year(y - 1);
    } else if w > weeks_in_year(y) {
        w = 1;
    }
    w as u32
}

#[cfg(test)]
mod date_tests {
    use super::*;

    #[test]
    fn weekday_and_iso_week() {
        // Friday 30 Oct 2026
        assert_eq!(weekday_sun0(2026, 9, 30), 5);
        assert_eq!(iso_week(2026, 9, 30), 44);
        // ISO week 1 of 2021 starts on Mon 4 Jan; 3 Jan is still week 53 of 2020
        assert_eq!(iso_week(2021, 0, 3), 53);
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(
            days_from_civil(2000, 3, 1) - days_from_civil(2000, 2, 28),
            2
        );
    }
}
