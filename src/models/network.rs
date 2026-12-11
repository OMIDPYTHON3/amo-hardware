//! Network inventory and telemetry models.

use crate::models::ids::{PciId, UsbId};
use crate::models::metric::Metric;
use serde::{Deserialize, Serialize};

/// Interface class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkKind {
    /// Wired Ethernet.
    Ethernet,
    /// Wi-Fi.
    Wifi,
    /// Loopback.
    Loopback,
    /// Virtual (bridge, veth, tun, docker, wireguard, ...).
    Virtual,
    /// Cellular modem.
    Cellular,
    /// Not classified.
    Unknown,
}

/// One network interface.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkInterface {
    /// Interface name.
    pub name: String,
    /// Interface class.
    pub kind: NetworkKind,
    /// MAC address.
    pub mac: Option<String>,
    /// Kernel driver.
    pub driver: Option<String>,
    /// PCI vendor/device ids when on PCI.
    pub pci_id: Option<PciId>,
    /// USB ids when on USB.
    pub usb_id: Option<UsbId>,
    /// Vendor name.
    pub vendor: Option<String>,
    /// Model / product name.
    pub model: Option<String>,
    /// Virtual interface (no physical device).
    pub virtual_interface: bool,
    /// MTU.
    pub mtu: Option<u64>,
    /// Operational state (`up`, `down`, ...).
    pub oper_state: Option<String>,
    /// Carrier present.
    pub carrier: Option<bool>,
    /// Link speed.
    pub link_speed: Metric<u64>,
    /// Duplex (`full`/`half`).
    pub duplex: Option<String>,
    /// Wireless interface.
    pub wireless: bool,
}

/// Wi-Fi specific information.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WifiInterface {
    /// Interface name.
    pub name: String,
    /// Physical device name (`phy0`).
    pub phy: Option<String>,
    /// Signal level.
    pub signal: Metric<f64>,
    /// Link quality.
    pub link_quality: Metric<f64>,
    /// SSID (requires `iw` or nl80211; usually unavailable).
    pub ssid: Metric<String>,
    /// Bitrate.
    pub bitrate: Metric<f64>,
}

/// Bluetooth controller.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BluetoothController {
    /// HCI name (`hci0`).
    pub name: String,
    /// Bluetooth address.
    pub address: Option<String>,
    /// Controller name.
    pub controller_name: Option<String>,
    /// Manufacturer id/name when known.
    pub manufacturer: Option<String>,
    /// Kernel driver.
    pub driver: Option<String>,
    /// USB ids when connected over USB.
    pub usb_id: Option<UsbId>,
    /// HCI version.
    pub hci_version: Option<String>,
}

/// Network inventory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkInventory {
    /// Interfaces.
    pub interfaces: Vec<NetworkInterface>,
    /// Wi-Fi details.
    pub wifi: Vec<WifiInterface>,
    /// Bluetooth controllers.
    pub bluetooth: Vec<BluetoothController>,
}

/// Live network telemetry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkTelemetry {
    /// Interface name.
    pub name: String,
    /// Interface class.
    pub kind: NetworkKind,
    /// Cumulative received bytes.
    pub rx_bytes: Metric<u64>,
    /// Cumulative transmitted bytes.
    pub tx_bytes: Metric<u64>,
    /// Received packets.
    pub rx_packets: Metric<u64>,
    /// Transmitted packets.
    pub tx_packets: Metric<u64>,
    /// Receive errors.
    pub rx_errors: Metric<u64>,
    /// Transmit errors.
    pub tx_errors: Metric<u64>,
    /// Receive drops.
    pub rx_dropped: Metric<u64>,
    /// Transmit drops.
    pub tx_dropped: Metric<u64>,
    /// Download rate (rate, when a previous sample exists).
    pub download_rate: Metric<f64>,
    /// Upload rate.
    pub upload_rate: Metric<f64>,
    /// Received packets per second.
    pub rx_pps: Metric<f64>,
    /// Transmitted packets per second.
    pub tx_pps: Metric<f64>,
    /// Wi-Fi signal.
    pub signal: Metric<f64>,
    /// Wi-Fi link quality.
    pub link_quality: Metric<f64>,
    /// TCP latency (optional probe).
    pub latency: Metric<f64>,
    /// Packet loss percentage (optional probe).
    pub packet_loss: Metric<f64>,
}
