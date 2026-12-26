# 2026-12-26 — PXE netboot server for the spare PC

Task: let the spare PC boot our UEFI app over the direct Ethernet link,
so no USB stick is needed and nothing is written to disk. Spec:
specs/110-network.md.

## What was set up

- `scripts/setup-pxe.sh` (run with pkexec): copies `boot.efi` to
  `/srv/tftp/bootx64.efi`, configures dnsmasq (DHCP `192.168.99.100`–`.150`,
  TFTP, boot file `bootx64.efi`, DNS off via `port=0`) on `enp191s0`, and
  enables the service.
- Verified listening: DHCP 67 and TFTP 69 on the Ethernet port only.

## What was learned

- Arch's stock `/etc/dnsmasq.conf` has no `conf-dir` line, so drop-ins in
  `/etc/dnsmasq.d/` are ignored until one is added. The script adds it once
  and backs the file up as `/etc/dnsmasq.conf.pre-pxe`.
- libvirt runs its own dnsmasq for `virbr0`. `bind-interfaces` plus
  `interface=enp191s0` keeps our instance off every other interface; the
  two coexist.
- UEFI PXE is DHCP plus TFTP: the firmware asks for an address, gets the
  boot file name from option 67, and fetches it over TFTP. One global
  `dhcp-boot` is enough on a point-to-point link with a single client.
- The phase 1 app prints its banner and then shuts the machine down after
  the 5-second hold. So a successful PXE boot ends with the spare PC
  powering off by itself — that power-off is the success signal.
- The spare PC side is a physical step: F12 boot menu (or Del for BIOS
  setup), pick the UEFI network entry. Onboard Realtek NICs sometimes lack
  UEFI PXE; the planned Intel e1000 card does not.

## Next

- Watch the dnsmasq log during the first boot attempt and match the screen
  text to where it stopped.