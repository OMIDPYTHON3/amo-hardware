//! ARM CPU implementer / part decoding (used on aarch64: Raspberry Pi,
//! Qualcomm, MediaTek, ...).

/// Name of the CPU implementer encoded in `/proc/cpuinfo`.
pub fn implementer_name(id: u32) -> Option<&'static str> {
    Some(match id {
        0x41 => "ARM",
        0x42 => "Broadcom",
        0x43 => "Cavium",
        0x44 => "DEC",
        0x46 => "Fujitsu",
        0x48 => "HiSilicon",
        0x49 => "Infineon",
        0x4d => "Motorola",
        0x4e => "NVIDIA",
        0x50 => "Ampere",
        0x51 => "Qualcomm",
        0x53 => "Samsung",
        0x56 => "Marvell",
        0x61 => "Apple",
        0x69 => "Intel",
        0xc0 => "Ampere",
        _ => return None,
    })
}

/// Name of a CPU part, keyed by implementer and part number.
///
/// The table covers the cores commonly found in Linux ARM64 systems
/// (Raspberry Pi, Qualcomm mobile SoCs, servers).
pub fn part_name(implementer: u32, part: u32) -> Option<&'static str> {
    let name = match implementer {
        0x41 => match part {
            0xd01 => "Cortex-A32",
            0xd02 => "Cortex-A34",
            0xd03 => "Cortex-A53",
            0xd04 => "Cortex-A35",
            0xd05 => "Cortex-A55",
            0xd06 => "Cortex-A65",
            0xd07 => "Cortex-A57",
            0xd08 => "Cortex-A72",
            0xd09 => "Cortex-A73",
            0xd0a => "Cortex-A75",
            0xd0b => "Cortex-A76",
            0xd0c => "Neoverse-N1",
            0xd0d => "Cortex-A77",
            0xd0e => "Cortex-A76AE",
            0xd40 => "Neoverse-V1",
            0xd41 => "Cortex-A78",
            0xd42 => "Cortex-A78AE",
            0xd43 => "Cortex-A65AE",
            0xd44 => "Cortex-X1",
            0xd46 => "Cortex-A510",
            0xd47 => "Cortex-A710",
            0xd48 => "Cortex-X2",
            0xd49 => "Neoverse-N2",
            0xd4a => "Neoverse-E1",
            0xd4d => "Cortex-A715",
            0xd4e => "Cortex-X3",
            0xd80 => "Cortex-A520",
            0xd81 => "Cortex-A720",
            0xd82 => "Cortex-X4",
            _ => return None,
        },
        0x42 => match part {
            0x516 => "Brahma-B53",
            0x100 => "ThunderX2-T99",
            _ => return None,
        },
        0x48 => match part {
            0xd01 => "Kunpeng-920 (TaiShan-v110)",
            _ => return None,
        },
        0x51 => match part {
            0x800 => "Kryo",
            0x801 => "Kryo",
            0x802 => "Kryo",
            0xc00 => "Falkor",
            0xc01 => "Saphira",
            0x001 => "Oryon",
            _ => return None,
        },
        0x53 => match part {
            0x001 => "Exynos-M1",
            0x002 => "Exynos-M3",
            0x003 => "Exynos-M4",
            0x004 => "Exynos-M5",
            _ => return None,
        },
        0x61 => match part {
            0x022 => "Icestorm",
            0x023 => "Firestorm",
            0x024 => "Blizzard",
            0x025 => "Avalanche",
            _ => return None,
        },
        _ => return None,
    };
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raspberry_pi_cores() {
        assert_eq!(implementer_name(0x41), Some("ARM"));
        assert_eq!(part_name(0x41, 0xd08), Some("Cortex-A72"));
        assert_eq!(part_name(0x41, 0xd0b), Some("Cortex-A76"));
    }

    #[test]
    fn unknown_ids() {
        assert_eq!(implementer_name(0xffff), None);
        assert_eq!(part_name(0x41, 0xffff), None);
    }

    #[test]
    fn qualcomm() {
        assert_eq!(implementer_name(0x51), Some("Qualcomm"));
        assert_eq!(part_name(0x51, 0xc00), Some("Falkor"));
    }
}
