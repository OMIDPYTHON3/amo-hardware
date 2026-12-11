//! Full mock x86_64 desktop: Intel CPU, NVIDIA GPU, NVMe + HDD, Ethernet,
//! Wi-Fi, Bluetooth, DMI/SMBIOS, hwmon, thermal zones, RAPL and an EDID display.
//!
//! The mock tree is a normal directory; no physical hardware is required. The
//! test verifies that one discovery pass populates every hardware category.

mod common;

use amo_hardware::models::ids::StorageKind;
use amo_hardware::models::metric::Availability;
use amo_hardware::models::network::NetworkKind;
use common::{
    block_stat, edid_block, proc_meminfo, proc_net_dev, proc_stat, smbios_entry_point,
    smbios_table, Fixture,
};
use std::os::unix::fs::PermissionsExt;

fn eth_stat(f: &Fixture, iface: &str, rx: u64, tx: u64) {
    f.file(
        format!("sys/class/net/{iface}/statistics/rx_bytes"),
        rx.to_string(),
    );
    f.file(
        format!("sys/class/net/{iface}/statistics/tx_bytes"),
        tx.to_string(),
    );
    f.file(
        format!("sys/class/net/{iface}/statistics/rx_packets"),
        "100",
    );
    f.file(format!("sys/class/net/{iface}/statistics/tx_packets"), "80");
    f.file(format!("sys/class/net/{iface}/statistics/rx_errors"), "2");
    f.file(format!("sys/class/net/{iface}/statistics/tx_errors"), "3");
    f.file(format!("sys/class/net/{iface}/statistics/rx_dropped"), "1");
    f.file(format!("sys/class/net/{iface}/statistics/tx_dropped"), "4");
}

