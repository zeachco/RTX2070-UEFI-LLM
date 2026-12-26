#!/bin/sh
# Record hardware ground truth on the target PC (phase 0, workstream D).
#
# Run this on the spare PC with the RTX 2070 installed, as root (lspci -vv
# and dmesg need it). It only reads; it never writes to hardware or disks
# beyond docs/traces/. Spec: specs/001-lab.md.
#
# Output: dated files in docs/traces/, committed to the repository as the
# reference the later phases are checked against.
set -eu
cd "$(dirname "$0")/.."

stamp=$(date +%Y-%m-%d)
dir="docs/traces"
mkdir -p "$dir"

command -v lspci >/dev/null || { echo "lspci not found (install pciutils)"; exit 1; }

# --- PCI identity ---------------------------------------------------------
{
	echo "# lspci -nn, $stamp"
	lspci -nn
	echo
	echo "# NVIDIA devices, verbose"
	lspci -nnvv -d 10de: || true
} > "$dir/$stamp-lspci.txt"

# --- GPU detail from sysfs and lspci --------------------------------------
slot=$(lspci -d 10de: -nn | head -1 | cut -d' ' -f1)
if [ -n "$slot" ]; then
	{
		echo "# GPU slot $slot, $stamp"
		echo
		echo "## lspci -vvv"
		lspci -vvv -s "$slot" || true
		echo
		echo "## sysfs"
		dev="/sys/bus/pci/devices/$(lspci -D -d 10de: | head -1 | cut -d' ' -f1)"
		for f in vendor device class revision program_features resource; do
			echo "### $f"
			cat "$dev/$f" 2>/dev/null || true
			echo
		done
	} > "$dir/$stamp-gpu-info.txt"
fi

# --- Kernel log with nouveau / GSP ----------------------------------------
{
	echo "# kernel log, nouveau/GSP lines, $stamp"
	if command -v journalctl >/dev/null; then
		journalctl -k --no-pager 2>/dev/null | grep -iE 'nouveau|gsp|nvidia|drm' || true
	else
		dmesg 2>/dev/null | grep -iE 'nouveau|gsp|nvidia|drm' || true
	fi
} > "$dir/$stamp-gsp-boot.log"

echo "Recorded into $dir:"
ls -1 "$dir/$stamp-"* 2>/dev/null || true
echo
echo "Review the files, then commit them. They are read-only reference:"
echo "never edit them after recording (specs/001-lab.md)."