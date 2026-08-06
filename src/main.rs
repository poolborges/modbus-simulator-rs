mod plc;
mod web;
mod modbus;

use std::sync::Arc;
use tokio::sync::RwLock;
use plc::PlcMemory;

#[tokio::main]
async fn main() {
    println!("🚀 Starting completely isolated modbusim-rs engine...");

    // 1. Set up a standard Modbus grid size (e.g., 10,000 registers)
    let plc_state = Arc::new(RwLock::new(PlcMemory::new(10000)));

    // Clone the atomic pointer reference context across thread bounds cleanly
    let modbus_state = plc_state.clone();

    // 2. Fire up the industrial Modbus engine task into the asynchronous background pool
    let modbus_address = "127.0.0.1:502";
    tokio::spawn(async move {
        // Port 502 typically requires root/admin privilege access on Unix platforms. 
        // For safe standard development use, you can switch this locally to 5502 if needed.
        modbus::start_server(modbus_state, modbus_address).await;
    });
    println!("⚙️  Modbus TCP Engine listening actively on: {}", modbus_address);

    // 3. Build and launch our app web dashboard server routing layout maps
    let web_address = "127.0.0.1:3000";
    let listener = tokio::net::TcpListener::bind(web_address).await.unwrap();
    println!("🌍 Dashboard server broadcasting registers at http://{}", web_address);
    
    let app = web::create_router(plc_state.clone());
    axum::serve(listener, app).await.unwrap();
}
