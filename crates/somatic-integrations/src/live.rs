use serde::{Deserialize, Serialize};
use somatic_core::{ComponentId, EvaluatedLed, HardwareNodeId, LayerId, RuntimeConfig};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LiveProtocolError {
    #[error("No live Somatic-compatible controller connected")]
    Disconnected,
    #[error("Protocol error: {0}")]
    Protocol(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceIdentity {
    pub manufacturer: String,
    pub model: String,
    pub firmware_version: String,
    pub protocol_version: String,
    pub serial_number: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceTelemetry {
    pub uptime_ms: u64,
    pub scan_rate_hz: u32,
    pub cpu_load_pct: f32,
    pub active_layer: LayerId,
}

/// Extension point for live bidirectional controller configuration and LED streaming
/// (over MIDI SysEx, USB HID, or CDC Serial in future firmware adapters).
pub trait LiveDeviceProtocol: Send + Sync {
    fn probe_device(&mut self) -> Result<DeviceIdentity, LiveProtocolError>;
    fn push_runtime_config(&mut self, config: &RuntimeConfig) -> Result<(), LiveProtocolError>;
    fn stream_led_frame(&mut self, frame: &[EvaluatedLed]) -> Result<(), LiveProtocolError>;
    fn poll_telemetry(&mut self) -> Result<DeviceTelemetry, LiveProtocolError>;
}

/// Detected physical or MIDI input event during an interactive Hardware Learning session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum HardwareLearnEvent {
    GpioPinActivity {
        node_id: HardwareNodeId,
        pin_name: String,
    },
    MatrixActivity {
        matrix_id: String,
        row: usize,
        col: usize,
    },
    MidiActivity {
        channel: u8,
        summary: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HardwareLearnState {
    Idle,
    Listening {
        target_component: ComponentId,
        target_slot: String,
    },
    Captured {
        target_component: ComponentId,
        target_slot: String,
        event: HardwareLearnEvent,
    },
}

/// Stateful controller for Hardware Learning workflows:
/// select a component on the canvas -> enter Learn mode -> actuate the physical control -> bind.
#[derive(Clone, Debug)]
pub struct HardwareLearnSession {
    pub state: HardwareLearnState,
}

impl Default for HardwareLearnSession {
    fn default() -> Self {
        Self {
            state: HardwareLearnState::Idle,
        }
    }
}

impl HardwareLearnSession {
    pub fn start_listening(&mut self, component_id: ComponentId, slot_id: impl Into<String>) {
        self.state = HardwareLearnState::Listening {
            target_component: component_id,
            target_slot: slot_id.into(),
        };
    }

    pub fn feed_event(&mut self, event: HardwareLearnEvent) -> bool {
        if let HardwareLearnState::Listening {
            target_component,
            target_slot,
        } = &self.state
        {
            self.state = HardwareLearnState::Captured {
                target_component: target_component.clone(),
                target_slot: target_slot.clone(),
                event,
            };
            true
        } else {
            false
        }
    }

    pub fn cancel(&mut self) {
        self.state = HardwareLearnState::Idle;
    }
}
