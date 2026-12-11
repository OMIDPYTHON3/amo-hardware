//! GPU vendor backend tests on mocked sysfs trees:
//! AMD (amdgpu + KFD), Qualcomm (KGSL) and ARM Mali (devfreq).

mod common;

use amo_hardware::models::ids::GpuVendor;
use common::{block_stat, proc_meminfo, proc_stat, Fixture};

fn minimal_proc(f: &Fixture, cpuinfo: &str, cpus: usize) {
    f.file("proc/cpuinfo", cpuinfo);
    f.file("proc/stat", proc_stat(cpus));
    f.file("proc/meminfo", proc_meminfo(8192));
    f.file("proc/mounts", "/dev/sda1 / ext4 rw 0 0\n");
    f.file("proc/uptime", "1000.0 900.0\n");
    f.dir("sys/devices/system/cpu");
    f.file("sys/devices/system/cpu/online", format!("0-{}", cpus - 1));
}

fn platform_gpu_card(f: &Fixture, node: &str, compatible: &str, driver: &str) -> String {
    let dt_node = format!("sys/firmware/devicetree/base/{node}");
    f.file(format!("{dt_node}/compatible"), format!("{compatible}\0"));
    let dev = format!("sys/devices/platform/soc/{node}");
    f.dir(&dev);
    f.symlink(
        format!("{dev}/of_node"),
        format!("../../../../firmware/devicetree/base/{node}"),
    );
    f.symlink(
        format!("{dev}/driver"),
        format!("/sys/bus/platform/drivers/{driver}"),
    );
    let rel = dev.strip_prefix("sys/").unwrap();
    f.dir("sys/class/drm/card0");
    f.symlink("sys/class/drm/card0/device", format!("../../../{rel}"));
    f.dir("sys/class/drm/renderD128");
    f.symlink("sys/class/drm/renderD128/device", format!("../../../{rel}"));
    dev
}

