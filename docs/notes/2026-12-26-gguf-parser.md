# GGUF parser notes — 2026-12-26

Wrote `crates/gguf` from the ggml `docs/gguf.md` spec. Things worth remembering.

## Format surprises

- The header magic is checked byte-by-byte (`G` `G` `U` `F`), not as a
  u32, because gguf.md explicitly warns about endianness cancelling out.
- Version must be exactly 3. v1/v2 exist historically (v2 widened counts
  from u32 to u64) but the current spec layout is v3 only, so anything else
  is rejected.
- gguf.md says big-endian files exist but there is no way to detect them.
  The spec says to assume little-endian, so the parser only reads
  little-endian.
- `general.alignment` may be written as u32 or u64 (gguf.md recommends
  readers support both) and defaults to 32 when absent. It must be a
  multiple of 8.
- Tensor `offset` is relative to the start of the tensor data section, not
  to the start of the file. The data section starts after header +
  metadata + tensor infos, padded with 0x00 to the alignment boundary.
- The format stores no per-tensor length, so `tensor_data` returns the
  slice from the tensor offset to end of file.
- Tensor data type codes come from `enum ggml_type`, which "gains new
  values over time" — the parser keeps unknown codes as opaque u32 instead
  of rejecting them.

## Decisions

- Unknown metadata value types are rejected, not skipped: an unknown tag
  has no defined width, so it cannot be safely skipped over.
- A BOOL byte other than 0 or 1 is rejected (gguf.md calls it invalid).
- `core::io::Read` is still unstable on the pinned stable toolchain
  (1.98.1), so the crate defines a minimal `Read` trait mirroring it. It
  becomes an alias once `core_io` stabilises.

## Verification

- `cargo test -p gguf`: 15 tests pass.
- `cargo build` (workspace): green.
- `cargo build -p gguf --release --target x86_64-unknown-uefi`: green
  (proves genuine no_std compatibility).
- `cargo clippy -p gguf --all-targets -- -D warnings`: clean.