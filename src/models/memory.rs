//! Memory inventory and telemetry models.

use crate::models::metric::{Metric, Source};
use serde::{Deserialize, Serialize};

/// A physical memory module (DIMM / soldered package).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryModule {
    /// SMBIOS locator (e.g. `DIMM_A1`).
    pub locator: Option<String>,
    /// Bank locator.
    pub bank: Option<String>,
    /// Manufacturer.
    pub manufacturer: Option<String>,
    /// Part number.
    pub part_number: Option<String>,
    /// Serial number.
    pub serial: Option<String>,
    /// Capacity.
    pub size: Metric<u64>,
    /// Configured speed in MT/s.
    pub speed: Metric<u64>,
    /// Rated speed in MT/s.
    pub rated_speed: Metric<u64>,
    /// Memory type (`DDR4`, `DDR5`, `LPDDR4X`, `HBM2`, ...).
    pub memory_type: Option<String>,
    /// Form factor (`DIMM`, `SODIMM`, `Row of chips`, ...).
    pub form_factor: Option<String>,
    /// Rank.
    pub rank: Option<u32>,
    /// Configured voltage.
    pub voltage: Metric<f64>,
    /// Where the data came from.
    pub source: Source,
}

/// NUMA memory distribution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NumaMemory {
    /// Node id.
    pub node: u32,
    /// Total memory.
    pub total: Metric<u64>,
    /// Free memory.
    pub free: Metric<u64>,
}

/// Static memory inventory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryInventory {
    /// Installed RAM.
    pub total: Metric<u64>,
    /// Physical modules, when SMBIOS/EDAC exposes them.
    pub modules: Vec<MemoryModule>,
    /// Dominant memory type.
    pub memory_type: Option<String>,
    /// Error correction (`None`, `ECC`, ...).
    pub error_correction: Option<String>,
    /// Number of memory channels, when known.
    pub channels: Option<u32>,
    /// Per-NUMA-node memory.
    pub numa: Vec<NumaMemory>,
    /// Swap total.
    pub swap_total: Metric<u64>,
}

/// Live memory telemetry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryTelemetry {
    /// Installed RAM.
    pub total: Metric<u64>,
    /// Used RAM (total - available).
    pub used: Metric<u64>,
    /// Available RAM (estimate of memory usable without swapping).
    pub available: Metric<u64>,
    /// Free RAM.
    pub free: Metric<u64>,
    /// Buffers.
    pub buffers: Metric<u64>,
    /// Page cache.
    pub cached: Metric<u64>,
    /// Shared memory.
    pub shared: Metric<u64>,
    /// Slab allocations.
    pub slab: Metric<u64>,
    /// Dirty pages.
    pub dirty: Metric<u64>,
    /// Swap total.
    pub swap_total: Metric<u64>,
    /// Swap used.
    pub swap_used: Metric<u64>,
    /// Swap free.
    pub swap_free: Metric<u64>,
    /// Committed address space.
    pub committed: Metric<u64>,
}
