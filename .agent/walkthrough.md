# Walkthrough — ModbusIM-RS Migration

## Summary

Migrated the [modrssim](file:///home/dev/PDEV/modrssim) C++/MFC Modbus PLC Simulator into a cross-platform Rust server with an HTML web dashboard, served via **Axum 0.8** REST API.

## Changes Made

### [Cargo.toml](file:///home/dev/PDEV/modbusim-rs/Cargo.toml)
- Upgraded `axum` from 0.7 → **0.8** (modern `{param}` path syntax)
- Added `fs` feature to `tower-http` for static file serving

```diff:Cargo.toml
[package]
name = "modbusim-rs"
version = "0.1.0"
edition = "2024"

[dependencies]
# Async runtime for TCP/Serial handling
tokio = { version = "1.53", features = ["full"] }

# Serialization for the HTML frontend communication
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"

# Modern, async web framework built on top of Tokio
axum = "0.7"
tower-http = { version = "0.7", features = ["cors"] }
===
[package]
name = "modbusim-rs"
version = "0.1.0"
edition = "2024"

[dependencies]
# Async runtime for TCP/Serial handling
tokio = { version = "1.53", features = ["full"] }

# Serialization for the HTML frontend communication
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"

# Modern, async web framework built on top of Tokio
axum = "0.8"
tower-http = { version = "0.7", features = ["cors", "fs"] }
```

---

### [plc.rs](file:///home/dev/PDEV/modbusim-rs/src/plc.rs) — PLC Memory & State
Complete rewrite adding:
- **`PlcConfig`** — response delay, disable writes, PDU size, register count
- **`PlcStats`** — packet RX/TX counters, errors, connected clients, uptime
- **`AppState`** — combines `PlcMemory` + `PlcConfig` + `PlcStats`
- **`SharedState`** — now wraps `AppState` instead of raw `PlcMemory`
- Bulk methods: `read_range()`, `write_range()`, `read_coils_packed()`, `write_coils_packed()`, `clear_all()`
- `RegisterType::from_str_label()` for parsing URL path segments

---

### [modbus.rs](file:///home/dev/PDEV/modbusim-rs/src/modbus.rs) — Modbus TCP Engine
Complete rewrite implementing all standard function codes:

| FC | Name | Notes |
|----|------|-------|
| 01 | Read Coils | Packed bit format |
| 02 | Read Discrete Inputs | Packed bit format |
| 03 | Read Holding Registers | Enhanced with PDU check |
| 04 | Read Input Registers | New |
| 05 | Write Single Coil | 0xFF00/0x0000 validation |
| 06 | Write Single Register | Enhanced |
| 0F | Write Multiple Coils | Packed bit unpacking |
| 10 | Write Multiple Registers | With length validation |
| 16 | Mask Write Register | AND/OR mask formula |

Also added:
- **Exception responses** (FC|0x80 + error code) for illegal function/address/value
- **Emulation config integration** — response delay, disable writes, PDU size limits
- **Statistics tracking** — RX/TX/error counters, connected client count

---

### [web.rs](file:///home/dev/PDEV/modbusim-rs/src/web.rs) — REST API
Expanded from 2 endpoints to 10:

| Method | Path | Description |
|--------|------|-------------|
| GET | `/api/registers` | Full memory dump (first 100) |
| GET | `/api/registers/{type}` | All registers of one type |
| GET | `/api/registers/{type}/{start}/{count}` | Read a range |
| POST | `/api/registers/write` | Write single register |
| POST | `/api/registers/write-bulk` | Write contiguous range |
| POST | `/api/registers/clear` | Zero all registers |
| GET | `/api/config` | Server configuration |
| POST | `/api/config` | Update configuration |
| GET | `/api/stats` | Packet/connection stats |
| GET | `/api/status` | Server status overview |

All error responses return proper JSON with HTTP status codes. Static file serving via `ServeDir` with SPA fallback.

---

### [static/index.html](file:///home/dev/PDEV/modbusim-rs/static/index.html) — Dashboard
Single-page HTML dashboard with:
- **Dark industrial theme** (charcoal bg, neon-green/cyan/amber accents)
- **Register tabs** — switch between Coils, Discrete Inputs, Input Registers, Holding Registers
- **Paginated register grid** — address, decimal, hex, binary columns
- **Inline editing** — click any value to edit directly
- **Write panel** — sidebar form for quick writes
- **Config panel** — adjust response delay, toggle disable-writes, PDU size
- **Live stats footer** — RX/TX counters, errors, uptime
- **Auto-polling** — refreshes every 1.5s (toggleable)
- Vanilla JS + `fetch()`, no external frameworks

---

### [main.rs](file:///home/dev/PDEV/modbusim-rs/src/main.rs) — Entry Point
Updated to use `AppState` and print dashboard URL on startup.

## Verification Results

### Compilation
```
cargo check → ✅ 0 errors, 2 minor warnings (unused helpers kept for future use)
```

### API Tests (curl)
```
GET  /api/status                              → ✅ 200 JSON
GET  /api/config                              → ✅ 200 JSON
GET  /api/stats                               → ✅ 200 JSON
GET  /api/registers/HoldingRegister/0/5       → ✅ 200 JSON with values
POST /api/registers/write {addr:2, val:1234}  → ✅ 200 {ok:true}
GET  /api/registers/HoldingRegister/0/5       → ✅ value 1234 at addr 2 confirmed
GET  /                                        → ✅ 200 text/html (dashboard)
```

### Server Startup
```
🚀 Starting modbusim-rs — Modbus PLC Simulator
⚙️  Modbus TCP engine bound to: 0.0.0.0:5502
🌍 Web dashboard:  http://127.0.0.1:3000
📡 REST API base:  http://127.0.0.1:3000/api/
```
