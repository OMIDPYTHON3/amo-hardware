//! Mock Raspberry Pi 4 (ARM64) system: Broadcom BCM2711, Cortex-A72, VideoCore
//! VI (V3D), SD/eMMC storage, Wi-Fi, Bluetooth, thermal sensors and HDMI EDID.
//!
//! This test runs on any host architecture; the ARM64-specific parsing is
//! exercised through the fixture, and the crate itself is compiled for
//! aarch64 in CI.

mod common;

use amo_hardware::models::ids::{GpuVendor, StorageKind};
use amo_hardware::models::network::NetworkKind;
use common::{block_stat, edid_block, proc_meminfo, proc_net_dev, proc_stat, Fixture};

fn build_raspberry_pi() -> Fixture {
    let f = Fixture::new();

    f.file("etc/os-release", "NAME=\"Raspberry Pi OS\"\nID=raspbian\nID_LIKE=debian\nVERSION_ID=\"12\"\nPRETTY_NAME=\"Raspberry Pi OS (bookworm)\"\n");
    f.file("proc/sys/kernel/osrelease", "6.6.51+rpt-rpi-v8\n");
    f.file("proc/sys/kernel/hostname", "raspberrypi\n");
    f.file("proc/uptime", "4321.00 4000.00\n");
    f.file("proc/loadavg", "0.10 0.05 0.01 1/120 999\n");
    f.file("proc/meminfo", proc_meminfo(4096));
    f.file("proc/stat", proc_stat(4));
    f.file("proc/net/dev", proc_net_dev());
    f.file(
        "proc/mounts",
        "/dev/mmcblk0p2 / ext4 rw 0 0\n/dev/mmcblk0p1 /boot vfat rw 0 0\n",
    );
    f.file(
        "proc/cpuinfo",
        "processor\t: 0
BogoMIPS\t: 108.00
Features\t: fp asimd evtstrm crc32 cpuid
CPU implementer\t: 0x41
CPU architecture: 8
CPU variant\t: 0x0
CPU part\t: 0xd08
CPU revision\t: 3
Hardware\t: BCM2711
Revision\t: c03111

processor\t: 1
BogoMIPS\t: 108.00
Features\t: fp asimd evtstrm crc32 cpuid
CPU implementer\t: 0x41
CPU architecture: 8
CPU variant\t: 0x0
CPU part\t: 0xd08
CPU revision\t: 3

processor\t: 2
BogoMIPS\t: 108.00
Features\t: fp asimd evtstrm crc32 cpuid
CPU implementer\t: 0x41
CPU architecture: 8
CPU variant\t: 0x0
CPU part\t: 0xd08
CPU revision\t: 3

processor\t: 3
BogoMIPS\t: 108.00
Features\t: fp asimd evtstrm crc32 cpuid
CPU implementer\t: 0x41
CPU architecture: 8
CPU variant\t: 0x0
CPU part\t: 0xd08
CPU revision\t: 3
",
    );

    // CPU sysfs
    f.file("sys/devices/system/cpu/online", "0-3\n");
    for i in 0..4u32 {
        let base = format!("sys/devices/system/cpu/cpu{i}");
        f.file(format!("{base}/topology/core_id"), i.to_string());
        f.file(format!("{base}/topology/physical_package_id"), "0");
        f.file(format!("{base}/cpufreq/scaling_cur_freq"), "1500000");
        f.file(format!("{base}/cpufreq/cpuinfo_min_freq"), "600000");
        f.file(format!("{base}/cpufreq/cpuinfo_max_freq"), "1500000");
        f.file(format!("{base}/cpufreq/scaling_driver"), "cpufreq-dt");
        f.file(format!("{base}/cpufreq/scaling_governor"), "ondemand");
        f.file(
            format!("{base}/cpufreq/scaling_available_governors"),
            "conservative ondemand powersave",
        );
    }

    // Device tree
    let dt = "sys/firmware/devicetree/base";
    f.file(format!("{dt}/model"), b"Raspberry Pi 4 Model B Rev 1.4\0");
    f.file(
        format!("{dt}/compatible"),
        b"raspberrypi,4-model-b\0brcm,bcm2711\0",
    );
    f.file(
        format!("{dt}/cpus/cpu@0/clock-frequency"),
        [0u8, 0, 0, 0, 0x59, 0x68, 0x2a, 0x00],
    );
    f.file(format!("{dt}/gpu@7ec00000/compatible"), b"brcm,2711-v3d\0");
    f.file(format!("{dt}/gpu@7ec00000/model"), b"V3D GPU\0");

    // Platform GPU device + DRM card
    let v3d = "sys/devices/platform/soc/7ec00000.v3d";
    f.dir(v3d);
    f.symlink(
        format!("{v3d}/of_node"),
        "../../../../firmware/devicetree/base/gpu@7ec00000",
    );
    f.symlink(format!("{v3d}/driver"), "/sys/bus/platform/drivers/v3d");
    f.dir("sys/class/drm/card0");
    f.symlink(
        "sys/class/drm/card0/device",
        "../../../devices/platform/soc/7ec00000.v3d",
    );
    f.dir("sys/class/drm/renderD128");
    f.symlink(
        "sys/class/drm/renderD128/device",
        "../../../devices/platform/soc/7ec00000.v3d",
    );
    f.file("sys/class/drm/card0-HDMI-A-1/status", "connected");
    f.file("sys/class/drm/card0-HDMI-A-1/edid", edid_block());

    // devfreq for the GPU
    f.file("sys/class/devfreq/v3d/name", "v3d");
    f.file("sys/class/devfreq/v3d/cur_freq", "500000000");
    f.file("sys/class/devfreq/v3d/max_freq", "500000000");

    // Sensors
    f.file("sys/class/hwmon/hwmon0/name", "cpu_thermal");
    f.file("sys/class/hwmon/hwmon0/temp1_input", "50000");
    f.file("sys/class/thermal/thermal_zone0/type", "cpu-thermal");
    f.file("sys/class/thermal/thermal_zone0/temp", "50000");
    f.file("sys/class/thermal/thermal_zone0/trip_point_0_temp", "85000");
    f.file(
        "sys/class/thermal/thermal_zone0/trip_point_0_type",
        "critical",
    );

    // Storage: SD card
    let mmc = "sys/block/mmcblk0";
    f.file(format!("{mmc}/size"), "62333952");
    f.file(format!("{mmc}/removable"), "1");
    f.file(format!("{mmc}/queue/rotational"), "0");
    f.file(format!("{mmc}/queue/logical_block_size"), "512");
    f.file(format!("{mmc}/stat"), block_stat());
    f.file(format!("{mmc}/device/type"), "SD");
    f.file(format!("{mmc}/device/name"), "SC64G");
    f.file(format!("{mmc}/device/manfid"), "0x000003");
    f.file(format!("{mmc}/mmcblk0p1/size"), "524288");
    f.file(format!("{mmc}/mmcblk0p2/size"), "61800000");

    // Network
    f.file("sys/class/net/eth0/address", "dc:a6:32:00:11:22");
    f.file("sys/class/net/eth0/type", "1");
    f.file("sys/class/net/eth0/mtu", "1500");
    f.file("sys/class/net/eth0/operstate", "up");
    f.file("sys/class/net/eth0/carrier", "1");
    f.file("sys/class/net/eth0/speed", "1000");
    f.file("sys/class/net/eth0/statistics/rx_bytes", "1000");
    f.file("sys/class/net/eth0/statistics/tx_bytes", "500");
    f.file("sys/class/net/eth0/statistics/rx_packets", "10");
    f.file("sys/class/net/eth0/statistics/tx_packets", "8");
    f.file("sys/class/net/wlan0/address", "dc:a6:32:00:33:44");
    f.file("sys/class/net/wlan0/type", "1");
    f.file("sys/class/net/wlan0/mtu", "1500");
    f.dir("sys/class/net/wlan0/wireless");
    f.dir("sys/class/net/wlan0/phy80211");
    f.file("sys/class/net/wlan0/statistics/rx_bytes", "2000");
    f.file("sys/class/net/wlan0/statistics/tx_bytes", "1000");
    f.file(
        "proc/net/wireless",
        "Inter-| sta-|   Quality        |   Discarded packets
 face | tus | link level noise |  nwid  crypt   frag  retry   misc | beacon | 22
 wlan0: 0000   60.  -50.  -256        0      0      0      0      0        0
",
    );

    // Bluetooth on UART
    f.file("sys/class/bluetooth/hci0/address", "dc:a6:32:00:55:66");
    f.file("sys/class/bluetooth/hci0/name", "hci0");

    f
}

