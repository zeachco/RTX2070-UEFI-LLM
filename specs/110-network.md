# 110 — Network and web admin (phase 11, workstream E)

## Purpose

Give the bare-metal app a network presence: a direct Ethernet link to the
dev machine, and a small web admin served by the app itself, so the machine
can be watched and driven headlessly. Added beyond the original plan. It is
independent of the GPU phases and blocks none of them.

## Scope

In: an Intel e1000 NIC driver, smoltcp integration, static IP configuration,
a tiny HTTP/1.1 server, the admin pages, and the QEMU test path.

Out, with reasons:

- **WiFi**: needs an 802.11 stack plus vendor firmware, comparable to
  phase 4. Revisit later via a WiFi-to-Ethernet bridge or an ESP32
  coprocessor; the app only ever needs Ethernet or UART.
- **USB tethering**: needs a full USB host stack (xHCI, enumeration,
  CDC-ECM). Bigger than everything else combined. The cable replaces it.
- **DHCP**: static IPs on a direct link are simpler and need no server.
- **TLS**: deferred. The link is a direct cable or a localhost-only QEMU
  forward. Gate: if the machine ever joins a shared network, TLS and auth
  come first.
- **Onboard NICs** (Intel I225/I226, Realtek RTL8125): no QEMU emulation,
  so the QEMU-first rule would break. The add-in e1000 card keeps parity.
- Routing, VLANs, IPv6, DNS: not needed on a point-to-point link.

## The link

- Direct Ethernet cable, no router.
- Spare PC (the app): `192.168.99.1/24`.
- Dev machine: `192.168.99.2/24`, internet kept on another interface.
- QEMU: `-device e1000 -netdev user,hostfwd=tcp:127.0.0.1:8080-:80`;
  the admin page is at `http://127.0.0.1:8080`.
- The dev machine also forwards and NATs `192.168.99.0/24` out of its WiFi
  uplink (`scripts/setup-eth-share.sh`), so the spare PC can reach the
  internet when it needs to — for example to fetch the GSP firmware or the
  model file. The spare PC's default route is then `192.168.99.2`. The app
  itself never needs this.
- The spare PC can also netboot the app over this link:
  `scripts/setup-pxe.sh` runs dnsmasq (DHCP `192.168.99.0/24` range
  `.100`–`.150` plus TFTP) on the port and serves `boot.efi` as
  `bootx64.efi`. PXE needs DHCP, so this is the documented exception to
  static addressing; the app itself still configures its IP statically.

## The NIC

A used Intel PRO/1000 PCIe card (e1000, chip family 8254x) in the spare PC.
Chosen because QEMU emulates e1000 exactly, Intel's datasheet is public,
and PCIe fits the Aorus board. The classic RTL8139 has a simpler driver but
is PCI-only and the board has no PCI slots. The card's PCI device ID is
recorded in `docs/traces/` when phase 0 runs.

## Dependencies

Phase 1 only (the boot app and the serial log; the admin shows the log
tail). Nothing from phases 2 to 10.

## Interface

- `crates/net`:
  - `e1000`: minimal driver — MMIO BAR mapping, init, TX and RX descriptor
    rings, polling (no interrupt dependency, so it works before phase 1
    increment 3 lands). Every register write is listed in a review note.
  - `stack`: smoltcp 0.14 wiring — Ethernet PHY, IPv4, TCP, static config
    `192.168.99.1/24`, no default route.
  - `http`: minimal HTTP/1.1 — parse a request line, headers, and body;
    write a response. No keep-alive, no chunked encoding, no TLS.
  - `admin`: the pages. `GET /` status (phase banner, GPU state when it
    exists, uptime), `GET /log` serial log tail, `POST /command` an
    explicit allow-list of actions.
- `crates/boot`: wires the net crate after the serial logger is up. The
  app stays single-threaded and polls.

## Acceptance

1. QEMU: the app boots, the e1000 comes up, and the QEMU host answers a
   ping from the app (ICMP echo).
2. QEMU: `http://127.0.0.1:8080` serves the status page; `/log` shows the
   serial log tail.
3. QEMU: `POST /command` with a known action runs it and returns the
   result; an unknown action is rejected with an error page.
4. Real PC (Oli runs): the same binary on the cable serves the same pages
   at `192.168.99.1`.
5. Workstream D: every e1000 register write is listed in a review note
   before the first real-hardware run.

## Security posture

- The admin is read-mostly: status and log are read-only; commands are an
  explicit allow-list, never a shell and never arbitrary code.
- No disk writes of any kind (rule 2 of `000-rules.md`).
- One connection at a time is enough; malformed requests get closed.
- The TLS gate above.

## Sources

- smoltcp 0.14.0, licence 0BSD (checked 2026-12-26 on crates.io and
  GitHub; 0BSD is permissive enough to use and embed). API: the smoltcp
  book and docs (`phy`, `socket`, `interface`).
- Intel 8254x GbE controller datasheet (public) for the e1000 registers;
  QEMU's `hw/net/e1000.c` as a cross-reference for what QEMU implements.
- `specs/000-rules.md`: licence checks, QEMU first, review of every
  hardware write.