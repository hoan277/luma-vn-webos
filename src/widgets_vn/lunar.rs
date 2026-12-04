//! Vietnamese lunar-calendar conversion (Ho Ngoc Duc algorithm, timezone UTC+7).

use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LunarDate {
    pub day: i32,
    pub month: i32,
    pub year: i32,
    pub leap: bool,
}

fn jd_from_date(day: i32, month: i32, year: i32) -> i32 {
    let a = (14 - month) / 12;
    let y = year + 4800 - a;
    let m = month + 12 * a - 3;
    let jd = day + (153 * m + 2) / 5 + 365 * y + y / 4 - y / 100 + y / 400 - 32045;
    if jd < 2299161 {
        day + (153 * m + 2) / 5 + 365 * y + y / 4 - 32083
    } else {
        jd
    }
}

fn jd_to_date(jd: i32) -> (i32, i32, i32) {
    let (b, c) = if jd > 2299160 {
        let a = jd + 32044;
        let b = (4 * a + 3) / 146097;
        (b, a - (b * 146097) / 4)
    } else {
        (0, jd + 32082)
    };
    let d = (4 * c + 3) / 1461;
    let e = c - (1461 * d) / 4;
    let m = (5 * e + 2) / 153;
    let day = e - (153 * m + 2) / 5 + 1;
    let month = m + 3 - 12 * (m / 10);
    let year = b * 100 + d - 4800 + m / 10;
    (day, month, year)
}

fn new_moon(k: i32) -> f64 {
    let t = k as f64 / 1236.85;
    let t2 = t * t;
    let t3 = t2 * t;
    let dr = PI / 180.0;
    let mut jd = 2415020.75933 + 29.53058868 * k as f64 + 0.0001178 * t2 - 0.000000155 * t3
        + 0.00033 * ((166.56 + 132.87 * t - 0.009173 * t2) * dr).sin();
    let m = 359.2242 + 29.10535608 * k as f64 - 0.0000333 * t2 - 0.00000347 * t3;
    let mpr = 306.0253 + 385.81691806 * k as f64 + 0.0107306 * t2 + 0.00001236 * t3;
    let f = 21.2964 + 390.67050646 * k as f64 - 0.0016528 * t2 - 0.00000239 * t3;
    let c = (0.1734 - 0.000393 * t) * (m * dr).sin() + 0.0021 * (2.0 * m * dr).sin()
        - 0.4068 * (mpr * dr).sin()
        + 0.0161 * (2.0 * mpr * dr).sin()
        - 0.0004 * (3.0 * mpr * dr).sin()
        + 0.0104 * (2.0 * f * dr).sin()
        - 0.0051 * ((m + mpr) * dr).sin()
        - 0.0074 * ((m - mpr) * dr).sin()
        - 0.0004 * ((2.0 * f + m) * dr).sin()
        - 0.0004 * ((2.0 * f - m) * dr).sin()
        + 0.0006 * ((2.0 * f + mpr) * dr).sin()
        + 0.0010 * ((2.0 * f - mpr) * dr).sin()
        + 0.0005 * ((2.0 * mpr + m) * dr).sin();
    let delta = if t < -11.0 {
        0.001 + 0.000839 * t + 0.0002261 * t2 - 0.00000845 * t3 - 0.000000081 * t * t3
    } else {
        -0.000278 + 0.000265 * t + 0.000262 * t2
    };
    jd += c - delta;
    jd
}

fn new_moon_day(k: i32, tz: i32) -> i32 {
    (new_moon(k) + 0.5 + tz as f64 / 24.0) as i32
}

fn sun_longitude(jdn: i32, tz: i32) -> i32 {
    let jd = jdn as f64 - 0.5 - tz as f64 / 24.0;
    let t = (jd - 2451545.0) / 36525.0;
    let t2 = t * t;
    let dr = PI / 180.0;
    let m = 357.52910 + 35999.05030 * t - 0.0001559 * t2 - 0.00000048 * t * t2;
    let l0 = 280.46645 + 36000.76983 * t + 0.0003032 * t2;
    let mut longitude = l0
        + (1.914600 - 0.004817 * t - 0.000014 * t2) * (m * dr).sin()
        + 0.019993 * (2.0 * m * dr).sin()
        + 0.000290 * (3.0 * m * dr).sin();
    let omega = 125.04 - 1934.136 * t;
    longitude = longitude - 0.00569 - 0.00478 * (omega * dr).sin();
    let mut radians = longitude * dr;
    radians -= PI * 2.0 * (radians / (PI * 2.0)).floor();
    (radians / PI * 6.0) as i32
}

