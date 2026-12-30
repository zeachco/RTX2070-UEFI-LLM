//! The WPR2 framebuffer carve and the GSP firmware WPR metadata block.
//!
//! All values and layouts come from the sources cited in
//! `docs/gsp-boot-sequence.md`: the nova-core framebuffer range chain
//! (`drivers/gpu/nova-core/fb.rs`, `FbRanges::new`), the TU102 HAL
//! (`fb/hal/tu102.rs`), the heap formula (`gsp/fw.rs` with the r570_144
//! bindings) and the metadata struct (`gsp_fw_wpr_meta.h`, exactly 256
//! bytes). This module is pure arithmetic so it can be unit-tested on the
//! host; the boot app only feeds it register values and image sizes.

/// One mebibyte.
pub const MIB: u64 = 1 << 20;
/// One gibibyte.
pub const GIB: u64 = 1 << 30;
/// FRTS region size on TU102 (`kgspGetFrtsSize_TU102`, hard-coded).
pub const FRTS_SIZE: u64 = MIB;
/// Non-WPR heap size on TU102 (`fb/hal/tu102.rs`).
pub const NON_WPR_HEAP_SIZE: u64 = MIB;
/// PMU reserved memory on TU102 (`fb/hal/tu102.rs`).
pub const PMU_RESERVED_SIZE: u32 = 0;
/// Metadata block size (`ct_assert(sizeof(*pWprMeta) == 256)`).
pub const META_SIZE: usize = 256;
/// Metadata magic (`GSP_FW_WPR_META_MAGIC`).
pub const META_MAGIC: u64 = 0xdc3aae21371a60b3;
/// Metadata revision (`GSP_FW_WPR_META_REVISION`).
pub const META_REVISION: u64 = 1;

const K128: u64 = 128 * 1024;
const K4: u64 = 4 * 1024;
const K64: u64 = 64 * 1024;
const HEAP_BASE_RM: u64 = 8 * MIB;
const HEAP_CLIENT: u64 = 96 * MIB;
const HEAP_PER_GB: u64 = 96 * 1024;
const HEAP_MIN: u64 = 64 * MIB;
const HEAP_MAX_EXCLUSIVE: u64 = 256 * MIB;

/// Round `v` down to a multiple of `align` (`align` a power of two).
pub fn align_down(v: u64, align: u64) -> u64 {
    v & !(align - 1)
}

/// Round `v` up to a multiple of `align` (`align` a power of two).
pub fn align_up(v: u64, align: u64) -> u64 {
    align_down(v.wrapping_add(align - 1), align)
}

/// WPR firmware heap size for a framebuffer of `fb_size` bytes.
///
/// LIBOS2 (Turing): carve-out 0 + 8 MiB base RM + 96 MiB one client +
/// 96 KiB per gibibyte of framebuffer aligned up to 1 MiB, clamped to
/// `[64 MiB, 256 MiB)`. Source: nova-core `gsp/fw.rs`
/// `LibosParams::wpr_heap_size` with the r570_144 bindings constants.
pub fn fw_heap_size(fb_size: u64) -> u64 {
    let gibs = align_up(fb_size, GIB) / GIB;
    let overhead = align_up(HEAP_PER_GB * gibs, MIB);
    let raw = HEAP_BASE_RM + HEAP_CLIENT + overhead;
    raw.clamp(HEAP_MIN, HEAP_MAX_EXCLUSIVE - 1)
}

/// The framebuffer carve for a first bare-metal GSP boot.
///
/// Offsets are framebuffer byte offsets. The chain follows nova-core
/// `FbRanges::new`: FRTS below the VGA workspace, boot binary below FRTS
/// (4 KiB aligned), firmware image below that (64 KiB aligned), WPR heap
/// below that (1 MiB aligned), metadata at the start of WPR2 (1 MiB
/// aligned), non-WPR heap below WPR2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Carve {
    /// Usable framebuffer size in bytes.
    pub fb_size: u64,
    /// Start of the VGA workspace.
    pub vga_workspace_offset: u64,
    /// End of the WPR2-protected region (128 KiB aligned VGA workspace start).
    pub gsp_fw_wpr_end: u64,
    /// Start of the FRTS region.
    pub frts_offset: u64,
    /// Start of the boot binary (bootloader image).
    pub boot_bin_offset: u64,
    /// Start of the GSP firmware ELF.
    pub gsp_fw_offset: u64,
    /// Start of the WPR firmware heap.
    pub gsp_fw_heap_offset: u64,
    /// Size of the WPR firmware heap.
    pub gsp_fw_heap_size: u64,
    /// Start of the WPR2 region, where the metadata block lives.
    pub gsp_fw_wpr_start: u64,
    /// Start of the non-WPR heap, just below WPR2.
    pub non_wpr_heap_offset: u64,
}