#[test]
fn amd_amdgpu_and_kfd() {
    let f = Fixture::new();
    minimal_proc(
        &f,
        "processor\t: 0
vendor_id\t: AuthenticAMD
model name\t: AMD Ryzen 7 5800X 8-Core Processor
cpu family\t: 25
model\t\t: 33
stepping\t: 0
cpu MHz\t\t: 3800.000
flags\t\t: fpu sse sse2 avx avx2 svm

processor\t: 1
vendor_id\t: AuthenticAMD
model name\t: AMD Ryzen 7 5800X 8-Core Processor
cpu MHz\t\t: 3800.000
",
        2,
    );
    f.file(
        "sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_min_freq",
        "2200000",
    );
    f.file(
        "sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq",
        "4800000",
    );
    f.file(
        "sys/devices/system/cpu/cpu0/cpufreq/scaling_driver",
        "amd-pstate",
    );

    // RAPL package domain (powercap is named intel-rapl even on AMD)
    let rapl = "sys/class/powercap/intel-rapl:0";
    f.file(format!("{rapl}/name"), "package-0");
    f.file(format!("{rapl}/energy_uj"), "5000000");
    f.file(format!("{rapl}/max_energy_range_uj"), "262143328850");
    f.file(format!("{rapl}/constraint_0_power_limit_uw"), "142000000");
    f.file(format!("{rapl}/constraint_1_power_limit_uw"), "200000000");

    // Block device
    f.file("sys/block/nvme0n1/size", "976773168");
    f.file("sys/block/nvme0n1/queue/rotational", "0");
    f.file("sys/block/nvme0n1/stat", block_stat());
    f.file("sys/block/nvme0n1/device/model", "WD Black SN850X");

    // AMD GPU on PCI
    let dev = "sys/bus/pci/devices/0000:0c:00.0";
    f.file(format!("{dev}/vendor"), "0x1002");
    f.file(format!("{dev}/device"), "0x73bf");
    f.file(format!("{dev}/class"), "0x030000");
    f.symlink(format!("{dev}/driver"), "/sys/bus/pci/drivers/amdgpu");
    f.file(format!("{dev}/mem_info_vram_total"), "17163091968");
    f.file(format!("{dev}/mem_info_vram_used"), "1234567890");
    f.file(format!("{dev}/mem_info_gtt_total"), "8589934592");
    f.file(format!("{dev}/gpu_busy_percent"), "45");
    f.file(format!("{dev}/mem_busy_percent"), "20");
    f.file(format!("{dev}/pp_dpm_sclk"), "0: 500Mhz\n1: 2100Mhz *\n");
    f.file(format!("{dev}/pp_dpm_mclk"), "0: 500Mhz *\n1: 1000Mhz\n");
    f.file(format!("{dev}/power_dpm_state"), "performance");
    f.file(format!("{dev}/vbios_version"), "113-68X3BMD1-D01");
    f.file(format!("{dev}/product_name"), "Navi 21 [Radeon RX 6800 XT]");
    f.file(format!("{dev}/hwmon/hwmon0/temp1_input"), "60000");
    f.file(format!("{dev}/hwmon/hwmon0/power1_average"), "150000000");
    f.file(format!("{dev}/hwmon/hwmon0/fan1_input"), "1200");
    f.file(format!("{dev}/hwmon/hwmon0/power1_cap"), "250000000");
    f.file("sys/module/amdgpu/version", "6.8.0");

    f.dir("sys/class/drm/card0");
    f.symlink(
        "sys/class/drm/card0/device",
        "../../../bus/pci/devices/0000:0c:00.0",
    );
    f.dir("sys/class/drm/renderD128");
    f.symlink(
        "sys/class/drm/renderD128/device",
        "../../../bus/pci/devices/0000:0c:00.0",
    );
    f.file(
        "sys/class/kfd/kfd/topology/nodes/0/properties",
        "gfx_target_version 100300\ndrm_render_minor 128\nsimd_count 120\n",
    );

    let engine = f.engine();
    let inventory = engine.discover().unwrap();
    assert_eq!(inventory.cpu.vendor.as_deref(), Some("AMD"));
    assert!(inventory
        .cpu
        .model
        .as_deref()
        .unwrap()
        .contains("Ryzen 7 5800X"));
    assert_eq!(inventory.cpu.family, Some(25));

    assert_eq!(inventory.gpus.len(), 1);
    let gpu = &inventory.gpus[0];
    assert_eq!(gpu.vendor, GpuVendor::Amd);
    assert_eq!(
        gpu.architecture.as_deref(),
        Some("gfx1030 RDNA 2 (Navi 21)")
    );
    assert_eq!(gpu.vram_total.value, Some(17163091968));
    assert_eq!(gpu.integrated, Some(false));
    assert!(gpu.backends.contains(&"kfd".to_string()));
    assert_eq!(gpu.driver_version.as_deref(), Some("6.8.0"));
    assert_eq!(gpu.vbios_version.as_deref(), Some("113-68X3BMD1-D01"));

    let snapshot = engine.collect().unwrap();
    let t = &snapshot.gpus[0];
    assert_eq!(t.utilization.value, Some(45.0));
    assert_eq!(t.memory_utilization.value, Some(20.0));
    assert_eq!(t.core_clock.value, Some(2100));
    assert_eq!(t.memory_clock.value, Some(500));
    assert_eq!(t.temperature.value, Some(60.0));
    assert_eq!(t.power.value, Some(150.0));
    assert_eq!(t.fan_rpm.value, Some(1200));
    assert_eq!(t.power_limit.value, Some(250.0));
    assert_eq!(t.performance_state.value.as_deref(), Some("performance"));
    assert_eq!(t.vram_used.value, Some(1234567890));

    assert_eq!(snapshot.cpu.pl1.value, Some(142.0));
    assert_eq!(snapshot.cpu.pl2.value, Some(200.0));
}