fn build_desktop() -> Fixture {
    let f = Fixture::new();

    // ---- system / proc ----
    f.file(
        "etc/os-release",
        "NAME=\"Ubuntu\"\nID=ubuntu\nVERSION_ID=\"24.04\"\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\n",
    );
    f.file("proc/sys/kernel/osrelease", "6.8.0-45-generic\n");
    f.file("proc/sys/kernel/hostname", "desktop\n");
    f.file("proc/sys/kernel/random/boot_id", "1234-abcd\n");
    f.file(
        "proc/version",
        "Linux version 6.8.0-45-generic (buildd@lcy02) #45-Ubuntu SMP\n",
    );
    f.file("proc/uptime", "12345.67 9876.54\n");
    f.file("proc/loadavg", "0.50 0.40 0.30 2/500 12345\n");
    f.file(
        "proc/cmdline",
        "BOOT_IMAGE=/vmlinuz root=/dev/nvme0n1p2 ro quiet\n",
    );
    f.file(
        "proc/modules",
        "nvidia 123456 5 - Live 0x0000000000000000\nnvme 61440 3 - Live 0x0000000000000000\n",
    );
    f.file("proc/meminfo", proc_meminfo(32768));
    f.file("proc/stat", proc_stat(4));
    f.file("proc/net/dev", proc_net_dev());
    f.file("proc/mounts", "/dev/nvme0n1p2 / ext4 rw,relatime 0 0\n/dev/nvme0n1p1 /boot/efi vfat rw 0 0\nproc /proc proc rw 0 0\n");
    f.file("proc/asound/cards", " 0 [PCH            ]: HDA-Intel - HDA Intel PCH\n                      HDA Intel PCH at 0xf7f10000 irq 30\n");

    f.file(
        "proc/cpuinfo",
        "processor\t: 0
vendor_id\t: GenuineIntel
cpu family\t: 6
model\t\t: 158
model name\t: Intel(R) Core(TM) i7-8700 CPU @ 3.20GHz
stepping\t: 10
microcode\t: 0xea
cpu MHz\t\t: 3599.000
cache size\t: 12288 KB
physical id\t: 0
siblings\t: 4
core id\t\t: 0
cpu cores\t: 2
flags\t\t: fpu vme msr sse sse2 avx avx2 vmx

processor\t: 1
vendor_id\t: GenuineIntel
model name\t: Intel(R) Core(TM) i7-8700 CPU @ 3.20GHz
cpu MHz\t\t: 3599.000
physical id\t: 0
siblings\t: 4
core id\t\t: 0
cpu cores\t: 2
flags\t\t: fpu vme msr sse sse2 avx avx2 vmx

processor\t: 2
vendor_id\t: GenuineIntel
model name\t: Intel(R) Core(TM) i7-8700 CPU @ 3.20GHz
cpu MHz\t\t: 3599.000
physical id\t: 0
siblings\t: 4
core id\t\t: 1
cpu cores\t: 2
flags\t\t: fpu vme msr sse sse2

processor\t: 3
vendor_id\t: GenuineIntel
model name\t: Intel(R) Core(TM) i7-8700 CPU @ 3.20GHz
cpu MHz\t\t: 3599.000
physical id\t: 0
siblings\t: 4
core id\t\t: 1
cpu cores\t: 2
flags\t\t: fpu vme msr sse sse2
",
    );

    // ---- CPU sysfs ----
    f.file("sys/devices/system/cpu/online", "0-3\n");
    for i in 0..4u32 {
        let base = format!("sys/devices/system/cpu/cpu{i}");
        f.file(format!("{base}/topology/core_id"), (i / 2).to_string());
        f.file(format!("{base}/topology/physical_package_id"), "0");
        f.file(format!("{base}/topology/die_id"), "0");
        f.file(
            format!("{base}/topology/thread_siblings_list"),
            format!("{}", (i / 2) * 2),
        );
        f.file(format!("{base}/cpufreq/scaling_cur_freq"), "3599000");
        f.file(format!("{base}/cpufreq/cpuinfo_min_freq"), "800000");
        f.file(format!("{base}/cpufreq/cpuinfo_max_freq"), "4600000");
        f.file(format!("{base}/cpufreq/scaling_driver"), "intel_pstate");
        f.file(format!("{base}/cpufreq/scaling_governor"), "powersave");
        f.file(
            format!("{base}/cpufreq/scaling_available_governors"),
            "performance powersave",
        );
    }
    f.file(
        "sys/devices/system/cpu/cpu0/thermal_throttle/package_throttle_count",
        "3",
    );
    f.file(
        "sys/devices/system/cpu/cpu0/thermal_throttle/core_throttle_count",
        "5",
    );
    f.file(
        "sys/devices/system/cpu/cpu0/thermal_throttle/package_power_limit_count",
        "1",
    );
    f.file("sys/devices/system/cpu/cpufreq/boost", "1");
    f.file("sys/devices/system/cpu/intel_pstate/no_turbo", "0");
    for (index, (level, kind, size, shared)) in [
        (1u32, "Data", "32K", "0"),
        (1, "Instruction", "32K", "0"),
        (2, "Unified", "256K", "0-1"),
        (3, "Unified", "12M", "0-3"),
    ]
    .into_iter()
    .enumerate()
    {
        let base = format!("sys/devices/system/cpu/cpu0/cache/index{index}");
        f.file(format!("{base}/level"), level.to_string());
        f.file(format!("{base}/type"), kind);
        f.file(format!("{base}/size"), size);
        f.file(format!("{base}/shared_cpu_list"), shared);
        f.file(format!("{base}/ways_of_associativity"), "8");
        f.file(format!("{base}/coherency_line_size"), "64");
        f.file(format!("{base}/number_of_sets"), "64");
    }
    f.file("sys/devices/system/node/node0/cpulist", "0-3\n");
    f.file(
        "sys/devices/system/node/node0/meminfo",
        "Node 0 MemTotal: 33554432 kB\nNode 0 MemFree: 8388608 kB\n",
    );
    f.file("sys/devices/system/node/node0/distance", "10\n");

    // ---- DMI / SMBIOS ----
    let dmi = "sys/class/dmi/id";
    f.file(format!("{dmi}/bios_vendor"), "American Megatrends Inc.");
    f.file(format!("{dmi}/bios_version"), "1.2.3");
    f.file(format!("{dmi}/bios_date"), "03/14/2024");
    f.file(format!("{dmi}/board_vendor"), "ASUSTeK COMPUTER INC.");
    f.file(format!("{dmi}/board_name"), "ROG STRIX B550-F GAMING");
    f.file(format!("{dmi}/board_version"), "Rev X.0x");
    f.file(format!("{dmi}/sys_vendor"), "ASUSTeK COMPUTER INC.");
    f.file(format!("{dmi}/product_name"), "System Product Name");
    f.file(format!("{dmi}/product_family"), "ROG");
    f.file(format!("{dmi}/chassis_type"), "3");
    f.private_file("sys/firmware/dmi/tables/DMI", smbios_table());
    f.file(
        "sys/firmware/dmi/tables/smbios_entry_point",
        smbios_entry_point(3, 4),
    );

    // ---- hwmon / thermal / powercap ----
    f.file("sys/class/hwmon/hwmon0/name", "coretemp");
    f.file("sys/class/hwmon/hwmon0/temp1_input", "45000");
    f.file("sys/class/hwmon/hwmon0/temp1_label", "Package id 0");
    f.file("sys/class/hwmon/hwmon0/temp2_input", "44000");
    f.file("sys/class/hwmon/hwmon0/temp2_label", "Core 0");
    f.file("sys/class/hwmon/hwmon0/temp3_input", "43000");
    f.file("sys/class/hwmon/hwmon0/temp3_label", "Core 1");
    f.file("sys/class/hwmon/hwmon1/name", "nvme");
    f.file("sys/class/hwmon/hwmon1/temp1_input", "38000");
    f.file("sys/class/hwmon/hwmon1/temp1_max", "80000");
    f.file("sys/class/thermal/thermal_zone0/type", "x86_pkg_temp");
    f.file("sys/class/thermal/thermal_zone0/temp", "45000");
    f.file("sys/class/thermal/thermal_zone0/policy", "step_wise");
    f.file("sys/class/thermal/thermal_zone0/trip_point_0_temp", "85000");
    f.file(
        "sys/class/thermal/thermal_zone0/trip_point_0_type",
        "critical",
    );
    let rapl = "sys/class/powercap/intel-rapl:0";
    f.file(format!("{rapl}/name"), "package-0");
    f.file(format!("{rapl}/energy_uj"), "1000000");
    f.file(format!("{rapl}/max_energy_range_uj"), "262143328850");
    f.file(format!("{rapl}/constraint_0_power_limit_uw"), "65000000");
    f.file(format!("{rapl}/constraint_1_power_limit_uw"), "95000000");
    f.file(format!("{rapl}/constraint_0_max_power_uw"), "95000000");
    f.file(format!("{rapl}/constraint_0_name"), "long_term");
    f.file(format!("{rapl}/constraint_1_name"), "short_term");
    f.file("sys/class/power_supply/AC/type", "Mains");
    f.file("sys/class/power_supply/AC/online", "1");

    // ---- storage ----
    let nvme = "sys/block/nvme0n1";
    f.file(format!("{nvme}/size"), "976773168");
    f.file(format!("{nvme}/removable"), "0");
    f.file(format!("{nvme}/queue/rotational"), "0");
    f.file(format!("{nvme}/queue/logical_block_size"), "512");
    f.file(format!("{nvme}/queue/physical_block_size"), "4096");
    f.file(format!("{nvme}/stat"), block_stat());
    f.file(
        format!("{nvme}/device/model"),
        "Samsung SSD 970 EVO Plus 1TB",
    );
    f.file(format!("{nvme}/device/vendor"), "Samsung");
    f.file(format!("{nvme}/device/rev"), "2B2QEXM7");
    f.file(format!("{nvme}/device/serial"), "S4EWNX0R123456");
    f.file(format!("{nvme}/nvme0n1p1/size"), "1048576");
    f.file(format!("{nvme}/nvme0n1p2/size"), "975000000");
    let ctrl = "sys/class/nvme/nvme0";
    f.file(format!("{ctrl}/model"), "Samsung SSD 970 EVO Plus 1TB");
    f.file(format!("{ctrl}/serial"), "S4EWNX0R123456");
    f.file(format!("{ctrl}/firmware_rev"), "2B2QEXM7");
    f.file(format!("{ctrl}/state"), "live");
    f.file(format!("{ctrl}/transport"), "pcie");
    f.file(format!("{ctrl}/address"), "0000:01:00.0");
    f.file(format!("{ctrl}/queue_count"), "64");
    f.file(format!("{ctrl}/numa_node"), "0");
    f.file(
        format!("{ctrl}/subsysnqn"),
        "nqn.2014.08.org.nvmexpress:Samsung",
    );

    let sda = "sys/block/sda";
    f.file(format!("{sda}/size"), "1953525168");
    f.file(format!("{sda}/removable"), "0");
    f.file(format!("{sda}/queue/rotational"), "1");
    f.file(format!("{sda}/queue/logical_block_size"), "512");
    f.file(format!("{sda}/queue/physical_block_size"), "4096");
    f.file(format!("{sda}/stat"), block_stat());
    f.file(format!("{sda}/device/model"), "ST2000DM008-2FR102");
    f.file(format!("{sda}/device/vendor"), "ATA");
    f.file(format!("{sda}/device/rev"), "0001");
    f.file(format!("{sda}/device/serial"), "ZFL12345");

    // ---- PCI ----
    let pci = |addr: &str| format!("sys/bus/pci/devices/{addr}");
    f.file(format!("{}/vendor", pci("0000:00:00.0")), "0x1022");
    f.file(format!("{}/device", pci("0000:00:00.0")), "0x1480");
    f.file(format!("{}/class", pci("0000:00:00.0")), "0x060000");
    f.file(format!("{}/vendor", pci("0000:01:00.0")), "0x10de");
    f.file(format!("{}/device", pci("0000:01:00.0")), "0x2484");
    f.file(format!("{}/class", pci("0000:01:00.0")), "0x030000");
    f.file(
        format!("{}/subsystem_vendor", pci("0000:01:00.0")),
        "0x1043",
    );
    f.file(
        format!("{}/subsystem_device", pci("0000:01:00.0")),
        "0x87c1",
    );
    f.file(format!("{}/numa_node", pci("0000:01:00.0")), "0");
    f.file(format!("{}/irq", pci("0000:01:00.0")), "100");
    f.file(format!("{}/vendor", pci("0000:03:00.0")), "0x8086");
    f.file(format!("{}/device", pci("0000:03:00.0")), "0x1539");
    f.file(format!("{}/class", pci("0000:03:00.0")), "0x020000");
    f.file(format!("{}/vendor", pci("0000:05:00.0")), "0x8086");
    f.file(format!("{}/device", pci("0000:05:00.0")), "0xa1f0");
    f.file(format!("{}/class", pci("0000:05:00.0")), "0x040300");
    f.file(format!("{}/vendor", pci("0000:00:1f.2")), "0x8086");
    f.file(format!("{}/device", pci("0000:00:1f.2")), "0xa252");
    f.file(format!("{}/class", pci("0000:00:1f.2")), "0x010601");
    f.symlink(
        format!("{}/driver", pci("0000:01:00.0")),
        "/sys/bus/pci/drivers/nvidia",
    );
    f.symlink(
        format!("{}/driver", pci("0000:03:00.0")),
        "/sys/bus/pci/drivers/e1000e",
    );

    // ---- USB ----
    f.file("sys/bus/usb/devices/usb1/idVendor", "1d6b");
    f.file("sys/bus/usb/devices/usb1/idProduct", "0002");
    f.file("sys/bus/usb/devices/usb1/manufacturer", "Linux Foundation");
    f.file("sys/bus/usb/devices/usb1/product", "xHCI Host Controller");
    f.file("sys/bus/usb/devices/usb1/speed", "480");
    f.file("sys/bus/usb/devices/usb1/version", "2.00");
    f.file("sys/bus/usb/devices/usb1/busnum", "1");
    f.file("sys/bus/usb/devices/usb1/devnum", "1");
    f.file("sys/bus/usb/devices/usb1/bDeviceClass", "09");
    f.file("sys/bus/usb/devices/1-1/idVendor", "046d");
    f.file("sys/bus/usb/devices/1-1/idProduct", "c52b");
    f.file("sys/bus/usb/devices/1-1/manufacturer", "Logitech");
    f.file("sys/bus/usb/devices/1-1/product", "USB Receiver");
    f.file("sys/bus/usb/devices/1-1/serial", "ABC123");
    f.file("sys/bus/usb/devices/1-1/speed", "12");
    f.file("sys/bus/usb/devices/1-1/version", "2.00");
    f.file("sys/bus/usb/devices/1-1/busnum", "1");
    f.file("sys/bus/usb/devices/1-1/devnum", "2");
    f.file("sys/bus/usb/devices/1-1/bDeviceClass", "00");

    // ---- network ----
    f.file("sys/class/net/lo/address", "00:00:00:00:00:00");
    f.file("sys/class/net/lo/type", "772");
    f.file("sys/class/net/lo/mtu", "65536");
    f.file("sys/class/net/lo/operstate", "unknown");
    eth_stat(&f, "lo", 500, 500);

    f.file("sys/class/net/eth0/address", "aa:bb:cc:dd:ee:ff");
    f.file("sys/class/net/eth0/type", "1");
    f.file("sys/class/net/eth0/mtu", "1500");
    f.file("sys/class/net/eth0/operstate", "up");
    f.file("sys/class/net/eth0/carrier", "1");
    f.file("sys/class/net/eth0/speed", "1000");
    f.file("sys/class/net/eth0/duplex", "full");
    f.symlink(
        "sys/class/net/eth0/device",
        "../../../bus/pci/devices/0000:03:00.0",
    );
    eth_stat(&f, "eth0", 1_000_000, 500_000);

    f.file("sys/class/net/wlan0/address", "11:22:33:44:55:66");
    f.file("sys/class/net/wlan0/type", "1");
    f.file("sys/class/net/wlan0/mtu", "1500");
    f.file("sys/class/net/wlan0/operstate", "up");
    f.dir("sys/class/net/wlan0/wireless");
    f.dir("sys/class/net/wlan0/phy80211");
    eth_stat(&f, "wlan0", 2000, 1000);
    f.file(
        "proc/net/wireless",
        "Inter-| sta-|   Quality        |   Discarded packets
 face | tus | link level noise |  nwid  crypt   frag  retry   misc | beacon | 22
 wlan0: 0000   56.  -54.  -256        0      0      0      0      0        0
",
    );

    // ---- Bluetooth ----
    f.file("sys/class/bluetooth/hci0/address", "00:11:22:33:44:55");
    f.file("sys/class/bluetooth/hci0/name", "hci0");
    f.file("sys/class/bluetooth/hci0/manufacturer", "15");

    // ---- DRM + EDID ----
    f.dir("sys/class/drm/card0");
    f.symlink(
        "sys/class/drm/card0/device",
        "../../../bus/pci/devices/0000:01:00.0",
    );
    f.dir("sys/class/drm/renderD128");
    f.symlink(
        "sys/class/drm/renderD128/device",
        "../../../bus/pci/devices/0000:01:00.0",
    );
    let dev = "sys/bus/pci/devices/0000:01:00.0";
    f.file(format!("{dev}/current_link_speed"), "16.0 GT/s PCIe");
    f.file(format!("{dev}/current_link_width"), "16");
    f.file(format!("{dev}/max_link_speed"), "16.0 GT/s PCIe");
    f.file(format!("{dev}/max_link_width"), "16");
    f.file("sys/class/drm/card0-HDMI-A-1/status", "connected");
    f.file("sys/class/drm/card0-HDMI-A-1/edid", edid_block());
    f.file("sys/class/sound/card0/id", "PCH");

    f
}

