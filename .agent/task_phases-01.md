# Modbus PLC Simulator — Rust Migration Tasks

## Phase 1 — Expand Modbus TCP Engine
- [x] Add Modbus protocol constants
- [x] Implement FC 01 (Read Coils)
- [x] Implement FC 02 (Read Discrete Inputs)
- [x] Implement FC 04 (Read Input Registers)
- [x] Implement FC 05 (Write Single Coil)
- [x] Implement FC 0F (Write Multiple Coils)
- [x] Implement FC 10 (Write Multiple Holdings)
- [x] Implement FC 16 (Mask Write Holding Register)
- [x] Add Modbus exception response frames
- [x] Add emulation config integration (response delay, disable writes, PDU size)

## Phase 2 — Expand PLC State & Configuration
- [x] Add `PlcConfig` struct (response_delay, disable_writes, pdu_size, register_count)
- [x] Add `PlcStats` struct (packets_received, packets_sent, errors, connected_clients)
- [x] Add bulk read/write methods to `PlcMemory`
- [x] Add `clear_all()` method
- [x] Integrate config/stats into `SharedState` via `AppState`

## Phase 3 — Expand REST API
- [x] Add granular register endpoints (by type, by range)
- [x] Add bulk write endpoint
- [x] Add clear registers endpoint
- [x] Add config GET/POST endpoints
- [x] Add stats/status endpoints
- [x] Add proper JSON error responses

## Phase 4 — Static File Serving & HTML Dashboard
- [x] Update Cargo.toml with tower-http fs feature + Axum 0.8
- [x] Add static file serving to Axum router
- [x] Build HTML dashboard (index.html)
  - [x] Header with status indicators
  - [x] Register tabs and grid
  - [x] Write panel
  - [x] Config panel
  - [x] Stats footer
  - [x] Auto-refresh polling

## Verification
- [x] `cargo check` passes
- [x] `cargo run` starts both servers
- [x] Dashboard serves at http://127.0.0.1:3000
- [x] API endpoints tested with curl
- [x] Write values via API reflected in reads
