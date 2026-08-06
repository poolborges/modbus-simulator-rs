use tokio::net::{TcpListener, TcpStream};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use crate::plc::{SharedState, RegisterType};

// ---------------------------------------------------------------------------
// Modbus function codes (from original MOD232CommsProcessor.h)
// ---------------------------------------------------------------------------
const FC_READ_COILS: u8 = 0x01;
const FC_READ_DISCRETE_INPUTS: u8 = 0x02;
const FC_READ_HOLDING_REGISTERS: u8 = 0x03;
const FC_READ_INPUT_REGISTERS: u8 = 0x04;
const FC_WRITE_SINGLE_COIL: u8 = 0x05;
const FC_WRITE_SINGLE_REGISTER: u8 = 0x06;
const FC_WRITE_MULTIPLE_COILS: u8 = 0x0F;
const FC_WRITE_MULTIPLE_REGISTERS: u8 = 0x10;
const FC_MASK_WRITE_REGISTER: u8 = 0x16;

// Modbus exception codes
const EX_ILLEGAL_FUNCTION: u8 = 0x01;
const EX_ILLEGAL_DATA_ADDRESS: u8 = 0x02;
const EX_ILLEGAL_DATA_VALUE: u8 = 0x03;
const EX_SERVER_DEVICE_BUSY: u8 = 0x06;

/// Starts the industrial Modbus TCP server loop
pub async fn start_server(shared_state: SharedState, bind_address: &str) {
    let listener = TcpListener::bind(bind_address)
        .await
        .expect("Failed to bind Modbus TCP port");
    println!("⚙️  Modbus TCP Engine listening actively on: {}", bind_address);

    loop {
        if let Ok((stream, addr)) = listener.accept().await {
            println!("🔌 Modbus Master Connected from: {}", addr);

            // Increment connected clients
            {
                let mut state = shared_state.write().await;
                state.stats.connected_clients += 1;
            }

            let state_clone = shared_state.clone();
            tokio::spawn(async move {
                handle_client(stream, state_clone.clone()).await;

                // Decrement on disconnect
                let mut state = state_clone.write().await;
                state.stats.connected_clients = state.stats.connected_clients.saturating_sub(1);
                println!("🔌 Modbus Master client connection dropped.");
            });
        }
    }
}

/// Build a Modbus exception response frame
fn build_exception(transaction_id: u16, unit_id: u8, function_code: u8, exception_code: u8) -> Vec<u8> {
    let mut resp = Vec::with_capacity(9);
    resp.extend_from_slice(&transaction_id.to_be_bytes());
    resp.extend_from_slice(&0u16.to_be_bytes()); // Protocol ID
    resp.extend_from_slice(&3u16.to_be_bytes()); // Length: unit_id + error_fc + exception_code
    resp.push(unit_id);
    resp.push(function_code | 0x80); // Error flag
    resp.push(exception_code);
    resp
}

/// Build the MBAP header prefix (transaction_id, protocol_id=0, length)
fn mbap_header(transaction_id: u16, unit_id: u8, payload_len: usize) -> Vec<u8> {
    let mut hdr = Vec::with_capacity(7 + payload_len);
    hdr.extend_from_slice(&transaction_id.to_be_bytes());
    hdr.extend_from_slice(&0u16.to_be_bytes()); // Protocol ID
    // Length = unit_id(1) + function_code(1) + rest
    hdr.extend_from_slice(&((payload_len + 1) as u16).to_be_bytes());
    hdr.push(unit_id);
    hdr
}