#[test]
fn full_desktop_discovery() {
    let f = build_desktop();
    let engine = f.engine();
    let inventory = engine.discover().expect("discover");

    // System
    assert_eq!(inventory.system.os_id.as_deref(), Some("ubuntu"));
    assert_eq!(inventory.system.os_name.as_deref(), Some("Ubuntu"));
    assert_eq!(
        inventory.system.kernel_version.as_deref(),
        Some("6.8.0-45-generic")
    );
    assert_eq!(inventory.system.hostname.as_deref(), Some("desktop"));
    assert_eq!(inventory.system.architecture, std::env::consts::ARCH);
    assert!(inventory.system.uptime.value.unwrap() > 12000.0);

    // CPU
    assert_eq!(inventory.cpu.vendor.as_deref(), Some("Intel"));
    assert!(inventory
        .cpu
        .model
        .as_deref()
        .unwrap_or_default()
        .contains("i7-8700"));
    assert_eq!(inventory.cpu.logical_threads, Some(4));
    assert_eq!(inventory.cpu.physical_cores, Some(2));
    assert_eq!(inventory.cpu.sockets, Some(1));
    assert_eq!(inventory.cpu.max_freq.value, Some(4600));
    assert_eq!(inventory.cpu.min_freq.value, Some(800));
    assert_eq!(inventory.cpu.microcode.as_deref(), Some("0xea"));
    assert_eq!(inventory.cpu.caches.len(), 4);
    assert_eq!(
        inventory
            .cpu
            .caches
            .iter()
            .find(|c| c.level == 3)
            .unwrap()
            .size
            .value,
        Some(12 * 1024 * 1024)
    );
    assert_eq!(inventory.cpu.numa_nodes.len(), 1);
    assert!(inventory.cpu.flags.contains(&"avx2".to_string()));

    // Memory
    assert_eq!(inventory.memory.total.value, Some(32768 * 1024 * 1024));
    assert_eq!(inventory.memory.modules.len(), 2);
    assert_eq!(
        inventory.memory.modules[0].memory_type.as_deref(),
        Some("DDR4")
    );
    assert_eq!(
        inventory.memory.modules[0].size.value,
        Some(16 * 1024 * 1024 * 1024)
    );
    assert_eq!(inventory.memory.modules[0].speed.value, Some(3200));
    assert_eq!(inventory.memory.memory_type.as_deref(), Some("DDR4"));
    assert_eq!(inventory.memory.error_correction.as_deref(), Some("None"));
    assert_eq!(inventory.memory.numa.len(), 1);

    // Storage
    assert_eq!(inventory.storage.devices.len(), 2);
    let nvme = inventory
        .storage
        .devices
        .iter()
        .find(|d| d.name == "nvme0n1")
        .unwrap();
    assert_eq!(nvme.kind, StorageKind::Nvme);
    assert_eq!(nvme.capacity.value, Some(976773168 * 512));
    assert_eq!(nvme.model.as_deref(), Some("Samsung SSD 970 EVO Plus 1TB"));
    assert_eq!(
        nvme.nvme.as_ref().unwrap().transport.as_deref(),
        Some("pcie")
    );
    assert_eq!(nvme.partitions.len(), 2);
    assert!(nvme.mount_points.contains(&"/".to_string()));
    let sda = inventory
        .storage
        .devices
        .iter()
        .find(|d| d.name == "sda")
        .unwrap();
    assert_eq!(sda.kind, StorageKind::Hdd);
    assert!(inventory
        .storage
        .mounts
        .iter()
        .any(|m| m.mount_point == "/boot/efi"));

    // Network
    let eth0 = inventory
        .network
        .interfaces
        .iter()
        .find(|i| i.name == "eth0")
        .unwrap();
    assert_eq!(eth0.kind, NetworkKind::Ethernet);
    assert_eq!(eth0.mac.as_deref(), Some("aa:bb:cc:dd:ee:ff"));
    assert_eq!(eth0.link_speed.value, Some(1000));
    assert_eq!(eth0.pci_id.unwrap().vendor, 0x8086);
    let lo = inventory
        .network
        .interfaces
        .iter()
        .find(|i| i.name == "lo")
        .unwrap();
    assert_eq!(lo.kind, NetworkKind::Loopback);
    let wlan = inventory
        .network
        .interfaces
        .iter()
        .find(|i| i.name == "wlan0")
        .unwrap();
    assert_eq!(wlan.kind, NetworkKind::Wifi);
    assert!(inventory
        .network
        .wifi
        .iter()
        .any(|w| w.name == "wlan0" && w.signal.value == Some(-54.0)));
    assert_eq!(inventory.network.bluetooth.len(), 1);

    // Motherboard / firmware / buses / display / audio
    let dmi = inventory.motherboard.dmi.as_ref().unwrap();
    assert_eq!(dmi.board_vendor.as_deref(), Some("ASUSTeK COMPUTER INC."));
    assert_eq!(dmi.board_name.as_deref(), Some("ROG STRIX B550-F GAMING"));
    let smbios = inventory.motherboard.smbios.as_ref().unwrap();
    assert_eq!(smbios.version.as_deref(), Some("3.4"));
    assert_eq!(smbios.memory_devices.len(), 2);
    assert_eq!(smbios.processors.len(), 1);
    assert_eq!(inventory.motherboard.pci_devices.len(), 5);
    assert_eq!(inventory.motherboard.usb_devices.len(), 2);
    assert_eq!(inventory.motherboard.displays.len(), 1);
    let display = &inventory.motherboard.displays[0];
    assert_eq!(display.status.as_deref(), Some("connected"));
    assert_eq!(display.manufacturer.as_deref(), Some("Dell"));
    assert_eq!(display.model.as_deref(), Some("DELL U2419H"));
    assert!(display
        .preferred_mode
        .as_deref()
        .unwrap()
        .starts_with("1920x1080"));
    assert_eq!(inventory.motherboard.audio_devices.len(), 1);
    assert_eq!(
        inventory
            .motherboard
            .chipset
            .as_ref()
            .unwrap()
            .pci_id
            .unwrap()
            .vendor,
        0x1022
    );

    // Sensors / power
    assert_eq!(inventory.sensors.hwmon.len(), 2);
    assert_eq!(inventory.sensors.thermal_zones.len(), 1);
    assert_eq!(inventory.power.domains.len(), 1);
    assert_eq!(inventory.power.supplies.len(), 1);

    // GPU: NVIDIA card discovered through DRM (NVML is unavailable in CI).
    assert_eq!(inventory.gpus.len(), 1);
    let gpu = &inventory.gpus[0];
    assert_eq!(gpu.vendor, amo_hardware::models::ids::GpuVendor::Nvidia);
    assert_eq!(gpu.pci_address.as_deref(), Some("0000:01:00.0"));
    assert_eq!(gpu.driver.as_deref(), Some("nvidia"));
    let pcie = gpu.pcie.as_ref().unwrap();
    assert_eq!(pcie.generation.value, Some(4));
    assert_eq!(pcie.width.value, Some(16));

    // Capabilities include mock interfaces.
    assert!(inventory.capabilities.interface("sys.hwmon").is_available());
    assert!(inventory
        .capabilities
        .interface("proc.cpuinfo")
        .is_available());
}