#[test]
fn qualcomm_adreno_kgsl() {
    let f = Fixture::new();
    minimal_proc(
        &f,
        "processor\t: 0
Features\t: fp asimd evtstrm aes pmull sha1 sha2 crc32
CPU implementer\t: 0x51
CPU architecture: 8
CPU variant\t: 0x0
CPU part\t: 0x800
CPU revision\t: 0
Hardware\t: Qualcomm Technologies, Inc SM8250

processor\t: 1
CPU implementer\t: 0x51
CPU part\t: 0x800
",
        2,
    );
    f.file(
        "sys/firmware/devicetree/base/model",
        b"Qualcomm Technologies, Inc. QRD SM8250\0",
    );
    f.file(
        "sys/firmware/devicetree/base/compatible",
        b"qcom,qrd\0qcom,sm8250\0",
    );
    platform_gpu_card(&f, "gpu@3d00000", "qcom,adreno-650.0", "msm");
    f.file("sys/class/drm/card0-HDMI-A-1/status", "disconnected");

    let kgsl = "sys/class/kgsl/kgsl-3d0";
    f.file(format!("{kgsl}/gpu_model"), "Adreno 650");
    f.file(format!("{kgsl}/gpu_busy_percentage"), "12 %");
    f.file(format!("{kgsl}/devfreq/cur_freq"), "500000000");
    f.file(format!("{kgsl}/devfreq/max_freq"), "670000000");
    f.file(format!("{kgsl}/temp"), "45000");
    f.file("sys/module/msm/version", "6.1.0");

    let engine = f.engine();
    let inventory = engine.discover().unwrap();
    assert_eq!(inventory.cpu.vendor.as_deref(), Some("Qualcomm"));
    assert_eq!(
        inventory.system.soc.as_deref(),
        Some("Qualcomm Snapdragon 865 (SM8250)")
    );
    assert_eq!(inventory.gpus.len(), 1);
    let gpu = &inventory.gpus[0];
    assert_eq!(gpu.vendor, GpuVendor::Qualcomm);
    assert_eq!(gpu.model.as_deref(), Some("Adreno 650"));
    assert_eq!(gpu.integrated, Some(true));
    assert_eq!(gpu.driver.as_deref(), Some("msm"));

    let snapshot = engine.collect().unwrap();
    let t = &snapshot.gpus[0];
    assert_eq!(t.utilization.value, Some(12.0));
    assert_eq!(t.core_clock.value, Some(500));
}

#[test]
fn arm_mali_devfreq() {
    let f = Fixture::new();
    minimal_proc(
        &f,
        "processor\t: 0
Features\t: fp asimd
CPU implementer\t: 0x41
CPU part\t: 0xd4d
CPU revision\t: 0

processor\t: 1
CPU implementer\t: 0x41
CPU part\t: 0xd4d
",
        2,
    );
    platform_gpu_card(&f, "gpu@ff000000", "arm,mali-g710", "mali");
    f.file("sys/class/devfreq/ff000000.gpu/name", "ff000000.gpu");
    f.file("sys/class/devfreq/ff000000.gpu/cur_freq", "800000000");
    f.file("sys/class/devfreq/ff000000.gpu/max_freq", "1000000000");
    f.file("sys/class/devfreq/ff000000.gpu/governor", "simple_ondemand");

    let engine = f.engine();
    let inventory = engine.discover().unwrap();
    assert_eq!(inventory.cpu.model.as_deref(), Some("ARM Cortex-A715"));
    let gpu = &inventory.gpus[0];
    assert_eq!(gpu.vendor, GpuVendor::Arm);
    assert_eq!(gpu.model.as_deref(), Some("ARM Mali-G710"));
    assert_eq!(gpu.integrated, Some(true));

    let snapshot = engine.collect().unwrap();
    assert_eq!(snapshot.gpus[0].core_clock.value, Some(800));
    // Utilization is not exposed by the fixture driver: never fabricated.
    assert!(!snapshot.gpus[0].utilization.is_available());
}
