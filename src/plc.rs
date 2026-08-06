use serde::{Serialize, Deserialize};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::RwLock;

// ---------------------------------------------------------------------------
// 1. Modbus register type enum
// ---------------------------------------------------------------------------
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum RegisterType {
    Coil,             // Discrete Read/Write (0xxxx)
    DiscreteInput,    // Discrete Read-Only  (1xxxx)
    InputRegister,    // 16-bit Read-Only     (3xxxx)
    HoldingRegister,  // 16-bit Read/Write    (4xxxx)
}

impl RegisterType {
    /// Parse a URL path segment into a RegisterType
    pub fn from_str_label(s: &str) -> Option<Self> {
        match s {
            "Coil" | "coil" | "coils" => Some(Self::Coil),
            "DiscreteInput" | "discrete_input" | "discrete-input" | "discrete_inputs" => {
                Some(Self::DiscreteInput)
            }
            "InputRegister" | "input_register" | "input-register" | "input_registers" => {
                Some(Self::InputRegister)
            }
            "HoldingRegister" | "holding_register" | "holding-register" | "holding_registers" => {
                Some(Self::HoldingRegister)
            }
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// 2. PLC Memory bank
// ---------------------------------------------------------------------------
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PlcMemory {
    pub coils: Vec<bool>,
    pub discrete_inputs: Vec<bool>,
    pub input_registers: Vec<u16>,
    pub holding_registers: Vec<u16>,
}

impl PlcMemory {
    /// Create a new PLC memory bank with the given register count per type
    pub fn new(size: usize) -> Self {
        Self {
            coils: vec![false; size],
            discrete_inputs: vec![false; size],
            input_registers: vec![0; size],
            holding_registers: vec![0; size],
        }
    }

    /// Safe single-register read returning the value as u16
    pub fn read(&self, reg_type: RegisterType, address: usize) -> Option<u16> {
        match reg_type {
            RegisterType::Coil => self.coils.get(address).map(|&b| if b { 1 } else { 0 }),
            RegisterType::DiscreteInput => {
                self.discrete_inputs.get(address).map(|&b| if b { 1 } else { 0 })
            }
            RegisterType::InputRegister => self.input_registers.get(address).copied(),
            RegisterType::HoldingRegister => self.holding_registers.get(address).copied(),
        }
    }

    /// Read a contiguous range of registers, returning them as Vec<u16>
    pub fn read_range(
        &self,
        reg_type: RegisterType,
        start: usize,
        count: usize,
    ) -> Option<Vec<u16>> {
        if count == 0 {
            return Some(Vec::new());
        }
        let end = start + count;
        match reg_type {
            RegisterType::Coil => {
                if end > self.coils.len() {
                    return None;
                }
                Some(
                    self.coils[start..end]
                        .iter()
                        .map(|&b| if b { 1 } else { 0 })
                        .collect(),
                )
            }
            RegisterType::DiscreteInput => {
                if end > self.discrete_inputs.len() {
                    return None;
                }
                Some(
                    self.discrete_inputs[start..end]
                        .iter()
                        .map(|&b| if b { 1 } else { 0 })
                        .collect(),
                )
            }
            RegisterType::InputRegister => {
                if end > self.input_registers.len() {
                    return None;
                }
                Some(self.input_registers[start..end].to_vec())
            }
            RegisterType::HoldingRegister => {
                if end > self.holding_registers.len() {
                    return None;
                }
                Some(self.holding_registers[start..end].to_vec())
            }
        }
    }

    /// Safe single-register write
    pub fn write(
        &mut self,
        reg_type: RegisterType,
        address: usize,
        value: u16,
    ) -> Result<(), &'static str> {
        match reg_type {
            RegisterType::Coil => {
                if let Some(coil) = self.coils.get_mut(address) {
                    *coil = value != 0;
                    Ok(())
                } else {
                    Err("Coil address out of bounds")
                }
            }
            RegisterType::DiscreteInput => {
                if let Some(di) = self.discrete_inputs.get_mut(address) {
                    *di = value != 0;
                    Ok(())
                } else {
                    Err("Discrete Input address out of bounds")
                }
            }
            RegisterType::InputRegister => {
                if let Some(reg) = self.input_registers.get_mut(address) {
                    *reg = value;
                    Ok(())
                } else {
                    Err("Input Register address out of bounds")
                }
            }
            RegisterType::HoldingRegister => {
                if let Some(reg) = self.holding_registers.get_mut(address) {
                    *reg = value;
                    Ok(())
                } else {
                    Err("Holding Register address out of bounds")
                }
            }
        }
    }

    /// Write a contiguous range of u16 values starting at `start`
    pub fn write_range(
        &mut self,
        reg_type: RegisterType,
        start: usize,
        values: &[u16],
    ) -> Result<(), &'static str> {
        for (i, &val) in values.iter().enumerate() {
            self.write(reg_type, start + i, val)?;
        }
        Ok(())
    }

    /// Read a single coil/discrete as a bool
    pub fn read_bool(&self, reg_type: RegisterType, address: usize) -> Option<bool> {
        match reg_type {
            RegisterType::Coil => self.coils.get(address).copied(),
            RegisterType::DiscreteInput => self.discrete_inputs.get(address).copied(),
            _ => self.read(reg_type, address).map(|v| v != 0),
        }
    }

    /// Read coils as packed bytes (Modbus FC01/02 format)
    pub fn read_coils_packed(
        &self,
        reg_type: RegisterType,
        start: usize,
        count: usize,
    ) -> Option<Vec<u8>> {
        let bits: &[bool] = match reg_type {
            RegisterType::Coil => &self.coils,
            RegisterType::DiscreteInput => &self.discrete_inputs,
            _ => return None,
        };
        if start + count > bits.len() {
            return None;
        }
        let num_bytes = (count + 7) / 8;
        let mut packed = vec![0u8; num_bytes];
        for i in 0..count {
            if bits[start + i] {
                packed[i / 8] |= 1 << (i % 8);
            }
        }
        Some(packed)
    }

    /// Write coils from packed bytes (Modbus FC0F format)
    pub fn write_coils_packed(
        &mut self,
        start: usize,
        count: usize,
        data: &[u8],
    ) -> Result<(), &'static str> {
        if start + count > self.coils.len() {
            return Err("Coil address out of bounds");
        }
        for i in 0..count {
            let byte_idx = i / 8;
            let bit_idx = i % 8;
            if byte_idx < data.len() {
                self.coils[start + i] = (data[byte_idx] >> bit_idx) & 1 == 1;
            }
        }
        Ok(())
    }