fn lunar_month11(year: i32, tz: i32) -> i32 {
    let off = jd_from_date(31, 12, year) - 2415021;
    let k = (off as f64 / 29.530588853) as i32;
    let mut nm = new_moon_day(k, tz);
    if sun_longitude(nm, tz) >= 9 {
        nm = new_moon_day(k - 1, tz);
    }
    nm
}

fn leap_month_offset(a11: i32, tz: i32) -> i32 {
    let k = ((a11 - 2415021) as f64 / 29.530588853 + 0.5) as i32;
    let mut i = 1;
    let mut arc = sun_longitude(new_moon_day(k + i, tz), tz);
    loop {
        let last = arc;
        i += 1;
        arc = sun_longitude(new_moon_day(k + i, tz), tz);
        if arc == last || i >= 14 {
            break;
        }
    }
    i - 1
}

pub fn solar_to_lunar(day: i32, month: i32, year: i32) -> LunarDate {
    const TZ: i32 = 7;
    let day_number = jd_from_date(day, month, year);
    let k = ((day_number - 2415021) as f64 / 29.530588853) as i32;
    let mut month_start = new_moon_day(k + 1, TZ);
    if month_start > day_number {
        month_start = new_moon_day(k, TZ);
    }
    let mut a11 = lunar_month11(year, TZ);
    let mut b11 = a11;
    let lunar_year = if a11 >= month_start {
        a11 = lunar_month11(year - 1, TZ);
        year
    } else {
        b11 = lunar_month11(year + 1, TZ);
        year + 1
    };
    let lunar_day = day_number - month_start + 1;
    let diff = (month_start - a11) / 29;
    let mut leap = false;
    let mut lunar_month = diff + 11;
    if b11 - a11 > 365 {
        let leap_diff = leap_month_offset(a11, TZ);
        if diff >= leap_diff {
            lunar_month = diff + 10;
            leap = diff == leap_diff;
        }
    }
    if lunar_month > 12 {
        lunar_month -= 12;
    }
    LunarDate {
        day: lunar_day,
        month: lunar_month,
        year: if lunar_month >= 11 && diff < 4 {
            lunar_year - 1
        } else {
            lunar_year
        },
        leap,
    }
}

pub fn lunar_to_solar(day: i32, month: i32, year: i32, leap: bool) -> Option<(i32, i32, i32)> {
    const TZ: i32 = 7;
    let (a11, b11) = if month < 11 {
        (lunar_month11(year - 1, TZ), lunar_month11(year, TZ))
    } else {
        (lunar_month11(year, TZ), lunar_month11(year + 1, TZ))
    };
    let k = (0.5 + (a11 - 2415021) as f64 / 29.530588853) as i32;
    let mut off = month - 11;
    if off < 0 {
        off += 12;
    }
    if b11 - a11 > 365 {
        let leap_off = leap_month_offset(a11, TZ);
        let leap_month = (leap_off - 2).rem_euclid(12);
        if leap && month != leap_month {
            return None;
        }
        if leap || off >= leap_off {
            off += 1;
        }
    }
    let jd = new_moon_day(k + off, TZ) + day - 1;
    Some(jd_to_date(jd))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vietnamese_lunar_dates() {
        assert_eq!(
            solar_to_lunar(3, 12, 2026),
            LunarDate {
                day: 25,
                month: 10,
                year: 2026,
                leap: false
            }
        );
        assert_eq!(lunar_to_solar(1, 1, 2026, false), Some((17, 2, 2026)));
    }

    #[test]
    fn matches_python_reference_for_one_thousand_consecutive_days() {
        use sha2::{Digest, Sha256};

        let start = jd_from_date(1, 1, 2024);
        let mut digest = Sha256::new();
        for day_number in start..start + 1000 {
            let (day, month, year) = jd_to_date(day_number);
            let lunar = solar_to_lunar(day, month, year);
            digest.update(
                format!(
                    "{year:04}-{month:02}-{day:02}:{}/{}/{}/{};",
                    lunar.day,
                    lunar.month,
                    lunar.year,
                    u8::from(lunar.leap)
                )
                .as_bytes(),
            );
        }
        assert_eq!(
            hex::encode(digest.finalize()),
            "8a2379fd80413e918174ed9fc531d73561b9d64dd0d8c6231a5ddb0fa3c99d24"
        );
    }
}
