use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;

use crate::plc::{RegisterType, SharedState};

// ---------------------------------------------------------------------------
// Request / Response DTOs
// ---------------------------------------------------------------------------

/// Write a single register
#[derive(Deserialize)]
pub struct WriteRegisterRequest {
    pub reg_type: RegisterType,
    pub address: usize,
    pub value: u16,
}

/// Write multiple registers at once
#[derive(Deserialize)]
pub struct WriteBulkRequest {
    pub reg_type: RegisterType,
    pub start: usize,
    pub values: Vec<u16>,
}

/// Partial config update
#[derive(Deserialize)]
pub struct ConfigUpdateRequest {
    pub response_delay_ms: Option<u64>,
    pub disable_writes: Option<bool>,
    pub pdu_size: Option<usize>,
}

/// Standard JSON error body
#[derive(Serialize)]
struct ApiError {
    error: String,
}

/// Server status response
#[derive(Serialize)]
struct ServerStatus {
    uptime_secs: u64,
    modbus_port: String,
    web_port: String,
    connected_clients: u64,
    register_count: usize,
}

/// Register range read response
#[derive(Serialize)]
struct RegisterRangeResponse {
    reg_type: RegisterType,
    start: usize,
    count: usize,
    values: Vec<u16>,
}

/// Stats response (with computed uptime)
#[derive(Serialize)]
struct StatsResponse {
    packets_received: u64,
    packets_sent: u64,
    errors: u64,
    connected_clients: u64,
    uptime_secs: u64,
}

// ---------------------------------------------------------------------------
// Router construction
// ---------------------------------------------------------------------------

/// Build the Axum router with all API routes and static file serving
pub fn create_router(shared_state: SharedState) -> Router {
    // Concrete register endpoints (must be defined BEFORE parameterized ones)
    let api_routes = Router::new()
        .route("/api/registers", get(get_all_registers))
        .route("/api/registers/write", post(write_register_value))
        .route("/api/registers/write-bulk", post(write_bulk_registers))
        .route("/api/registers/clear", post(clear_all_registers))
        // Parameterized register endpoints
        .route("/api/registers/{reg_type}", get(get_registers_by_type))
        .route(
            "/api/registers/{reg_type}/{start}/{count}",
            get(get_register_range),
        )
        // Config endpoints
        .route("/api/config", get(get_config).post(update_config))
        // Stats / status
        .route("/api/stats", get(get_stats))
        .route("/api/status", get(get_status))
        .layer(CorsLayer::permissive())
        .with_state(shared_state);

    // Serve static files from ./static, but only as fallback for non-API paths
    let static_service = ServeDir::new("static").fallback(
        tower_http::services::ServeFile::new("static/index.html"),
    );

    api_routes.fallback_service(static_service)
}

// ---------------------------------------------------------------------------
// Handler implementations
// ---------------------------------------------------------------------------

/// GET /api/registers — Full memory dump (all 4 register types)
async fn get_all_registers(State(state): State<SharedState>) -> impl IntoResponse {
    let lock = state.read().await;
    Json(serde_json::json!({
        "coils": lock.memory.coils.iter().take(100).map(|&b| if b { 1u16 } else { 0 }).collect::<Vec<_>>(),
        "discrete_inputs": lock.memory.discrete_inputs.iter().take(100).map(|&b| if b { 1u16 } else { 0 }).collect::<Vec<_>>(),
        "input_registers": &lock.memory.input_registers[..100.min(lock.memory.input_registers.len())],
        "holding_registers": &lock.memory.holding_registers[..100.min(lock.memory.holding_registers.len())],
        "total_per_type": lock.config.register_count,
    }))
}

/// GET /api/registers/:reg_type — All registers of one type (first 1000)
async fn get_registers_by_type(
    State(state): State<SharedState>,
    Path(reg_type_str): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, Json<ApiError>)> {
    let reg_type = RegisterType::from_str_label(&reg_type_str).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ApiError {
                error: format!("Unknown register type: '{}'", reg_type_str),
            }),
        )
    })?;

    let lock = state.read().await;
    let limit = 1000.min(lock.memory.register_count(reg_type));
    let values = lock.memory.read_range(reg_type, 0, limit).unwrap_or_default();

    Ok(Json(RegisterRangeResponse {
        reg_type,
        start: 0,
        count: values.len(),
        values,
    }))
}

