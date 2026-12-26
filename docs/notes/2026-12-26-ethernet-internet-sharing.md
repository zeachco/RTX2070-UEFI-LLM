# 2026-12-26 — Sharing the internet over the Ethernet port

Task: make this machine serve internet from its Ethernet port, so the spare
PC can reach the network over the direct cable. Spec: specs/110-network.md.

## What was set up

- Ethernet port `enp191s0`: static `192.168.99.2/24` in the NetworkManager
  profile "Wired connection 1", `ipv4.never-default` so the WiFi stays the
  default route. No root needed for this part.
- IPv4 forwarding: it was already 1 at runtime but nothing persisted it;
  now `/etc/sysctl.d/90-eth-share.conf`.
- NAT: `scripts/setup-eth-share.sh` (run with pkexec) writes
  `/etc/nftables.conf` with a dedicated table `share_nat` (masquerade
  `192.168.99.0/24` out of `wlp192s0`) and enables `nftables.service` for
  the next boot. The original file is backed up as
  `/etc/nftables.conf.pre-eth-share`.
- Self-test: a network namespace with a veth pair stood in for the spare
  PC. Guest pinged the host, then 8.8.8.8 through the NAT. Both passed.

## What was learned

- This machine's internet comes from WiFi (`wlp192s0`, 192.168.10.x); the
  Ethernet port had a cable in it but no configuration.
- The nftables table name matters: iptables-nft and libvirt both use the
  `ip nat` table, so the new rules live in `share_nat` to avoid collision.
  The NAT hook uses `priority 100`, the value iptables' nat table uses.
- `nft -f` refuses to recreate an existing table, so the script deletes
  `share_nat` first when it re-runs.
- Reverse-path filtering is loose system-wide (`all=1`) but strict (=2) on
  the real interfaces. In the veth test the test subnet also existed on
  `enp191s0`, so a strict check on `veth-host` could pick the wrong return
  interface; setting `veth-host.rp_filter=0` removed the ambiguity. On the
  real link `enp191s0` is the only interface on the subnet, so strict
  filtering works there unchanged.
- `sudo` needs a password on this machine; `pkexec` shows a desktop dialog
  and works from the agent.
- The spare PC side (a future step, on that machine): static
  `192.168.99.1/24`, default route via `192.168.99.2`.

## Next

- Phase 11 increment 1: e1000 bring-up in QEMU plus ICMP ping (spec 110,
  acceptance 1).