/// Compute the carve. `vga_workspace_offset` comes from the display fuse and
/// the VGA workspace register (nova-core `FbRanges::new` branch logic, done
/// by the caller from BAR0 reads).
pub fn compute_carve(
    fb_size: u64,
    vga_workspace_offset: u64,
    fw_size: u64,
    boot_size: u64,
) -> Carve {
    let frts_offset = align_down(vga_workspace_offset, K128) - FRTS_SIZE;
    let boot_bin_offset = align_down(frts_offset - boot_size, K4);
    let gsp_fw_offset = align_down(boot_bin_offset - fw_size, K64);
    let heap_size = fw_heap_size(fb_size);
    // nova: the heap ends at the firmware image start aligned down to 1 MiB,
    // which is not necessarily the image start itself.
    let heap_end = align_down(gsp_fw_offset, MIB);
    let gsp_fw_heap_offset = align_down(gsp_fw_offset - heap_size, MIB);
    let gsp_fw_heap_size = heap_end - gsp_fw_heap_offset;
    let gsp_fw_wpr_start = align_down(gsp_fw_heap_offset - META_SIZE as u64, MIB);
    let non_wpr_heap_offset = gsp_fw_wpr_start - NON_WPR_HEAP_SIZE;
    let gsp_fw_wpr_end = align_down(vga_workspace_offset, K128);
    Carve {
        fb_size,
        vga_workspace_offset,
        gsp_fw_wpr_end,
        frts_offset,
        boot_bin_offset,
        gsp_fw_offset,
        gsp_fw_heap_offset,
        gsp_fw_heap_size,
        gsp_fw_wpr_start,
        non_wpr_heap_offset,
    }
}

/// Decode the usable framebuffer size from `NV_PFB_PRI_MMU_LOCAL_MEMORY_RANGE`
/// (BAR0 `0x100CE0`): magnitude in bits 9:4, scale in bits 3:0, value in
/// MiB; bit 30 set means ECC mode and the size is `* 15 / 16`.
/// Source: nova-core `fb/hal/tu102.rs::vidmem_size_gp102`, C
/// `kern_mem_sys_gp102.c`.
pub fn fb_size_from_reg(v: u32) -> u64 {
    let mag = ((v >> 4) & 0xFF) as u64;
    let scale = (v & 0xF) as u64;
    let mut size = (mag << scale) * MIB;
    if v & (1 << 30) != 0 {
        size = size / 16 * 15;
    }
    size
}

/// VGA workspace base from the display fuse (BAR0 `0x21C04`, bit 0) and the
/// VGA workspace register (BAR0 `0x625F04`: address in bits 31:8 shifted up
/// by 16, valid in bit 3). nova-core `FbRanges::new` branch logic: base is
/// end-of-FB minus 1 MiB; with the display fuse set and the register valid,
/// the workspace is end-of-FB minus 128 KiB when the register address is
/// below base, else the register address itself.
pub fn vga_workspace_base(fb_size: u64, fuse: u32, ws: u32) -> u64 {
    let base = fb_size - MIB;
    if fuse & 1 == 0 && ws & 8 != 0 {
        let addr = (((ws >> 8) & 0xFF_FFFF) as u64) << 16;
        if addr < base {
            fb_size - 128 * 1024
        } else {
            addr
        }
    } else {
        base
    }
}

/// Where the two images live in system memory, as physical addresses.
#[derive(Debug, Clone, Copy)]
pub struct MetaImages {
    /// Physical address of the GSP firmware ELF.
    pub elf_pa: u64,
    /// Size of the GSP firmware ELF in bytes.
    pub elf_len: u64,
    /// Physical address of the bootloader image.
    pub bootloader_pa: u64,
    /// Size of the bootloader image in bytes.
    pub bootloader_len: u64,
}

