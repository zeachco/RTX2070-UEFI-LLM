#!/bin/sh
# Share this machine's internet over its Ethernet port.
#
# Run as root (with pkexec a password dialog appears on the desktop):
#   pkexec scripts/setup-eth-share.sh
#
# Idempotent: safe to run again after a reboot or a config change.
# Spec: specs/110-network.md ("The link").
#
# What it does:
#   1. Makes IPv4 forwarding persistent (it is runtime-only until now).
#   2. NATs 192.168.99.0/24 out of the WiFi uplink, in a dedicated
#      nftables table named share_nat (iptables-nft and libvirt use the
#      "ip nat" table; this one must not collide with them).
#   3. Enables the nftables service so the rules survive a reboot.
#   4. Self-tests the whole path in a network namespace that stands in
#      for the spare PC, then cleans up.
#
# The Ethernet side address (192.168.99.2/24) lives in the NetworkManager
# profile "Wired connection 1", which needs no root and is already set.
set -eu

IF_ETH=enp191s0         # port facing the spare PC
IF_UP=wlp192s0          # uplink that has the internet
SUBNET=192.168.99.0/24
HOST_SIDE=192.168.99.3  # test address on this side of the veth pair
GUEST_SIDE=192.168.99.1 # the spare PC's planned address

# --- 1. Forwarding, persistent ---------------------------------------------
cat > /etc/sysctl.d/90-eth-share.conf <<EOF
# metal-RTX2070-runner: share internet over $IF_ETH (specs/110-network.md)
net.ipv4.ip_forward = 1
EOF
sysctl -p /etc/sysctl.d/90-eth-share.conf >/dev/null

# --- 2. NAT, persistent ------------------------------------------------------
if [ -f /etc/nftables.conf ] && [ ! -f /etc/nftables.conf.pre-eth-share ]; then
	cp /etc/nftables.conf /etc/nftables.conf.pre-eth-share
fi

cat > /etc/nftables.conf <<EOF
# metal-RTX2070-runner: NAT for the direct Ethernet link to the spare PC.
# Dedicated table name: iptables-nft and libvirt use "ip nat".
table ip share_nat {
	chain postrouting {
		type nat hook postrouting priority 100;
		oifname "$IF_UP" ip saddr $SUBNET masquerade
	}
}
EOF

# Re-applying after a previous run: drop the old table first, because nft
# refuses to create a table that already exists.
if nft list table ip share_nat >/dev/null 2>&1; then
	nft delete table ip share_nat
fi
nft -f /etc/nftables.conf
systemctl enable nftables.service >/dev/null 2>&1
echo "NAT rules loaded:"
nft list table ip share_nat

# --- 3. Self-test in a network namespace -------------------------------------
if ! command -v ping >/dev/null; then
	echo "ping not found; skipped self-test"
	exit 0
fi

ip netns add eth-share-test 2>/dev/null || true
ip link add veth-host type veth peer name veth-guest
ip addr add $HOST_SIDE/24 dev veth-host
ip link set veth-host up
# The test subnet also lives on $IF_ETH, so a strict reverse-path check on
# veth-host could pick the wrong interface; loose filtering is enough here.
sysctl -w net.ipv4.conf.veth-host.rp_filter=0 >/dev/null
ip link set veth-guest netns eth-share-test
ip netns exec eth-share-test ip addr add $GUEST_SIDE/24 dev veth-guest
ip netns exec eth-share-test ip link set veth-guest up
ip netns exec eth-share-test ip link set lo up
ip netns exec eth-share-test ip route add default via $HOST_SIDE

rc=0
echo "--- link test (guest $GUEST_SIDE -> host $HOST_SIDE):"
ip netns exec eth-share-test ping -c1 -W2 $HOST_SIDE || rc=1
if [ "$rc" -eq 0 ]; then
	echo "--- NAT test (guest -> 8.8.8.8):"
	ip netns exec eth-share-test ping -c2 -W3 8.8.8.8 || rc=1
fi

ip netns del eth-share-test
ip link del veth-host 2>/dev/null || true

if [ "$rc" -ne 0 ]; then
	echo "SELF-TEST FAILED"
	exit 1
fi
echo "SELF-TEST OK"
echo "done: $IF_ETH shares internet from $IF_UP for $SUBNET"