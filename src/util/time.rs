//! Timestamps without a heavyweight date-time dependency.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A UTC instant with millisecond precision.
///
/// Serialized as an RFC 3339 string (`2026-12-11T12:00:00.000Z`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp {
    /// Milliseconds since the Unix epoch.
    pub unix_ms: u64,
}

impl Timestamp {
    /// Current wall-clock time.
    pub fn now() -> Self {
        Self::from_system_time(SystemTime::now())
    }

    /// Convert a [`SystemTime`], clamping pre-epoch times to the epoch.
    pub fn from_system_time(t: SystemTime) -> Self {
        let ms = t
            .duration_since(UNIX_EPOCH)
            .unwrap_or(Duration::ZERO)
            .as_millis();
        Self {
            unix_ms: u64::try_from(ms).unwrap_or(u64::MAX),
        }
    }

    /// Build from a Unix timestamp in milliseconds.
    pub fn from_unix_ms(unix_ms: u64) -> Self {
        Self { unix_ms }
    }

    /// Seconds since the epoch.
    pub fn unix_secs(&self) -> u64 {
        self.unix_ms / 1000
    }

    /// Format as RFC 3339 (UTC).
    pub fn to_rfc3339(&self) -> String {
        let secs = self.unix_ms / 1000;
        let millis = self.unix_ms % 1000;
        let days = (secs / 86_400) as i64;
        let rem = secs % 86_400;
        let (y, m, d) = civil_from_days(days);
        let hh = rem / 3600;
        let mm = (rem % 3600) / 60;
        let ss = rem % 60;
        format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}.{millis:03}Z")
    }

    /// Parse the RFC 3339 subset produced by [`Timestamp::to_rfc3339`].
    pub fn parse_rfc3339(s: &str) -> Option<Self> {
        let s = s.strip_suffix('Z')?;
        let (date, time) = s.split_once('T')?;
        let mut d = date.split('-');
        let y: i64 = d.next()?.parse().ok()?;
        let mo: u32 = d.next()?.parse().ok()?;
        let da: u32 = d.next()?.parse().ok()?;
        let mut t = time.split(':');
        let hh: u64 = t.next()?.parse().ok()?;
        let mi: u64 = t.next()?.parse().ok()?;
        let sec_part = t.next()?;
        let (ss, ms) = match sec_part.split_once('.') {
            Some((ss, ms)) => (ss.parse::<u64>().ok()?, ms.parse::<u64>().ok()?),
            None => (sec_part.parse::<u64>().ok()?, 0),
        };
        if !(1..=12).contains(&mo) || !(1..=31).contains(&da) || hh > 23 || mi > 59 || ss > 60 {
            return None;
        }
        let days = days_from_civil(y, mo, da);
        let secs = days as u64 * 86_400 + hh * 3600 + mi * 60 + ss;
        Some(Self {
            unix_ms: secs * 1000 + ms,
        })
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_rfc3339())
    }
}

impl Serialize for Timestamp {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_rfc3339())
    }
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Timestamp::parse_rfc3339(&s)
            .ok_or_else(|| serde::de::Error::custom("invalid RFC 3339 timestamp"))
    }
}

/// Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

/// Civil date to days since 1970-01-01.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 } as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_roundtrip() {
        let t = Timestamp::from_unix_ms(0);
        assert_eq!(t.to_rfc3339(), "1970-01-01T00:00:00.000Z");
        assert_eq!(Timestamp::parse_rfc3339(&t.to_rfc3339()), Some(t));
    }

    #[test]
    fn known_date() {
        // 2026-12-11T17:34:56.789Z
        let t = Timestamp::parse_rfc3339("2026-12-11T17:34:56.789Z").unwrap();
        assert_eq!(t.to_rfc3339(), "2026-12-11T17:34:56.789Z");
    }

    #[test]
    fn leap_day() {
        let t = Timestamp::parse_rfc3339("2024-02-29T12:00:00.000Z").unwrap();
        assert_eq!(t.to_rfc3339(), "2024-02-29T12:00:00.000Z");
    }

    #[test]
    fn invalid_dates_rejected() {
        assert_eq!(Timestamp::parse_rfc3339("2026-13-01T00:00:00Z"), None);
        assert_eq!(Timestamp::parse_rfc3339("nonsense"), None);
    }
}
