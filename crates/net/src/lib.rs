#![no_std]
//! Network stack and web admin for the bare-metal app.
//!
//! Spec: `specs/110-network.md` (phase 11, workstream E).
//! Planned modules: `e1000` (NIC driver), `stack` (smoltcp wiring),
//! `http` (tiny HTTP/1.1), `admin` (status, log tail, command pages).