#!/bin/sh
# Build the phase 1 app and push it to the PXE server, so the next
# spare-PC network boot fetches the new binary. (specs/110-network.md)
#
# Usage: scripts/push.sh
# Then at the spare PC: reboot, press F12, pick the UEFI network entry.
set -eu
cd "$(dirname "$0")/.."

cargo build -p boot --release --target x86_64-unknown-uefi
cp target/x86_64-unknown-uefi/release/boot.efi /srv/tftp/bootx64.efi

echo "pushed: /srv/tftp/bootx64.efi ($(stat -c %s /srv/tftp/bootx64.efi) bytes)"
echo "next:   reboot the spare PC, press F12, pick the UEFI network entry."