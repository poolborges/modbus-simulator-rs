mod plc;
mod web;

use std::sync::Arc;
use tokio::sync::RwLock;
use plc::PlcMemory;

#[tokio::main]
async fn main() {
    println!("🚀 Starting completely isolated modbusim-rs engine...");

    // 1. Set up a standard Modbus grid size (e.g., 10,000 registers)
    let plc_state = Arc::new(RwLock::new(PlcMemory::new(10000)));

    // 2. Build our app routing schema using web endpoints
    let app = web::create_router(plc_state.clone());

    // 3. Open our web listener bound onto port 3000
    let web_address = "127.0.0.1:3000";
    let listener = tokio::net::TcpListener::bind(web_address).await.unwrap();
    println!("🌍 Dashboard server broadcasting registers at http://{}", web_address);
    
    axum::serve(listener, app).await.unwrap();
}
