//! Minimal EDID parser for connected displays.
//!
//! Decodes the 128-byte base block: manufacturer PnP id, product/serial,
//! production date, physical size, monitor name and the preferred detailed
//! timing. Extension blocks are counted but not parsed.

/// A video mode from a detailed timing descriptor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VideoMode {
    /// Horizontal active pixels.
    pub width: u32,
    /// Vertical active pixels.
    pub height: u32,
    /// Refresh rate in Hz.
    pub refresh_hz: f64,
    /// Pixel clock in kHz.
    pub pixel_clock_khz: u64,
}

impl VideoMode {
    /// `1920x1080 @ 60.00 Hz`.
    pub fn label(&self) -> String {
        format!("{}x{} @ {:.2} Hz", self.width, self.height, self.refresh_hz)
    }
}

/// Decoded EDID base block.
#[derive(Debug, Clone, PartialEq)]
pub struct EdidInfo {
    /// Three-letter PnP manufacturer id.
    pub manufacturer_id: String,
    /// Manufacturer display name, when the PnP id is known.
    pub manufacturer: Option<String>,
    /// Product code.
    pub product_code: Option<u16>,
    /// Serial number.
    pub serial: Option<u32>,
    /// Production week.
    pub week: Option<u32>,
    /// Production year.
    pub year: Option<u32>,
    /// EDID version (`1.3`).
    pub version: Option<String>,
    /// Digital input.
    pub digital: Option<bool>,
    /// Diagonal size in cm.
    pub size_cm: Option<f64>,
    /// Monitor name descriptor.
    pub model: Option<String>,
    /// Preferred timing.
    pub preferred_mode: Option<VideoMode>,
    /// Number of extension blocks.
    pub extensions: u8,
}

/// Parse a base EDID block.
pub fn parse(bytes: &[u8]) -> Option<EdidInfo> {
    const HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];
    if bytes.len() < 128 || bytes[..8] != HEADER {
        return None;
    }
    let mfg = u16::from_be_bytes([bytes[8], bytes[9]]);
    let letter = |v: u16| -> char { (b'A' + (v as u8).saturating_sub(1).min(25)) as char };
    let manufacturer_id = format!(
        "{}{}{}",
        letter((mfg >> 10) & 0x1F),
        letter((mfg >> 5) & 0x1F),
        letter(mfg & 0x1F)
    );
    let product_code = Some(u16::from_le_bytes([bytes[10], bytes[11]]));
    let serial = Some(u32::from_le_bytes([
        bytes[12], bytes[13], bytes[14], bytes[15],
    ]))
    .filter(|v| *v != 0);
    let week = Some(bytes[16] as u32).filter(|v| *v != 0);
    let year = Some(bytes[17] as u32 + 1990);
    let version = Some(format!("{}.{}", bytes[18], bytes[19]));
    let digital = Some(bytes[20] & 0x80 != 0);
    let h_cm = bytes[21] as f64;
    let v_cm = bytes[22] as f64;
    let size_cm = if h_cm > 0.0 && v_cm > 0.0 {
        Some((h_cm * h_cm + v_cm * v_cm).sqrt())
    } else {
        None
    };
    let extensions = bytes[126];

    let mut model = None;
    let mut preferred_mode = None;
    for i in 0..4 {
        let off = 54 + i * 18;
        let d = &bytes[off..off + 18];
        let pixel_clock = u16::from_le_bytes([d[0], d[1]]);
        if pixel_clock != 0 {
            let h_active = ((d[4] as u32 & 0xF0) << 4) | d[2] as u32;
            let h_blank = ((d[4] as u32 & 0x0F) << 8) | d[3] as u32;
            let v_active = ((d[7] as u32 & 0xF0) << 4) | d[5] as u32;
            let v_blank = ((d[7] as u32 & 0x0F) << 8) | d[6] as u32;
            let clock_khz = pixel_clock as u64 * 10;
            let total = (h_active + h_blank) as u64 * (v_active + v_blank) as u64;
            let refresh = if total > 0 {
                clock_khz as f64 * 1000.0 / total as f64
            } else {
                0.0
            };
            if preferred_mode.is_none() && h_active > 0 && v_active > 0 {
                preferred_mode = Some(VideoMode {
                    width: h_active,
                    height: v_active,
                    refresh_hz: refresh,
                    pixel_clock_khz: clock_khz,
                });
            }
            continue;
        }
        // Monitor descriptor: bytes 0..3 zero-ish, tag at byte 3.
        if d[0] == 0 && d[1] == 0 && d[3] == 0xFC {
            let text: String = d[5..18]
                .iter()
                .take_while(|b| **b != 0x0A && **b != 0)
                .map(|b| *b as char)
                .collect();
            let text = text.trim().to_string();
            if !text.is_empty() {
                model = Some(text);
            }
        }
    }

    Some(EdidInfo {
        manufacturer: pnp_name(&manufacturer_id).map(str::to_string),
        manufacturer_id,
        product_code,
        serial,
        week,
        year,
        version,
        digital,
        size_cm,
        model,
        preferred_mode,
        extensions,
    })
}