#[test]
fn raspberry_pi_discovery() {
    let f = build_raspberry_pi();
    let engine = f.engine();
    let inventory = engine.discover().expect("discover");

    // Platform identification
    assert_eq!(inventory.system.raspberry_pi, Some(true));
    assert_eq!(
        inventory.system.device_tree_model.as_deref(),
        Some("Raspberry Pi 4 Model B Rev 1.4")
    );
    assert_eq!(inventory.system.soc.as_deref(), Some("Broadcom BCM2711"));
    assert!(inventory
        .system
        .device_tree_compatible
        .contains(&"brcm,bcm2711".to_string()));
    assert_eq!(inventory.system.os_id.as_deref(), Some("raspbian"));
    // No DMI on the Pi.
    assert!(inventory.motherboard.dmi.is_none());
    assert!(inventory.motherboard.smbios.is_none());

    // ARM CPU decoding
    assert_eq!(inventory.cpu.vendor.as_deref(), Some("ARM"));
    assert_eq!(inventory.cpu.implementer, Some(0x41));
    assert_eq!(inventory.cpu.part, Some(0xd08));
    assert_eq!(inventory.cpu.model.as_deref(), Some("ARM Cortex-A72"));
    assert_eq!(inventory.cpu.logical_threads, Some(4));
    assert_eq!(inventory.cpu.physical_cores, Some(4));
    assert_eq!(inventory.cpu.max_freq.value, Some(1500));
    assert_eq!(inventory.cpu.min_freq.value, Some(600));
    assert_eq!(inventory.cpu.hardware.as_deref(), Some("BCM2711"));
    assert!(inventory.cpu.flags.contains(&"asimd".to_string()));

    // Memory and storage
    assert_eq!(inventory.memory.total.value, Some(4096 * 1024 * 1024));
    assert_eq!(inventory.storage.devices.len(), 1);
    assert_eq!(inventory.storage.devices[0].kind, StorageKind::Mmc);
    assert!(inventory.storage.devices[0]
        .mount_points
        .contains(&"/".to_string()));

    // Broadcom GPU
    assert_eq!(inventory.gpus.len(), 1);
    let gpu = &inventory.gpus[0];
    assert_eq!(gpu.vendor, GpuVendor::Broadcom);
    assert_eq!(gpu.model.as_deref(), Some("Broadcom VideoCore VI"));
    assert_eq!(gpu.integrated, Some(true));
    assert!(gpu.backends.contains(&"v3d".to_string()));

    // Network
    assert_eq!(
        inventory
            .network
            .interfaces
            .iter()
            .find(|i| i.name == "wlan0")
            .unwrap()
            .kind,
        NetworkKind::Wifi
    );
    assert_eq!(inventory.network.wifi[0].signal.value, Some(-50.0));
    assert_eq!(inventory.network.bluetooth.len(), 1);

    // Sensors, no battery, no powercap
    assert_eq!(inventory.sensors.hwmon.len(), 1);
    assert_eq!(inventory.sensors.thermal_zones.len(), 1);
    assert!(inventory.power.supplies.is_empty());
    assert!(inventory.power.domains.is_empty());

    // Display over HDMI
    assert_eq!(inventory.motherboard.displays.len(), 1);
    assert_eq!(
        inventory.motherboard.displays[0].manufacturer.as_deref(),
        Some("Dell")
    );

    // JSON roundtrip
    let json = serde_json::to_string(&inventory).unwrap();
    let back: amo_hardware::models::inventory::Inventory = serde_json::from_str(&json).unwrap();
    assert_eq!(inventory, back);
}

