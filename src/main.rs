mod plc;
mod web;
mod modbus;

use std::sync::Arc;
use tokio::sync::RwLock;
use plc::AppState;

#[tokio::main]
async fn main() {
    println!("🚀 Starting modbusim-rs — Modbus PLC Simulator");
    println!("   ─────────────────────────────────────────────");

    // 1. Initialize shared PLC state (10,000 registers per type)
    let app_state = Arc::new(RwLock::new(AppState::new(10_000)));

    // 2. Fire up the Modbus TCP engine in the background
    let modbus_address = "0.0.0.0:5502";
    let modbus_state = app_state.clone();
    tokio::spawn(async move {
        modbus::start_server(modbus_state, modbus_address).await;
    });
    println!("⚙️  Modbus TCP engine bound to: {}", modbus_address);

    // 3. Build and launch the web dashboard server
    let web_address = "0.0.0.0:3000";
    let listener = tokio::net::TcpListener::bind(web_address).await.unwrap();
    println!("🌍 Web dashboard:  http://127.0.0.1:3000");
    println!("📡 REST API base:  http://127.0.0.1:3000/api/");
    println!("   ─────────────────────────────────────────────");

    let app = web::create_router(app_state.clone());
    axum::serve(listener, app).await.unwrap();
}