/// GET /api/registers/:reg_type/:start/:count — Read a range
async fn get_register_range(
    State(state): State<SharedState>,
    Path((reg_type_str, start, count)): Path<(String, usize, usize)>,
) -> Result<impl IntoResponse, (StatusCode, Json<ApiError>)> {
    let reg_type = RegisterType::from_str_label(&reg_type_str).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ApiError {
                error: format!("Unknown register type: '{}'", reg_type_str),
            }),
        )
    })?;

    let lock = state.read().await;
    let values = lock.memory.read_range(reg_type, start, count).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ApiError {
                error: format!(
                    "Address range {}-{} out of bounds (max {})",
                    start,
                    start + count,
                    lock.memory.register_count(reg_type)
                ),
            }),
        )
    })?;

    Ok(Json(RegisterRangeResponse {
        reg_type,
        start,
        count: values.len(),
        values,
    }))
}

/// POST /api/registers/write — Write a single register
async fn write_register_value(
    State(state): State<SharedState>,
    Json(payload): Json<WriteRegisterRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<ApiError>)> {
    let mut lock = state.write().await;

    if lock.config.disable_writes {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ApiError {
                error: "Writes are disabled via server configuration".into(),
            }),
        ));
    }

    lock.memory
        .write(payload.reg_type, payload.address, payload.value)
        .map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                Json(ApiError {
                    error: e.to_string(),
                }),
            )
        })?;

    println!(
        "📝 REST Write: {:?} [{}] -> {}",
        payload.reg_type, payload.address, payload.value
    );
    Ok((StatusCode::OK, Json(serde_json::json!({"ok": true}))))
}

/// POST /api/registers/write-bulk — Write multiple contiguous registers
async fn write_bulk_registers(
    State(state): State<SharedState>,
    Json(payload): Json<WriteBulkRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<ApiError>)> {
    let mut lock = state.write().await;

    if lock.config.disable_writes {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ApiError {
                error: "Writes are disabled via server configuration".into(),
            }),
        ));
    }

    lock.memory
        .write_range(payload.reg_type, payload.start, &payload.values)
        .map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                Json(ApiError {
                    error: e.to_string(),
                }),
            )
        })?;

    println!(
        "📝 REST Bulk Write: {:?} [{}..{}]",
        payload.reg_type,
        payload.start,
        payload.start + payload.values.len()
    );
    Ok((
        StatusCode::OK,
        Json(serde_json::json!({"ok": true, "count": payload.values.len()})),
    ))
}

/// POST /api/registers/clear — Zero all registers
async fn clear_all_registers(
    State(state): State<SharedState>,
) -> impl IntoResponse {
    let mut lock = state.write().await;
    lock.memory.clear_all();
    println!("🗑️  All registers cleared via REST API");
    (StatusCode::OK, Json(serde_json::json!({"ok": true})))
}

/// GET /api/config — Current server configuration
async fn get_config(State(state): State<SharedState>) -> impl IntoResponse {
    let lock = state.read().await;
    Json(lock.config.clone())
}

/// POST /api/config — Update server configuration (partial)
async fn update_config(
    State(state): State<SharedState>,
    Json(payload): Json<ConfigUpdateRequest>,
) -> impl IntoResponse {
    let mut lock = state.write().await;

    if let Some(delay) = payload.response_delay_ms {
        lock.config.response_delay_ms = delay;
    }
    if let Some(dw) = payload.disable_writes {
        lock.config.disable_writes = dw;
    }
    if let Some(pdu) = payload.pdu_size {
        lock.config.pdu_size = pdu;
    }

    println!("⚙️  Config updated via REST: {:?}", lock.config);
    (StatusCode::OK, Json(lock.config.clone()))
}

/// GET /api/stats — Packet and connection statistics
async fn get_stats(State(state): State<SharedState>) -> impl IntoResponse {
    let lock = state.read().await;
    Json(StatsResponse {
        packets_received: lock.stats.packets_received,
        packets_sent: lock.stats.packets_sent,
        errors: lock.stats.errors,
        connected_clients: lock.stats.connected_clients,
        uptime_secs: lock.stats.uptime_secs(),
    })
}

/// GET /api/status — Server status overview
async fn get_status(State(state): State<SharedState>) -> impl IntoResponse {
    let lock = state.read().await;
    Json(ServerStatus {
        uptime_secs: lock.stats.uptime_secs(),
        modbus_port: "502".into(),
        web_port: "3000".into(),
        connected_clients: lock.stats.connected_clients,
        register_count: lock.config.register_count,
    })
}
