# Modbus PLC Simulator — Rust Migration with HTML/Axum Web UI

Migrate the [modrssim](file:///home/dev/PDEV/modrssim) C++/MFC Windows desktop application into a cross-platform Rust CLI server with an HTML web dashboard served via Axum REST API.

## Current State

The existing Rust project at [modbusim-rs](file:///home/dev/PDEV/modbusim-rs) already has a working skeleton:
- **[plc.rs](file:///home/dev/PDEV/modbusim-rs/src/plc.rs)**: `PlcMemory` with 4 register types (Coils, Discrete Inputs, Input Registers, Holding Registers), `SharedState` type alias
- **[modbus.rs](file:///home/dev/PDEV/modbusim-rs/src/modbus.rs)**: Modbus TCP server handling FC 03 (Read Holdings) and FC 06 (Write Single Holding)
- **[web.rs](file:///home/dev/PDEV/modbusim-rs/src/web.rs)**: Axum router with `GET /api/registers` (dump all) and `POST /api/registers/write`
- **[main.rs](file:///home/dev/PDEV/modbusim-rs/src/main.rs)**: Wires everything together on port 502 (Modbus) and 3000 (Web)

## User Review Required

> [!IMPORTANT]
> The original C++ project supports **Allen-Bradley DF1** and **JOY SCC DF1** protocols alongside Modbus. These are legacy proprietary protocols. **This migration will focus exclusively on Modbus TCP/IP** — the most widely used industrial protocol. AB DF1/JOY SCC will not be ported.

> [!IMPORTANT]
> The original has a **VBScript ActiveScriptHost** for automation scripting. This will not be ported in this phase. A future Lua or WASM scripting engine could replace it.

> [!IMPORTANT]
> The original has a **Modbus RS-232/RTU serial** transport. This plan focuses on **TCP/IP only**. Serial support can be added later using `tokio-serial`.

## Open Questions

1. **Port numbers**: Currently Modbus uses 502 (requires root on Linux) and web uses 3000. Should we default to 5502/3000, or keep 502/3000 with a CLI flag?
2. **Register count**: Currently 10,000 per type. The original uses `MAX_MOD_MEMWORDS`. Should we stick with 10,000 or make it configurable?
3. **Station separation**: The original supports separate register banks per station ID (`m_seperateRegisters`). Should we implement this now or defer?

## Proposed Changes

### Phase 1 — Expand Modbus TCP Engine

#### [MODIFY] [modbus.rs](file:///home/dev/PDEV/modbusim-rs/src/modbus.rs)

Add support for all standard Modbus function codes from the original:

| FC | Name | Status |
|----|------|--------|
| 01 | Read Coils | **NEW** |
| 02 | Read Discrete Inputs | **NEW** |
| 03 | Read Holding Registers | ✅ exists |
| 04 | Read Input Registers | **NEW** |
| 05 | Write Single Coil | **NEW** |
| 06 | Write Single Holding Register | ✅ exists |
| 0F (15) | Write Multiple Coils | **NEW** |
| 10 (16) | Write Multiple Holding Registers | **NEW** |
| 16 (22) | Mask Write Holding Register | **NEW** |

- Add Modbus **exception response** frames (FC | 0x80 + error code) for illegal function, illegal address, illegal value
- Add emulation config: `response_delay`, `disable_writes`, `pdu_size` to control behavior
- Move protocol constants to a `modbus_consts` section

---

### Phase 2 — Expand PLC State & Configuration

#### [MODIFY] [plc.rs](file:///home/dev/PDEV/modbusim-rs/src/plc.rs)

- Add `PlcConfig` struct with:
  - `response_delay_ms: u64`
  - `disable_writes: bool`
  - `pdu_size: usize` (default 252)
  - `register_count: usize`
- Add `PlcStats` struct for tracking:
  - `packets_received: u64`
  - `packets_sent: u64`
  - `errors: u64`
  - `connected_clients: u64`
- Add bulk read/write methods to `PlcMemory` (read range, write range)
- Add `clear_all()` method

---

### Phase 3 — Expand REST API

#### [MODIFY] [web.rs](file:///home/dev/PDEV/modbusim-rs/src/web.rs)

Expand the API with granular endpoints:

```
GET  /api/registers                          → Full memory dump (existing)
GET  /api/registers/{type}                   → Get all registers of a type  
GET  /api/registers/{type}/{start}/{count}   → Read a range of registers
POST /api/registers/write                    → Write a single register (existing)
POST /api/registers/write-bulk               → Write multiple registers at once
POST /api/registers/clear                    → Zero all registers

GET  /api/config                             → Get server config  
POST /api/config                             → Update server config (delays, disable writes, etc.)

GET  /api/stats                              → Get packet/connection stats
GET  /api/status                             → Server status (uptime, ports, connections)
```

Add proper JSON error responses with status codes (not just string errors).

---

### Phase 4 — Static File Serving & HTML Dashboard

#### [MODIFY] [Cargo.toml](file:///home/dev/PDEV/modbusim-rs/Cargo.toml)

Add `tower-http` features for serving static files:
```toml
tower-http = { version = "0.7", features = ["cors", "fs"] }
```

#### [NEW] `static/index.html`

A modern, single-page HTML dashboard that communicates with the Axum REST API. Features:

- **Header bar** — App name, Modbus TCP status indicator (green/red), connection count
- **Register tabs** — Switch between Coils, Discrete Inputs, Input Registers, Holding Registers
- **Register grid** — Paginated table (address, hex value, decimal value, binary) with inline editing
- **Format toggle** — View values as Decimal, Hex, Binary, Signed Int
- **Write panel** — Quick write form (type, address, value)
- **Config panel** — Adjust response delay, toggle disable-writes, view PDU size
- **Stats footer** — Live packets RX/TX counters, uptime
- **Auto-refresh** — Polls `/api/registers/{type}/{start}/{count}` every 1-2 seconds

Design:
- Dark industrial theme (dark charcoal background, neon-green/amber accents — industrial HMI aesthetic)
- Google Font: `Roboto Mono` for register values, `Inter` for labels
- CSS Grid layout, responsive
- Smooth transitions on value changes (flash highlight)
- No external JS frameworks — vanilla JS with `fetch()`

#### [MODIFY] [web.rs](file:///home/dev/PDEV/modbusim-rs/src/web.rs)

- Serve `static/` directory at root path using `tower_http::services::ServeDir`
- Ensure API routes take precedence over static files

#### [MODIFY] [main.rs](file:///home/dev/PDEV/modbusim-rs/src/main.rs)

- Add CLI argument parsing for ports (or just use defaults with env vars)
- Print dashboard URL on startup

---

## File Structure After Changes

```
modbusim-rs/
├── Cargo.toml
├── src/
│   ├── main.rs          # Entry point, wiring
│   ├── plc.rs           # PLC memory, config, stats
│   ├── modbus.rs        # Modbus TCP engine (all FCs)
│   └── web.rs           # Axum router + API handlers
└── static/
    └── index.html       # Dashboard SPA
```

## Verification Plan

### Automated Tests
1. `cargo check` — compile without errors
2. `cargo run` — verify startup messages for both Modbus and Web servers
3. Browser test: navigate to `http://127.0.0.1:3000`, verify dashboard loads and polls data
4. Use `curl` to test each API endpoint:
   - `curl http://localhost:3000/api/status`
   - `curl http://localhost:3000/api/registers/HoldingRegister/0/10`
   - `curl -X POST http://localhost:3000/api/registers/write -H 'Content-Type: application/json' -d '{"reg_type":"HoldingRegister","address":0,"value":42}'`

### Manual Verification
- Open dashboard in browser, write a value via the UI, observe it reflected in the register grid
- Use a third-party Modbus client (e.g., `modpoll` or QModMaster) to read/write registers and see them reflected in the web dashboard