    /// Clear all registers back to zero / false
    pub fn clear_all(&mut self) {
        self.coils.fill(false);
        self.discrete_inputs.fill(false);
        self.input_registers.fill(0);
        self.holding_registers.fill(0);
    }

    /// Get the size (count) of a specific register type
    pub fn register_count(&self, reg_type: RegisterType) -> usize {
        match reg_type {
            RegisterType::Coil => self.coils.len(),
            RegisterType::DiscreteInput => self.discrete_inputs.len(),
            RegisterType::InputRegister => self.input_registers.len(),
            RegisterType::HoldingRegister => self.holding_registers.len(),
        }
    }
}

// ---------------------------------------------------------------------------
// 3. Server configuration
// ---------------------------------------------------------------------------
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PlcConfig {
    /// Response delay in milliseconds (simulates I/O latency)
    pub response_delay_ms: u64,
    /// When true, all Modbus write requests are rejected
    pub disable_writes: bool,
    /// Maximum PDU data size in bytes (default 252)
    pub pdu_size: usize,
    /// Number of registers per type
    pub register_count: usize,
}

impl Default for PlcConfig {
    fn default() -> Self {
        Self {
            response_delay_ms: 0,
            disable_writes: false,
            pdu_size: 252,
            register_count: 10_000,
        }
    }
}

// ---------------------------------------------------------------------------
// 4. Runtime statistics
// ---------------------------------------------------------------------------
#[derive(Debug, Serialize, Clone)]
pub struct PlcStats {
    pub packets_received: u64,
    pub packets_sent: u64,
    pub errors: u64,
    pub connected_clients: u64,
    #[serde(skip)]
    pub start_time: Instant,
}

impl Default for PlcStats {
    fn default() -> Self {
        Self {
            packets_received: 0,
            packets_sent: 0,
            errors: 0,
            connected_clients: 0,
            start_time: Instant::now(),
        }
    }
}

impl PlcStats {
    /// Uptime in whole seconds
    pub fn uptime_secs(&self) -> u64 {
        self.start_time.elapsed().as_secs()
    }
}

// ---------------------------------------------------------------------------
// 5. Combined application state
// ---------------------------------------------------------------------------
#[derive(Debug)]
pub struct AppState {
    pub memory: PlcMemory,
    pub config: PlcConfig,
    pub stats: PlcStats,
}

impl AppState {
    pub fn new(register_count: usize) -> Self {
        let config = PlcConfig {
            register_count,
            ..PlcConfig::default()
        };
        Self {
            memory: PlcMemory::new(register_count),
            config,
            stats: PlcStats::default(),
        }
    }
}

/// Thread-safe shared state for async application
pub type SharedState = Arc<RwLock<AppState>>;
