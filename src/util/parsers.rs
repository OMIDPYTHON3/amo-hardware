//! Small parsing helpers shared by the /proc and /sys collectors.
//!
//! Everything here is pure (no I/O), which makes it directly unit-testable
//! against captured kernel output.

/// Trim ASCII whitespace and NUL padding (sysfs files are newline terminated,
/// device-tree strings are NUL terminated).
pub fn clean(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_ascii_whitespace() || c == '\0')
}

/// Parse a decimal integer from a sysfs-style file.
pub fn parse_u64(s: &str) -> Option<u64> {
    clean(s).parse().ok()
}

/// Parse a signed decimal integer.
pub fn parse_i64(s: &str) -> Option<i64> {
    clean(s).parse().ok()
}

/// Parse a floating point number from a sysfs-style file.
pub fn parse_f64(s: &str) -> Option<f64> {
    clean(s).parse().ok()
}

/// Parse a number that may be decimal or `0x`-prefixed hexadecimal.
pub fn parse_u64_auto(s: &str) -> Option<u64> {
    let s = clean(s);
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).ok()
    } else {
        s.parse().ok()
    }
}

/// Parse a hexadecimal value such as a PCI vendor id (`0x10de`).
pub fn parse_hex(s: &str) -> Option<u64> {
    let s = clean(s);
    let s = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s);
    u64::from_str_radix(s, 16).ok()
}

/// First whitespace-separated token.
pub fn first_token(s: &str) -> Option<&str> {
    s.split_whitespace().next()
}

/// Split a `Key: value` line (cpuinfo, /proc/meminfo, ...).
pub fn key_value(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(':')?;
    Some((key.trim(), value.trim()))
}

/// Parse a `key value` line where the value is the second field
/// (used by `/proc/diskstats`, `/proc/net/dev` and KFD properties).
pub fn second_field(line: &str) -> Option<(&str, &str)> {
    let mut it = line.split_whitespace();
    let key = it.next()?;
    let value = it.next()?;
    Some((key, value))
}

/// Parse a CPU list in kernel format, e.g. `0-3,5,7-8`.
pub fn parse_cpu_list(s: &str) -> Vec<u32> {
    let mut out = Vec::new();
    for part in clean(s).split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        match part.split_once('-') {
            Some((a, b)) => {
                if let (Ok(a), Ok(b)) = (a.trim().parse::<u32>(), b.trim().parse::<u32>()) {
                    if a <= b {
                        out.extend(a..=b);
                    }
                }
            }
            None => {
                if let Ok(v) = part.parse::<u32>() {
                    out.push(v);
                }
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Parse a size with an optional `K`/`M`/`G` suffix (sysfs cache sizes).
pub fn parse_size_bytes(s: &str) -> Option<u64> {
    let s = clean(s);
    if s.is_empty() {
        return None;
    }
    let (num, mult) = match s.as_bytes().last().copied() {
        Some(b'K') | Some(b'k') => (&s[..s.len() - 1], 1024u64),
        Some(b'M') | Some(b'm') => (&s[..s.len() - 1], 1024 * 1024),
        Some(b'G') | Some(b'g') => (&s[..s.len() - 1], 1024 * 1024 * 1024),
        _ => (s, 1),
    };
    num.trim().parse::<u64>().ok().map(|n| n * mult)
}

/// Parse a `/proc/meminfo` style value in kB into bytes.
pub fn parse_meminfo_bytes(value: &str) -> Option<u64> {
    let mut it = value.split_whitespace();
    let n: u64 = it.next()?.parse().ok()?;
    match it.next() {
        Some("kB") => Some(n.saturating_mul(1024)),
        Some("MB") => Some(n.saturating_mul(1024 * 1024)),
        Some(_) | None => Some(n),
    }
}

/// Read a `Key: value` block into pairs, preserving duplicates.
pub fn kv_lines(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines().filter_map(key_value)
}

/// Decode NUL-separated strings (device-tree string lists).
pub fn nul_strings(bytes: &[u8]) -> Vec<String> {
    bytes
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect()
}

/// Decode a big-endian u32 property (device tree).
pub fn be_u32(bytes: &[u8]) -> Option<u32> {
    let b: [u8; 4] = bytes.get(..4)?.try_into().ok()?;
    Some(u32::from_be_bytes(b))
}

/// Format bytes in a human-readable form (documentation/logs only; the data
/// model keeps raw byte counts).
pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

/// Name of the file at `path`, without requiring the file to exist.
pub fn file_name(path: &std::path::Path) -> Option<&str> {
    path.file_name().and_then(|n| n.to_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_ids() {
        assert_eq!(parse_hex("0x10de\n"), Some(0x10de));
        assert_eq!(parse_hex("8086"), Some(0x8086));
        assert_eq!(parse_hex("nope"), None);
    }

    #[test]
    fn parses_cpu_lists() {
        assert_eq!(parse_cpu_list("0-2,4\n"), vec![0, 1, 2, 4]);
        assert_eq!(parse_cpu_list("3"), vec![3]);
        assert_eq!(parse_cpu_list(""), Vec::<u32>::new());
        assert_eq!(parse_cpu_list("2-1"), Vec::<u32>::new());
    }

    #[test]
    fn parses_sizes() {
        assert_eq!(parse_size_bytes("32K"), Some(32 * 1024));
        assert_eq!(parse_size_bytes("1M"), Some(1024 * 1024));
        assert_eq!(parse_size_bytes("512"), Some(512));
        assert_eq!(parse_size_bytes(""), None);
    }

    #[test]
    fn parses_meminfo() {
        assert_eq!(parse_meminfo_bytes("16384 kB"), Some(16 * 1024 * 1024));
        assert_eq!(parse_meminfo_bytes("42"), Some(42));
    }

    #[test]
    fn decodes_nul_strings() {
        assert_eq!(
            nul_strings(b"raspberrypi,4-model-b\0brcm,bcm2711\0"),
            vec!["raspberrypi,4-model-b", "brcm,bcm2711"]
        );
    }

    #[test]
    fn kv_and_tokens() {
        assert_eq!(
            key_value("model name\t: Cortex-A72"),
            Some(("model name", "Cortex-A72"))
        );
        assert_eq!(second_field("  eth0: 10 20"), Some(("eth0:", "10")));
        assert_eq!(first_token(" 47.2 12.0"), Some("47.2"));
    }

    #[test]
    fn human_sizes() {
        assert_eq!(human_bytes(1024), "1.00 KiB");
        assert_eq!(human_bytes(10), "10 B");
    }
}