#[test]
fn raspberry_pi_telemetry_and_read_only() {
    let f = build_raspberry_pi();
    let before = common::tree_fingerprint(f.base());
    let engine = f.engine();
    let snapshot = engine.collect().unwrap();
    assert!(!snapshot.cpu.cores.is_empty());
    assert_eq!(snapshot.cpu.cores[0].frequency.value, Some(1500));
    assert_eq!(snapshot.cpu.package_temperature.value, Some(50.0));
    assert!(snapshot.memory.total.value.unwrap() > 0);
    assert!(snapshot.sensors.iter().any(|s| s.chip == "cpu_thermal"));
    let gpu = snapshot
        .gpus
        .iter()
        .find(|g| g.vendor == GpuVendor::Broadcom)
        .unwrap();
    assert_eq!(gpu.vendor, GpuVendor::Broadcom);
    let after = common::tree_fingerprint(f.base());
    assert_eq!(before, after);
}

#[test]
fn arm_cpu_decoding_is_architecture_independent() {
    // The fixture is decoded identically on x86_64 and aarch64 hosts.
    let f = build_raspberry_pi();
    let inventory = f.engine().discover().unwrap();
    assert_eq!(inventory.cpu.vendor.as_deref(), Some("ARM"));
    assert_eq!(inventory.cpu.part, Some(0xd08));
}