#[test]
fn desktop_telemetry_and_rates() {
    let f = build_desktop();
    let engine = f.engine();
    let first = engine.collect().expect("first snapshot");
    // CPU usage requires two /proc/stat samples; the collector takes a short
    // second sample itself, so a value may be present if time advanced.
    assert!(!first.cpu.cores.is_empty());
    assert_eq!(first.cpu.cores[0].frequency.value, Some(3599));
    assert_eq!(first.cpu.package_temperature.value, Some(45.0));
    assert_eq!(first.cpu.pl1.value, Some(65.0));
    assert_eq!(first.cpu.pl2.value, Some(95.0));
    assert_eq!(first.memory.total.value, Some(32768 * 1024 * 1024));
    assert!(first.memory.used.value.unwrap() > 0);
    assert_eq!(first.memory.swap_total.value, Some(2048 * 1024 * 1024));
    assert_eq!(first.sensors.len(), 5); // 4 hwmon inputs + 1 thermal zone

    // Advance the /proc/stat counters: the second snapshot must now report a
    // real per-core and aggregate utilization.
    f.file(
        "proc/stat",
        "cpu  800 0 400 3600 200 0 0 0 0 0\ncpu0 200 0 100 900 50 0 0 0 0 0\ncpu1 200 0 100 900 50 0 0 0 0 0\ncpu2 200 0 100 900 50 0 0 0 0 0\ncpu3 200 0 100 900 50 0 0 0 0 0\n",
    );
    let second = engine.collect().expect("second snapshot");
    assert!(
        second.cpu.usage.is_available(),
        "aggregate usage after counter change"
    );
    assert!(
        second.cpu.cores.iter().all(|c| c.usage.is_available()),
        "per-core usage"
    );
    // Counters did not change in the fixture: the derived rate is a real 0.
    let eth0 = second.network.iter().find(|n| n.name == "eth0").unwrap();
    assert_eq!(eth0.download_rate.availability, Availability::Supported);
    assert_eq!(eth0.download_rate.value, Some(0.0));
    let nvme = second.storage.iter().find(|s| s.name == "nvme0n1").unwrap();
    assert_eq!(nvme.read_iops.availability, Availability::Supported);
    // Latency is an average since boot and is available even on the first call.
    assert_eq!(nvme.read_latency.value, Some(5.0));
}