/// Parses and handles Modbus TCP frames from a single client connection
async fn handle_client(mut stream: TcpStream, state: SharedState) {
    let mut buffer = vec![0u8; 2048]; // Large buffer for multi-register writes

    loop {
        // 1. Read the incoming packet stream
        let bytes_read = match stream.read(&mut buffer).await {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => break,
        };

        // 2. Validate Modbus TCP Minimum Header (7 bytes MBAP + at least FC byte)
        if bytes_read < 8 {
            continue;
        }

        let transaction_id = u16::from_be_bytes([buffer[0], buffer[1]]);
        let protocol_id = u16::from_be_bytes([buffer[2], buffer[3]]);
        let _length = u16::from_be_bytes([buffer[4], buffer[5]]);
        let unit_id = buffer[6];
        let function_code = buffer[7];

        // Sanity: Protocol ID must be 0 for Modbus TCP
        if protocol_id != 0 {
            continue;
        }

        // Increment RX counter
        {
            let mut st = state.write().await;
            st.stats.packets_received += 1;
        }

        // Read config snapshot
        let (response_delay_ms, disable_writes, pdu_size) = {
            let st = state.read().await;
            (
                st.config.response_delay_ms,
                st.config.disable_writes,
                st.config.pdu_size,
            )
        };

        // Simulate I/O / network delay
        if response_delay_ms > 0 {
            tokio::time::sleep(tokio::time::Duration::from_millis(response_delay_ms)).await;
        }

        // 3. Process the request
        let response: Vec<u8> = match function_code {
            // ---------------------------------------------------------------
            // FC 01: Read Coils
            // ---------------------------------------------------------------
            FC_READ_COILS => {
                if bytes_read < 12 {
                    build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                } else {
                    let start = u16::from_be_bytes([buffer[8], buffer[9]]) as usize;
                    let quantity = u16::from_be_bytes([buffer[10], buffer[11]]) as usize;

                    if quantity == 0 || quantity > 2000 {
                        build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                    } else {
                        let plc = state.read().await;
                        match plc.memory.read_coils_packed(RegisterType::Coil, start, quantity) {
                            Some(packed) => {
                                let byte_count = packed.len() as u8;
                                let mut resp = mbap_header(
                                    transaction_id,
                                    unit_id,
                                    1 + 1 + packed.len(), // FC + byte_count + data
                                );
                                resp.push(function_code);
                                resp.push(byte_count);
                                resp.extend_from_slice(&packed);
                                resp
                            }
                            None => build_exception(
                                transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_ADDRESS,
                            ),
                        }
                    }
                }
            }

            // ---------------------------------------------------------------
            // FC 02: Read Discrete Inputs
            // ---------------------------------------------------------------
            FC_READ_DISCRETE_INPUTS => {
                if bytes_read < 12 {
                    build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                } else {
                    let start = u16::from_be_bytes([buffer[8], buffer[9]]) as usize;
                    let quantity = u16::from_be_bytes([buffer[10], buffer[11]]) as usize;

                    if quantity == 0 || quantity > 2000 {
                        build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                    } else {
                        let plc = state.read().await;
                        match plc.memory.read_coils_packed(RegisterType::DiscreteInput, start, quantity)
                        {
                            Some(packed) => {
                                let byte_count = packed.len() as u8;
                                let mut resp = mbap_header(
                                    transaction_id,
                                    unit_id,
                                    1 + 1 + packed.len(),
                                );
                                resp.push(function_code);
                                resp.push(byte_count);
                                resp.extend_from_slice(&packed);
                                resp
                            }
                            None => build_exception(
                                transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_ADDRESS,
                            ),
                        }
                    }
                }
            }

            // ---------------------------------------------------------------
            // FC 03: Read Holding Registers
            // ---------------------------------------------------------------
            FC_READ_HOLDING_REGISTERS => {
                if bytes_read < 12 {
                    build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                } else {
                    let start = u16::from_be_bytes([buffer[8], buffer[9]]) as usize;
                    let quantity = u16::from_be_bytes([buffer[10], buffer[11]]) as usize;

                    if quantity == 0 || quantity > 125 {
                        build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                    } else if quantity * 2 > pdu_size {
                        build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                    } else {
                        let plc = state.read().await;
                        match plc.memory.read_range(RegisterType::HoldingRegister, start, quantity) {
                            Some(values) => {
                                let byte_count = (values.len() * 2) as u8;
                                let mut resp = mbap_header(
                                    transaction_id,
                                    unit_id,
                                    1 + 1 + values.len() * 2,
                                );
                                resp.push(function_code);
                                resp.push(byte_count);
                                for v in &values {
                                    resp.extend_from_slice(&v.to_be_bytes());
                                }
                                resp
                            }
                            None => build_exception(
                                transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_ADDRESS,
                            ),
                        }
                    }
                }
            }

            // ---------------------------------------------------------------
            // FC 04: Read Input Registers
            // ---------------------------------------------------------------
            FC_READ_INPUT_REGISTERS => {
                if bytes_read < 12 {
                    build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                } else {
                    let start = u16::from_be_bytes([buffer[8], buffer[9]]) as usize;
                    let quantity = u16::from_be_bytes([buffer[10], buffer[11]]) as usize;

                    if quantity == 0 || quantity > 125 {
                        build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                    } else if quantity * 2 > pdu_size {
                        build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                    } else {
                        let plc = state.read().await;
                        match plc.memory.read_range(RegisterType::InputRegister, start, quantity) {
                            Some(values) => {
                                let byte_count = (values.len() * 2) as u8;
                                let mut resp = mbap_header(
                                    transaction_id,
                                    unit_id,
                                    1 + 1 + values.len() * 2,
                                );
                                resp.push(function_code);
                                resp.push(byte_count);
                                for v in &values {
                                    resp.extend_from_slice(&v.to_be_bytes());
                                }
                                resp
                            }
                            None => build_exception(
                                transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_ADDRESS,
                            ),
                        }
                    }
                }
            }

            // ---------------------------------------------------------------
            // FC 05: Write Single Coil
            // ---------------------------------------------------------------
            FC_WRITE_SINGLE_COIL => {
                if disable_writes {
                    build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_FUNCTION)
                } else if bytes_read < 12 {
                    build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                } else {
                    let address = u16::from_be_bytes([buffer[8], buffer[9]]) as usize;
                    let coil_value = u16::from_be_bytes([buffer[10], buffer[11]]);

                    // Per spec: 0xFF00 = ON, 0x0000 = OFF, anything else = error
                    if coil_value != 0xFF00 && coil_value != 0x0000 {
                        build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                    } else {
                        let mut plc = state.write().await;
                        let val: u16 = if coil_value == 0xFF00 { 1 } else { 0 };
                        match plc.memory.write(RegisterType::Coil, address, val) {
                            Ok(_) => {
                                println!(
                                    "📥 Modbus FC05: Write Coil [{}] -> {}",
                                    address,
                                    val != 0
                                );
                                // Echo request back as confirmation
                                buffer[..12].to_vec()
                            }
                            Err(_) => build_exception(
                                transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_ADDRESS,
                            ),
                        }
                    }
                }
            }

            // ---------------------------------------------------------------
            // FC 06: Write Single Holding Register
            // ---------------------------------------------------------------
            FC_WRITE_SINGLE_REGISTER => {
                if disable_writes {
                    build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_FUNCTION)
                } else if bytes_read < 12 {
                    build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                } else {
                    let address = u16::from_be_bytes([buffer[8], buffer[9]]) as usize;
                    let value = u16::from_be_bytes([buffer[10], buffer[11]]);

                    println!(
                        "📥 Modbus FC06: Write Holding Register [{}] -> {}",
                        address, value
                    );

                    let mut plc = state.write().await;
                    match plc.memory.write(RegisterType::HoldingRegister, address, value) {
                        Ok(_) => {
                            // Echo request back as confirmation
                            let mut resp = buffer[0..12].to_vec();
                            resp[5] = 6; // Fix length field
                            resp
                        }
                        Err(_) => build_exception(
                            transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_ADDRESS,
                        ),
                    }
                }
            }

            // ---------------------------------------------------------------
            // FC 0F (15): Write Multiple Coils
            // ---------------------------------------------------------------
            FC_WRITE_MULTIPLE_COILS => {
                if disable_writes {
                    build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_FUNCTION)
                } else if bytes_read < 13 {
                    build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                } else {
                    let start = u16::from_be_bytes([buffer[8], buffer[9]]) as usize;
                    let quantity = u16::from_be_bytes([buffer[10], buffer[11]]) as usize;
                    let byte_count = buffer[12] as usize;
                    let expected_bytes = (quantity + 7) / 8;

                    if quantity == 0
                        || quantity > 1968
                        || byte_count != expected_bytes
                        || bytes_read < 13 + byte_count
                    {
                        build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                    } else {
                        let data = &buffer[13..13 + byte_count];
                        let mut plc = state.write().await;
                        match plc.memory.write_coils_packed(start, quantity, data) {
                            Ok(_) => {
                                println!(
                                    "📥 Modbus FC0F: Write {} Coils starting at [{}]",
                                    quantity, start
                                );
                                // Response: echo start address and quantity
                                let mut resp = mbap_header(transaction_id, unit_id, 1 + 4);
                                resp.push(function_code);
                                resp.extend_from_slice(&(start as u16).to_be_bytes());
                                resp.extend_from_slice(&(quantity as u16).to_be_bytes());
                                resp
                            }
                            Err(_) => build_exception(
                                transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_ADDRESS,
                            ),
                        }
                    }
                }
            }

            // ---------------------------------------------------------------
            // FC 10 (16): Write Multiple Holding Registers
            // ---------------------------------------------------------------
            FC_WRITE_MULTIPLE_REGISTERS => {
                if disable_writes {
                    build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_FUNCTION)
                } else if bytes_read < 13 {
                    build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                } else {
                    let start = u16::from_be_bytes([buffer[8], buffer[9]]) as usize;
                    let quantity = u16::from_be_bytes([buffer[10], buffer[11]]) as usize;
                    let byte_count = buffer[12] as usize;

                    if quantity == 0
                        || quantity > 123
                        || byte_count != quantity * 2
                        || bytes_read < 13 + byte_count
                    {
                        build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                    } else if quantity * 2 > pdu_size {
                        build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                    } else {
                        let mut values = Vec::with_capacity(quantity);
                        for i in 0..quantity {
                            let offset = 13 + i * 2;
                            values.push(u16::from_be_bytes([buffer[offset], buffer[offset + 1]]));
                        }

                        let mut plc = state.write().await;
                        match plc
                            .memory
                            .write_range(RegisterType::HoldingRegister, start, &values)
                        {
                            Ok(_) => {
                                println!(
                                    "📥 Modbus FC10: Write {} Holding Registers starting at [{}]",
                                    quantity, start
                                );
                                let mut resp = mbap_header(transaction_id, unit_id, 1 + 4);
                                resp.push(function_code);
                                resp.extend_from_slice(&(start as u16).to_be_bytes());
                                resp.extend_from_slice(&(quantity as u16).to_be_bytes());
                                resp
                            }
                            Err(_) => build_exception(
                                transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_ADDRESS,
                            ),
                        }
                    }
                }
            }

            // ---------------------------------------------------------------
            // FC 16 (22): Mask Write Holding Register
            // ---------------------------------------------------------------
            FC_MASK_WRITE_REGISTER => {
                if disable_writes {
                    build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_FUNCTION)
                } else if bytes_read < 14 {
                    build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_DATA_VALUE)
                } else {
                    let address = u16::from_be_bytes([buffer[8], buffer[9]]) as usize;
                    let and_mask = u16::from_be_bytes([buffer[10], buffer[11]]);
                    let or_mask = u16::from_be_bytes([buffer[12], buffer[13]]);

                    let mut plc = state.write().await;
                    match plc.memory.read(RegisterType::HoldingRegister, address) {
                        Some(current) => {
                            // Result = (Current AND And_Mask) OR (Or_Mask AND (NOT And_Mask))
                            let new_val = (current & and_mask) | (or_mask & !and_mask);
                            match plc.memory.write(RegisterType::HoldingRegister, address, new_val)
                            {
                                Ok(_) => {
                                    println!(
                                        "📥 Modbus FC16: Mask Write Register [{}]: {} -> {} (AND={:#06x}, OR={:#06x})",
                                        address, current, new_val, and_mask, or_mask
                                    );
                                    // Echo request back
                                    buffer[..14].to_vec()
                                }
                                Err(_) => build_exception(
                                    transaction_id,
                                    unit_id,
                                    function_code,
                                    EX_ILLEGAL_DATA_ADDRESS,
                                ),
                            }
                        }
                        None => build_exception(
                            transaction_id,
                            unit_id,
                            function_code,
                            EX_ILLEGAL_DATA_ADDRESS,
                        ),
                    }
                }
            }

            // ---------------------------------------------------------------
            // Unsupported function code
            // ---------------------------------------------------------------
            unsupported => {
                println!(
                    "⚠️  Unsupported Modbus Function Code: 0x{:02X} ({})",
                    unsupported, unsupported
                );
                let mut st = state.write().await;
                st.stats.errors += 1;
                build_exception(transaction_id, unit_id, function_code, EX_ILLEGAL_FUNCTION)
            }
        };

        // 4. Send response
        if stream.write_all(&response).await.is_ok() {
            let mut st = state.write().await;
            st.stats.packets_sent += 1;
        }
    }
}
