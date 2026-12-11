//! Intel GPU backend: i915 / xe sysfs frequencies, engines, memory and hwmon.

use crate::collectors::Ctx;
use crate::gpu::drm::DrmCard;
use crate::models::gpu::GpuDevice;
use crate::models::metric::{Metric, Source, Unit};

/// Enrich a DRM-discovered Intel device.
pub fn enrich(ctx: &Ctx, card: &DrmCard, device: &mut GpuDevice) {
    let fs = ctx.fs;
    let dev = &card.device_path;
    let driver = card.driver.clone().unwrap_or_default();
    device.backends.push(format!("{driver}-sysfs"));
    device.driver_version = fs
        .read_trimmed(&fs.sys_path(format!("module/{driver}/version")))
        .or_else(|| fs.read_trimmed(&fs.sys_path("module/i915/version")));
    if let Some(total) = fs.read_u64(&dev.join("mem_info_vram_total")) {
        device.vram_total = Metric::supported(
            total,
            Unit::Bytes,
            Source::sysfs(dev.join("mem_info_vram_total").display().to_string()),
        );
        if let Some(used) = fs.read_u64(&dev.join("mem_info_vram_used")) {
            device.vram_used = Metric::supported(
                used,
                Unit::Bytes,
                Source::sysfs(dev.join("mem_info_vram_used").display().to_string()),
            );
            device.vram_free = Metric::supported(
                total.saturating_sub(used),
                Unit::Bytes,
                Source::derived("vram_total - vram_used"),
            );
        }
        device.integrated = Some(false);
    } else {
        // i915/xe without a dedicated VRAM region: shared system memory.
        device.integrated = Some(true);
    }
    if frequency_path(card, "cur_freq").is_some() {
        device.capabilities.push("frequency".into());
    }
}

/// Path of an i915/xe frequency attribute (`cur_freq`, `min_freq`, `max_freq`),
/// trying the modern `gt` layout first and the legacy flat files second.
pub fn frequency_path(card: &DrmCard, kind: &str) -> Option<std::path::PathBuf> {
    let dev = &card.device_path;
    let legacy = format!("gt_{kind}_mhz");
    let candidates = [
        dev.join(format!("gt/gt0/rps/{kind}")),
        dev.join(format!("gt/gt0/freq0/{kind}")),
        dev.join(format!("tile0/gt0/freq0/{kind}")),
        dev.join(&legacy),
    ];
    candidates.into_iter().find(|p| p.exists())
}

fn read_frequency(
    fs: &crate::fs::ReadOnlyRoot,
    card: &DrmCard,
    dev: &std::path::Path,
    kind: &str,
) -> Metric<u64> {
    match frequency_path(card, kind) {
        Some(p) => match fs.read_u64(&p) {
            Some(v) => {
                Metric::supported(v, Unit::Megahertz, Source::sysfs(p.display().to_string()))
            }
            None => Metric::unavailable(Unit::Megahertz, Source::sysfs(p.display().to_string())),
        },
        None => Metric::unsupported(
            Unit::Megahertz,
            Source::sysfs(dev.join("gt/gt0/rps").display().to_string()),
        ),
    }
}

/// Read the current GPU frequency in MHz.
pub fn current_frequency_mhz(ctx: &Ctx, card: &DrmCard) -> Option<u64> {
    let path = frequency_path(card, "cur_freq")?;
    ctx.fs.read_u64(&path)
}

/// Engine busyness files, when the driver exposes them.
pub fn engine_busy_paths(card: &DrmCard) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for base in [
        card.device_path.join("gt/gt0/engine"),
        card.device_path.join("engine"),
    ] {
        for engine in std::fs::read_dir(base).into_iter().flatten().flatten() {
            let busy = engine.path().join("busy");
            if busy.exists() {
                out.push(busy);
            }
        }
    }
    out
}

/// Fill Intel telemetry.
pub fn telemetry(ctx: &Ctx, device: &GpuDevice, t: &mut crate::models::gpu::GpuTelemetry) {
    let fs = ctx.fs;
    let Some(card_dir) = device.sysfs_path.as_ref().map(std::path::PathBuf::from) else {
        return;
    };
    let dev = card_dir.join("device");
    let card_for_freq = DrmCard {
        name: String::new(),
        path: card_dir.clone(),
        device_path: dev.clone(),
        pci_address: device
            .pci_address
            .as_deref()
            .and_then(crate::models::ids::PciAddress::parse),
        pci_id: device.pci_id,
        driver: device.driver.clone(),
        vendor: crate::models::ids::GpuVendor::Intel,
        class_code: None,
        render_node: None,
        render_minor: None,
        of_node: None,
        compatible: Vec::new(),
        model: None,
    };
    t.core_clock = read_frequency(fs, &card_for_freq, &dev, "cur_freq");
    t.memory_clock = Metric::unsupported(
        Unit::Megahertz,
        Source::sysfs(dev.join("gt").display().to_string()),
    );
    if let Some(total) = fs.read_u64(&dev.join("mem_info_vram_total")) {
        t.vram_total = Metric::supported(
            total,
            Unit::Bytes,
            Source::sysfs(dev.join("mem_info_vram_total").display().to_string()),
        );
        if let Some(used) = fs.read_u64(&dev.join("mem_info_vram_used")) {
            t.vram_used = Metric::supported(
                used,
                Unit::Bytes,
                Source::sysfs(dev.join("mem_info_vram_used").display().to_string()),
            );
            t.vram_free = Metric::supported(
                total.saturating_sub(used),
                Unit::Bytes,
                Source::derived("vram_total - vram_used"),
            );
        }
    }
    t.performance_state = Metric::unsupported(
        Unit::State,
        Source::sysfs(dev.join("gt/gt0/rps").display().to_string()),
    );
    t.throttling = Metric::unsupported(
        Unit::State,
        Source::sysfs(dev.join("gt").display().to_string()),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::AccessPolicy;
    use crate::fs::{FsRoots, ReadOnlyRoot};
    use crate::models::ids::GpuVendor;

    #[test]
    fn reads_frequency_from_mock_tree() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let dev = base.join("sys/devices/pci0000:00/0000:00:02.0");
        std::fs::create_dir_all(dev.join("gt/gt0/rps")).unwrap();
        std::fs::write(dev.join("gt/gt0/rps/cur_freq"), "650\n").unwrap();
        let fs = ReadOnlyRoot::with_roots(FsRoots::under(base), AccessPolicy::elevated_read_only());
        let card = DrmCard {
            name: "card0".into(),
            path: base.join("sys/class/drm/card0"),
            device_path: dev,
            pci_address: None,
            pci_id: None,
            driver: Some("i915".into()),
            vendor: GpuVendor::Intel,
            class_code: None,
            render_node: None,
            render_minor: None,
            of_node: None,
            compatible: vec![],
            model: None,
        };
        assert_eq!(
            current_frequency_mhz(
                &Ctx {
                    fs: &fs,
                    tools: &crate::exec::ExternalTools::disabled(),
                    pci_names: None,
                    usb_names: None,
                    timestamp: crate::util::time::Timestamp::from_unix_ms(0),
                    state: &crate::collectors::CollectorState::new(),
                    probe: None,
                },
                &card
            ),
            Some(650)
        );
    }
}