/// Build the 256-byte `GspFwWprMeta` block for a first boot.
///
/// Field offsets follow `gsp_fw_wpr_meta.h`. Fields this increment cannot
/// fill yet (bootloader-internal offsets, signature, app version) stay
/// zero; see the open items in `docs/gsp-boot-sequence.md`.
pub fn build_meta(carve: &Carve, images: MetaImages) -> [u8; META_SIZE] {
    let mut b = [0u8; META_SIZE];
    let mut put = |off: usize, v: u64| {
        b[off..off + 8].copy_from_slice(&v.to_le_bytes());
    };
    put(0, META_MAGIC);
    put(8, META_REVISION);
    put(16, images.elf_pa);
    put(24, images.elf_len);
    put(32, images.bootloader_pa);
    put(40, images.bootloader_len);
    put(88, carve.non_wpr_heap_offset); // gspFwRsvdStart
    put(96, carve.non_wpr_heap_offset);
    put(104, NON_WPR_HEAP_SIZE);
    put(112, carve.gsp_fw_wpr_start);
    put(120, carve.gsp_fw_heap_offset);
    put(128, carve.gsp_fw_heap_size);
    put(136, carve.gsp_fw_offset);
    put(144, carve.boot_bin_offset);
    put(152, carve.frts_offset);
    put(160, FRTS_SIZE);
    put(168, carve.gsp_fw_wpr_end);
    put(176, carve.fb_size);
    put(184, carve.vga_workspace_offset);
    put(192, carve.fb_size - carve.vga_workspace_offset); // vgaWorkspaceSize
    put(244, PMU_RESERVED_SIZE as u64);
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    const FB_8GIB: u64 = 8 * GIB;
    // A VGA workspace 128 KiB below the end, like a display-enabled board.
    const VGA: u64 = FB_8GIB - 128 * 1024;

    #[test]
    fn align_helpers() {
        assert_eq!(align_down(0x1234, 0x1000), 0x1000);
        assert_eq!(align_up(0x1000, 0x1000), 0x1000);
        assert_eq!(align_up(0x1001, 0x1000), 0x2000);
        assert_eq!(align_down(0x12345678, K128), 0x12345678 & !0x1FFFF);
    }

    #[test]
    fn heap_size_8gib_is_105mib() {
        // 0 + 8 MiB + 96 MiB + align_up(96 KiB * 8, 1 MiB) = 105 MiB.
        assert_eq!(fw_heap_size(FB_8GIB), 105 * MIB);
    }

    #[test]
    fn heap_size_small_fb() {
        // Tiny or zero framebuffer: 8 + 96 + 0 = 104 MiB, above the 64 MiB floor.
        assert_eq!(fw_heap_size(0), 104 * MIB);
        // A huge framebuffer clamps below the 256 MiB exclusive maximum.
        assert!(fw_heap_size(u64::MAX / 2) < HEAP_MAX_EXCLUSIVE);
    }

    #[test]
    fn carve_chain_is_contiguous_and_aligned() {
        let fw = 28_542_040u64;
        let boot = 4196u64;
        let c = compute_carve(FB_8GIB, VGA, fw, boot);

        // Every alignment the sources require.
        assert_eq!(c.gsp_fw_wpr_end % K128, 0);
        assert_eq!(c.frts_offset % K128, 0);
        assert_eq!(c.boot_bin_offset % K4, 0);
        assert_eq!(c.gsp_fw_offset % K64, 0);
        assert_eq!(c.gsp_fw_heap_offset % MIB, 0);
        assert_eq!(c.gsp_fw_wpr_start % MIB, 0);

        // Order top-down: non-wpr heap, wpr2, heap, fw, boot, frts, vga.
        assert!(c.non_wpr_heap_offset < c.gsp_fw_wpr_start);
        assert!(c.gsp_fw_wpr_start + META_SIZE as u64 <= c.gsp_fw_heap_offset);
        assert!(c.gsp_fw_heap_offset + c.gsp_fw_heap_size <= c.gsp_fw_offset);
        assert!(c.gsp_fw_offset + fw <= c.boot_bin_offset);
        assert!(c.boot_bin_offset + boot <= c.frts_offset);
        assert!(c.frts_offset + FRTS_SIZE <= c.vga_workspace_offset);
        assert!(c.vga_workspace_offset < c.fb_size);

        // FRTS sits directly below the 128K-aligned VGA start.
        assert_eq!(c.frts_offset, align_down(VGA, K128) - FRTS_SIZE);
        // The heap size matches the formula for this framebuffer.
        assert_eq!(c.gsp_fw_heap_size, fw_heap_size(FB_8GIB));
    }

    #[test]
    fn fb_size_register_decode() {
        // Zero register (QEMU dummy BAR) decodes to zero.
        assert_eq!(fb_size_from_reg(0), 0);
        // mag = 128, scale = 6 -> 128 << 6 = 8192 MiB = 8 GiB.
        assert_eq!(fb_size_from_reg(0x0000_0806), 8 * GIB);
        // ECC mode (bit 30): 8 GiB becomes 7.5 GiB.
        assert_eq!(fb_size_from_reg(0x4000_0806), 8 * GIB / 16 * 15);
        // Only bits 9:4 and 3:0 matter; bit 30 is the ECC flag, so a value
        // without it decodes mag = 255, scale = 0 to 255 MiB.
        assert_eq!(fb_size_from_reg(0x0000_0FF0), (0xFF << 0) * MIB);
    }

    #[test]
    fn vga_workspace_branches() {
        let fb = 8 * GIB;
        // Display fuse set (bit 0): base is end-of-FB minus 1 MiB.
        assert_eq!(vga_workspace_base(fb, 1, 0), fb - MIB);
        // Display disabled fuse but invalid register: still base.
        assert_eq!(vga_workspace_base(fb, 0, 0), fb - MIB);
        // Display enabled, register valid, address below base: 128 KiB below.
        assert_eq!(vga_workspace_base(fb, 0, (0x1000 << 8) | 8), fb - 128 * 1024);
        // Display enabled, register valid, address at or above base: the
        // register address itself.
        let addr = (((fb - 64 * 1024) >> 16) << 8) as u32;
        assert_eq!(vga_workspace_base(fb, 0, addr | 8), fb - 64 * 1024);
    }

    #[test]
    fn meta_block_layout() {
        let fw = 28_542_040u64;
        let boot = 4196u64;
        let c = compute_carve(FB_8GIB, VGA, fw, boot);
        let m = build_meta(
            &c,
            MetaImages {
                elf_pa: 0x1_0000_0000,
                elf_len: fw,
                bootloader_pa: 0x2_0000_0000,
                bootloader_len: boot,
            },
        );

        let u64_at = |off: usize| u64::from_le_bytes(m[off..off + 8].try_into().unwrap());

        assert_eq!(u64_at(0), META_MAGIC);
        assert_eq!(u64_at(8), 1);
        assert_eq!(u64_at(16), 0x1_0000_0000);
        assert_eq!(u64_at(24), fw);
        assert_eq!(u64_at(32), 0x2_0000_0000);
        assert_eq!(u64_at(40), boot);
        assert_eq!(u64_at(88), c.non_wpr_heap_offset);
        assert_eq!(u64_at(96), c.non_wpr_heap_offset);
        assert_eq!(u64_at(104), NON_WPR_HEAP_SIZE);
        assert_eq!(u64_at(112), c.gsp_fw_wpr_start);
        assert_eq!(u64_at(120), c.gsp_fw_heap_offset);
        assert_eq!(u64_at(128), c.gsp_fw_heap_size);
        assert_eq!(u64_at(136), c.gsp_fw_offset);
        assert_eq!(u64_at(144), c.boot_bin_offset);
        assert_eq!(u64_at(152), c.frts_offset);
        assert_eq!(u64_at(160), FRTS_SIZE);
        assert_eq!(u64_at(168), c.gsp_fw_wpr_end);
        assert_eq!(u64_at(176), FB_8GIB);
        assert_eq!(u64_at(184), VGA);
        assert_eq!(u64_at(192), FB_8GIB - VGA);
        // Bootloader-internal offsets and signature stay zero for now.
        assert_eq!(u64_at(48), 0);
        assert_eq!(u64_at(56), 0);
        assert_eq!(u64_at(64), 0);
        assert_eq!(u64_at(72), 0);
        assert_eq!(u64_at(80), 0);
        // verified starts zero; the Booter sets it after locking WPR2.
        assert_eq!(u64_at(248), 0);
        // pmuReservedSize at 244.
        assert_eq!(u32::from_le_bytes(m[244..248].try_into().unwrap()), 0);
    }
}