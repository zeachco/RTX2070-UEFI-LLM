# 2026-12-27 — Phase 1 increment 2: allocator smoke test

Task: specs/010-boot.md increment 2. Prove the memory allocator survives
heavy use, on the QEMU test path.

## What was built

- `allocator_smoke_test` in the boot app: allocate 32 blocks of 1 MiB
  through the global (UEFI pool) allocator, fill each with a pattern,
  verify every byte, then free them all. The outcome is logged.
- `scripts/test-boot.sh` now also checks for that log line.

## What was learned

- The `uefi` crate's `global_allocator` feature already wires the UEFI pool
  allocator in, so `Vec` works out of the box. The smoke test only proves
  it, it does not add an allocator.
- In a `no_std` crate, `Vec` needs `extern crate alloc;` plus
  `use alloc::vec::Vec;`, and the fill macro is written `alloc::vec![...]`.
- 32 x 1 MiB alloc/fill/verify/free runs in well under a second in QEMU, so
  the smoke test stays fast.

## Result

QEMU test passes: banner line, allocator line, clean shutdown (exit 0).