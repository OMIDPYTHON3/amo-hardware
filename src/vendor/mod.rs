//! Vendor identification tables.
//!
//! Small embedded tables cover the common vendors even on minimal systems
//! without `pci.ids`. When the full `pci.ids` / `usb.ids` databases are
//! installed they are parsed at runtime for complete device names.

pub mod arm;
pub mod pci;
pub mod usb;
