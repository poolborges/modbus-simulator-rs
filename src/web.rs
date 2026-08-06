use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use tower_http::cors::CorsLayer;
use crate::plc::{SharedState, RegisterType};

// Schema layout mapped from client UI forms
#[derive(Deserialize)]
pub struct WriteRegisterRequest {
    pub reg_type: RegisterType,
    pub address: usize,
    pub value: u16,
}

/// Dynamic routing map construction
pub fn create_router(shared_state: SharedState) -> Router {
    Router::new()
        .route("/api/registers", get(get_all_registers))
        .route("/api/registers/write", post(write_register_value))
        .layer(CorsLayer::permissive()) // Crucial for locally file-hosted HTML interfaces
        .with_state(shared_state)
}

// GET /api/registers
async fn get_all_registers(State(state): State<SharedState>) -> Json<crate::plc::PlcMemory> {
    let lock = state.read().await;
    Json((*lock).clone())
}

// POST /api/registers/write
async fn write_register_value(
    State(state): State<SharedState>,
    Json(payload): Json<WriteRegisterRequest>,
) -> Result<&'static str, &'static str> {
    let mut lock = state.write().await;
    
    match lock.write(payload.reg_type, payload.address, payload.value) {
        Ok(_) => {
            println!("📝 UI Forced Write: {:?} [{}] -> {}", payload.reg_type, payload.address, payload.value);
            Ok("Value stored successfully")
        }
        Err(err) => Err(err)
    }
}
