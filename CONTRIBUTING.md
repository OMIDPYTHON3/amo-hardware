# Contributing

Thanks for helping improve `amo-hardware`. The project is a read-only Linux
hardware detection library written entirely in Rust.

## Development setup

```sh
git clone https://github.com/OMIDPYTHON3/amo-hardware
cd amo-hardware
cargo build
cargo test
cargo check --target x86_64-unknown-linux-gnu   # cross-check
cargo check --target aarch64-unknown-linux-gnu
```

No system packages are required. Optional external tools (`lspci`, `iw`,
`smartctl`, `nvme`, `ethtool`, `vcgencmd`) are only used when an application
enables them.

## Rules

1. **Read-only.** Never add code that writes to the system. All filesystem
   access must go through `ReadOnlyRoot`; any new external command must be
   added to the allow-list in `src/exec.rs` with an exact argument shape.
   `tests/read_only_security.rs` scans production code for forbidden APIs.
2. **Never fabricate a value.** A metric that cannot be read must be
   `unsupported`, `unavailable`, `permission_denied`, `temporarily_unavailable`,
   `hardware_not_detected` or `error` with `value: None`.
3. **No panics on hardware input.** Use `Option`/`io::Result`, guard slices,
   bound loops over directory trees, and tolerate devices disappearing.
4. **No distribution-specific assumptions.** Use kernel ABIs, not distro
   configuration.
5. **No UI and no serialization layer.** The crate is a library returning native Rust types. The only binary is a human-readable text CLI.

## Adding a collector

1. Create `src/collectors/<category>.rs` with
   `collect_inventory(ctx: &Ctx) -> Category` and
   `collect_telemetry(ctx: &Ctx) -> CategoryTelemetry`.
2. Add the model types to `src/models/<category>.rs` and re-export through
   `models`.
3. Wire it into `engine::scan_inventory` / `collect_snapshot` and the
   `backend_capabilities` table.
4. Document each metric (source, unit, permission) in
   `HARDWARE_SUPPORT.md`.
5. Add parser unit tests with captured kernel text and an integration test
   with a mocked tree in `tests/`.

## Adding a GPU backend

1. Add `src/gpu/<vendor>.rs` with `enrich(ctx, card, device)` and
   `telemetry(ctx, device, telemetry)`.
2. Register it in `gpu::discover` / `gpu::collect_telemetry` and in the vendor
   capability list.
3. Probe every path; leave metrics unsupported when a file is absent.
4. Extend the vendor tests in `tests/gpu_vendor_backends.rs`.

## Adding a plugin

Plugins implement `HardwarePlugin` and depend only on the public plugin API.
See `examples/custom_plugin.rs`.

## Testing

- Unit tests live next to the code (`#[cfg(test)] mod tests`).
- Integration tests live in `tests/` and must not require physical hardware.
- Fixtures are built in temporary directories with explicit permissions
  (`tests/common/mod.rs`), so they behave the same under any umask.
- Run `cargo test` and `cargo clippy --all-targets` before submitting.

## Formatting

`cargo fmt` is the formatting authority. Documentation must be updated together
with the code: a metric is not "done" until `HARDWARE_SUPPORT.md` and `API.md`
describe it.

## Pull requests

- Keep changes focused.
- Include tests and documentation.
- State which hardware/interfaces were actually verified, and which were only
  exercised with mocks or not at all.
