#!/bin/sh
# PXE netboot server for the direct Ethernet link (specs/110-network.md).
#
# Run as root (pkexec shows a password dialog):
#   pkexec scripts/setup-pxe.sh
#
# What it does:
#   1. Puts the phase 1 boot app at /srv/tftp/bootx64.efi.
#   2. Configures dnsmasq: DHCP (192.168.99.100-150) and TFTP on the port
#      facing the spare PC, boot file bootx64.efi, DNS disabled (port=0).
#   3. Enables and starts the dnsmasq service.
#
# Idempotent. Build the app first (as the normal user):
#   cargo build -p boot --release --target x86_64-unknown-uefi
set -eu

REPO=$(dirname "$(readlink -f "$0")")/..
IF_ETH=enp191s0
EFI=$REPO/target/x86_64-unknown-uefi/release/boot.efi

# --- 1. The boot file --------------------------------------------------------
if [ ! -f "$EFI" ]; then
	echo "missing $EFI — build it first:" >&2
	echo "  cargo build -p boot --release --target x86_64-unknown-uefi" >&2
	exit 1
fi
mkdir -p /srv/tftp
cp "$EFI" /srv/tftp/bootx64.efi
chmod 644 /srv/tftp/bootx64.efi

# --- 2. dnsmasq config -------------------------------------------------------
if [ -f /etc/dnsmasq.conf ] && [ ! -f /etc/dnsmasq.conf.pre-pxe ]; then
	cp /etc/dnsmasq.conf /etc/dnsmasq.conf.pre-pxe
fi
# Arch's stock dnsmasq.conf has no conf-dir line; add it once.
if ! grep -q '^conf-dir=' /etc/dnsmasq.conf; then
	printf '\n# metal-RTX2070-runner: load drop-in configs\nconf-dir=/etc/dnsmasq.d/,*.conf\n' \
		>> /etc/dnsmasq.conf
fi
mkdir -p /etc/dnsmasq.d
cat > /etc/dnsmasq.d/metal-pxe.conf <<EOF
# metal-RTX2070-runner: PXE netboot over the direct Ethernet link
# (specs/110-network.md). DHCP + TFTP on the port facing the spare PC.
interface=$IF_ETH
bind-interfaces
port=0
dhcp-range=192.168.99.100,192.168.99.150,255.255.255.0,12h
dhcp-option=3,192.168.99.2
enable-tftp
tftp-root=/srv/tftp
dhcp-boot=bootx64.efi
EOF

# --- 3. Service ---------------------------------------------------------------
systemctl enable dnsmasq >/dev/null 2>&1
systemctl restart dnsmasq
sleep 1
systemctl is-active dnsmasq
echo "listening:"
ss -ulpn | grep -E ':(67|69)\b' || echo "WARNING: nothing on DHCP/TFTP ports"

echo "done: spare PC can PXE-boot $IF_ETH (F12, UEFI network entry)"