#[test]
fn inventory_json_roundtrip() {
    let f = build_desktop();
    let engine = f.engine();
    let inventory = engine.discover().unwrap();
    let json = serde_json::to_string(&inventory).unwrap();
    let back: amo_hardware::models::inventory::Inventory = serde_json::from_str(&json).unwrap();
    assert_eq!(inventory, back);
    assert_eq!(back.schema_version, "amo-hardware/inventory/v1");

    let snapshot = engine.collect().unwrap();
    let json = serde_json::to_string(&snapshot).unwrap();
    let back: amo_hardware::models::telemetry::Snapshot = serde_json::from_str(&json).unwrap();
    assert_eq!(snapshot, back);
    assert_eq!(back.schema_version, "amo-hardware/snapshot/v1");
}

#[test]
fn discovery_is_read_only() {
    let f = build_desktop();
    // Make one file root-only so the elevated policy is exercised too.
    let before = common::tree_fingerprint(f.base());
    let engine = f.engine();
    let _ = engine.discover().unwrap();
    let _ = engine.collect().unwrap();
    let _ = engine.collect().unwrap();
    let after = common::tree_fingerprint(f.base());
    assert_eq!(
        before, after,
        "hardware discovery must not modify the filesystem"
    );
    // Sanity: the fixture really is a directory tree.
    let meta = std::fs::metadata(f.base()).unwrap();
    assert!(meta.is_dir());
    assert_eq!(meta.permissions().mode() & 0o777, 0o755);
}
