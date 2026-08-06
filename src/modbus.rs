use tokio::net::{TcpListener, TcpStream};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use crate::plc::{SharedState, RegisterType};

/// Starts the industrial Modbus TCP server loop
pub async fn start_server(shared_state: SharedState, bind_address: &str) {
    let listener = TcpListener::bind(bind_address).await.expect("Failed to bind Modbus TCP port");
    println!("⚙️  Modbus TCP Engine listening actively on: {}", bind_address);

    loop {
        // Accept incoming client requests (e.g., from PLCs, SCADA, or HMIs)
        if let Ok((stream, addr)) = listener.accept().await {
            println!("🔌 Modbus Master Connected from: {}", addr);
            let state_clone = shared_state.clone();
            
            // Spawn an isolated async green thread for every single connection
            tokio::spawn(async move {
                handle_client(stream, state_clone).await;
            });
        }
    }
}

/// Parses raw binary frames according to the Modbus TCP standard specification
async fn handle_client(mut stream: TcpStream, state: SharedState) {
    let mut buffer = vec![0u8; 260]; // Max allowed Modbus ADU size is 260 bytes

    loop {
        // 1. Read the incoming packet stream
        let bytes_read = match stream.read(&mut buffer).await {
            Ok(0) => break, // Connection dropped gracefully by client
            Ok(n) => n,
            Err(_) => break, // Socket connection error occurred
        };

        // 2. Validate basic Modbus TCP Minimum Header requirements (7 bytes minimum MBAP)
        if bytes_read < 7 { continue; }

        let transaction_id = u16::from_be_bytes([buffer[0], buffer[1]]);
        let protocol_id = u16::from_be_bytes([buffer[2], buffer[3]]);
        let length = u16::from_be_bytes([buffer[4], buffer[5]]);
        let unit_id = buffer[6];
        let function_code = buffer[7];

        // Sanity Check: Protocol ID must be 0 for standard Modbus TCP
        if protocol_id != 0 { continue; }

        // 3. Process supported function requests using pattern matching
        match function_code {
            3 => { // Read Holding Registers
                if bytes_read >= 12 {
                    let start_address = u16::from_be_bytes([buffer[8], buffer[9]]) as usize;
                    let quantity = u16::from_be_bytes([buffer[10], buffer[11]]) as usize;
                    
                    println!("📥 Modbus Read request: {} Holding Registers starting at address {}", quantity, start_address);

                    let plc = state.read().await;
                    let mut data_bytes = Vec::new();
                    
                    for i in 0..quantity {
                        let value = plc.read(RegisterType::HoldingRegister, start_address + i).unwrap_or(0);
                        data_bytes.extend_from_slice(&value.to_be_bytes());
                    }

                    // Build and dispatch Response Frame payload back to sender
                    let mut response = Vec::new();
                    response.extend_from_slice(&transaction_id.to_be_bytes());
                    response.extend_from_slice(&0u16.to_be_bytes()); // Protocol ID
                    response.extend_from_slice(&((data_bytes.len() + 2) as u16).to_be_bytes()); // Frame Length
                    response.push(unit_id);
                    response.push(function_code);
                    response.push(data_bytes.len() as u8); // Byte Count field
                    response.extend(data_bytes);

                    let _ = stream.write_all(&response).await;
                }
            }
            6 => { // Preset/Write Single Holding Register
                if bytes_read >= 12 {
                    let address = u16::from_be_bytes([buffer[8], buffer[9]]) as usize;
                    let value = u16::from_be_bytes([buffer[10], buffer[11]]);

                    println!("📥 Modbus Write request: Holding Register [{}] -> Value: {}", address, value);

                    let mut plc = state.write().await;
                    let write_result = plc.write(RegisterType::HoldingRegister, address, value);

                    if write_result.is_ok() {
                        // Modbus echo rule: Echo back the exact incoming packet to confirm successful execution
                        let mut response = buffer[0..12].to_vec();
                        // Update the internal payload size header to match 
                        response[5] = 6; 
                        let _ = stream.write_all(&response).await;
                    }
                }
            }
            unsupported => {
                println!("⚠️  Received unsupported Modbus Function Code request identifier: {}", unsupported);
                // Future extension step: Add standard exception response handling packets here
            }
        }
    }
    println!("🔌 Modbus Master client connection dropped.");
}
