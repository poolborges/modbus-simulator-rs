use serde::{Serialize, Deserialize};
use std::sync::Arc;
use tokio::sync::RwLock;

// 1. Model the classic Modbus data components using an explicit Enum
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum RegisterType {
    Coil,             // Discrete Read/Write (0xxxx)
    DiscreteInput,    // Discrete Read-Only  (1xxxx)
    InputRegister,    // 16-bit Read-Only     (3xxxx)
    HoldingRegister,  // 16-bit Read/Write    (4xxxx)
}

// 2. Define the PLC Data Bank structure
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PlcMemory {
    pub coils: Vec<bool>,
    pub discrete_inputs: Vec<bool>,
    pub input_registers: Vec<u16>,
    pub holding_registers: Vec<u16>,
}

impl PlcMemory {
    // Initialize standard Modbus size constraints (e.g., 9999 registers each)
    pub fn new(size: usize) -> Self {
        Self {
            coils: vec![false; size],
            discrete_inputs: vec![false; size],
            input_registers: vec![0; size],
            holding_registers: vec![0; size],
        }
    }

    // A safe read method that handles boundaries gracefully without crashing (Null Safety)
    pub fn read(&self, reg_type: RegisterType, address: usize) -> Option<u16> {
        match reg_type {
            RegisterType::Coil => self.coils.get(address).map(|&b| if b { 1 } else { 0 }),
            RegisterType::DiscreteInput => self.discrete_inputs.get(address).map(|&b| if b { 1 } else { 0 }),
            RegisterType::InputRegister => self.input_registers.get(address).copied(),
            RegisterType::HoldingRegister => self.holding_registers.get(address).copied(),
        }
    }

    // A safe write method returning a Result to enforce error checking
    pub fn write(&mut self, reg_type: RegisterType, address: usize, value: u16) -> Result<(), &'static str> {
        match reg_type {
            RegisterType::Coil => {
                if let Some(coil) = self.coils.get_mut(address) {
                    *coil = value != 0;
                    Ok(())
                } else { Err("Coil address out of bounds") }
            }
            RegisterType::DiscreteInput => {
                if let Some(di) = self.discrete_inputs.get_mut(address) {
                    *di = value != 0;
                    Ok(())
                } else { Err("Discrete Input address out of bounds") }
            }
            RegisterType::InputRegister => {
                if let Some(reg) = self.input_registers.get_mut(address) {
                    *reg = value;
                    Ok(())
                } else { Err("Input Register address out of bounds") }
            }
            RegisterType::HoldingRegister => {
                if let Some(reg) = self.holding_registers.get_mut(address) {
                    *reg = value;
                    Ok(())
                } else { Err("Holding Register address out of bounds") }
            }
        }
    }
}

// Thread-safe type alias for async application sharing across scopes
pub type SharedState = Arc<RwLock<PlcMemory>>;