/// Common PnP manufacturer ids (three letters).
pub fn pnp_name(id: &str) -> Option<&'static str> {
    Some(match id {
        "ACI" => "Acer",
        "AOC" => "AOC",
        "APP" => "Apple",
        "ASU" => "ASUS",
        "AUO" => "AU Optronics",
        "BNQ" => "BenQ",
        "BOE" => "BOE",
        "CMN" => "Chi Mei / Innolux",
        "DEL" => "Dell",
        "DPC" => "Delta",
        "GSM" => "LG",
        "HPD" => "HP",
        "HPN" => "HP",
        "HWP" => "HP",
        "IVM" => "Iiyama",
        "LEN" => "Lenovo",
        "LGD" => "LG Display",
        "MSI" => "Micro-Star",
        "PHL" => "Philips",
        "SAM" => "Samsung",
        "SEC" => "Samsung",
        "SHP" => "Sharp",
        "SNY" => "Sony",
        "VSC" => "ViewSonic",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_edid() -> Vec<u8> {
        let mut b = vec![0u8; 128];
        b[..8].copy_from_slice(&[0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00]);
        // Manufacturer "DEL" = 0x10AC
        b[8] = 0x10;
        b[9] = 0xAC;
        b[10] = 0x34;
        b[11] = 0x12;
        b[16] = 12; // week
        b[17] = 30; // year 2020
        b[18] = 1;
        b[19] = 3;
        b[20] = 0x80; // digital
        b[21] = 52; // cm
        b[22] = 32;
        b[126] = 1; // one extension
                    // Preferred detailed timing: 1920x1080 @ 60 Hz-ish, pixel clock 14850 (148.5 MHz)
        let d = &mut b[54..72];
        d[0..2].copy_from_slice(&14850u16.to_le_bytes());
        d[2] = 0x80; // h active low
        d[3] = 0x18; // h blank low
        d[4] = 0x71; // h active high (0x70) | h blank high (0x1)
        d[5] = 0x38; // v active low
        d[6] = 0x2D; // v blank low
        d[7] = 0x40; // v active high 0x40 | v blank high 0x0
                     // Monitor name descriptor "Test Panel"
        let n = &mut b[72..90];
        n[3] = 0xFC;
        for (i, c) in b"Test Panel".iter().enumerate() {
            n[5 + i] = *c;
        }
        n[16] = 0x0A;
        b
    }

    #[test]
    fn parses_edid() {
        let info = parse(&sample_edid()).unwrap();
        assert_eq!(info.manufacturer_id, "DEL");
        assert_eq!(info.manufacturer.as_deref(), Some("Dell"));
        assert_eq!(info.product_code, Some(0x1234));
        assert_eq!(info.year, Some(2020));
        assert_eq!(info.model.as_deref(), Some("Test Panel"));
        assert_eq!(info.digital, Some(true));
        assert_eq!(info.extensions, 1);
        assert!(info.size_cm.unwrap() > 50.0);
        let mode = info.preferred_mode.unwrap();
        assert_eq!(mode.width, 1920);
        assert_eq!(mode.height, 1080);
        assert!((mode.refresh_hz - 60.0).abs() < 1.0);
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&[0u8; 128]), None);
        assert_eq!(parse(b"not an edid"), None);
    }
}
