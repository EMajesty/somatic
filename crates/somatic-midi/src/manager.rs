use crate::message::{MidiDirection, MidiMessage};
use chrono::{DateTime, Utc};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use thiserror::Error;

pub const VIRTUAL_LOOPBACK_PORT: &str = "Somatic Virtual Loopback";

#[derive(Debug, Error)]
pub enum MidiError {
    #[error("MIDI backend error: {0}")]
    Backend(String),
    #[error("MIDI port not found: {0}")]
    PortNotFound(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MidiPortInfo {
    pub name: String,
    pub is_virtual: bool,
}

#[derive(Clone, Debug)]
pub struct MidiLogEntry {
    pub seq: u64,
    pub timestamp: DateTime<Utc>,
    pub direction: MidiDirection,
    pub port_name: String,
    pub message: MidiMessage,
    pub raw_hex: String,
}

/// Manages OS MIDI devices (via `midir` when available) plus a built-in virtual loopback router,
/// and maintains a bounded monitor ring buffer for live inspection.
pub struct MidiManager {
    available_inputs: Vec<MidiPortInfo>,
    available_outputs: Vec<MidiPortInfo>,
    active_input_name: Option<String>,
    active_output_name: Option<String>,
    backend_status: String,
    monitor_log: VecDeque<MidiLogEntry>,
    max_log_entries: usize,
    next_seq: u64,
    incoming_queue: Arc<Mutex<VecDeque<(String, MidiMessage)>>>,
    #[cfg(feature = "live-midi")]
    _live_in_conn: Option<midir::MidiInputConnection<()>>,
    #[cfg(feature = "live-midi")]
    live_out_conn: Option<midir::MidiOutputConnection>,
}

impl Default for MidiManager {
    fn default() -> Self {
        Self::new()
    }
}

impl MidiManager {
    pub fn new() -> Self {
        let mut mgr = Self {
            available_inputs: Vec::new(),
            available_outputs: Vec::new(),
            active_input_name: Some(VIRTUAL_LOOPBACK_PORT.to_owned()),
            active_output_name: Some(VIRTUAL_LOOPBACK_PORT.to_owned()),
            backend_status: "Ready (Virtual Loopback active)".to_owned(),
            monitor_log: VecDeque::with_capacity(512),
            max_log_entries: 500,
            next_seq: 1,
            incoming_queue: Arc::new(Mutex::new(VecDeque::new())),
            #[cfg(feature = "live-midi")]
            _live_in_conn: None,
            #[cfg(feature = "live-midi")]
            live_out_conn: None,
        };
        mgr.refresh_ports();
        mgr
    }

    pub fn refresh_ports(&mut self) {
        self.available_inputs = vec![MidiPortInfo {
            name: VIRTUAL_LOOPBACK_PORT.to_owned(),
            is_virtual: true,
        }];
        self.available_outputs = vec![MidiPortInfo {
            name: VIRTUAL_LOOPBACK_PORT.to_owned(),
            is_virtual: true,
        }];

        #[cfg(feature = "live-midi")]
        {
            match midir::MidiInput::new("somatic-scan-in") {
                Ok(midi_in) => {
                    for port in midi_in.ports() {
                        if let Ok(name) = midi_in.port_name(&port) {
                            self.available_inputs.push(MidiPortInfo {
                                name,
                                is_virtual: false,
                            });
                        }
                    }
                }
                Err(err) => {
                    self.backend_status =
                        format!("Virtual mode (OS MIDI input unavailable: {err})");
                    return;
                }
            }

            match midir::MidiOutput::new("somatic-scan-out") {
                Ok(midi_out) => {
                    for port in midi_out.ports() {
                        if let Ok(name) = midi_out.port_name(&port) {
                            self.available_outputs.push(MidiPortInfo {
                                name,
                                is_virtual: false,
                            });
                        }
                    }
                    let hw_count =
                        (self.available_inputs.len() - 1) + (self.available_outputs.len() - 1);
                    self.backend_status =
                        format!("OS MIDI Ready ({hw_count} hardware port(s) + Virtual Loopback)");
                }
                Err(err) => {
                    self.backend_status =
                        format!("Virtual mode (OS MIDI output unavailable: {err})");
                }
            }
        }
    }

    pub fn inputs(&self) -> &[MidiPortInfo] {
        &self.available_inputs
    }

    pub fn outputs(&self) -> &[MidiPortInfo] {
        &self.available_outputs
    }

    pub fn active_input(&self) -> Option<&str> {
        self.active_input_name.as_deref()
    }

    pub fn active_output(&self) -> Option<&str> {
        self.active_output_name.as_deref()
    }

    pub fn backend_status(&self) -> &str {
        &self.backend_status
    }

    pub fn log_entries(&self) -> &VecDeque<MidiLogEntry> {
        &self.monitor_log
    }

    pub fn clear_log(&mut self) {
        self.monitor_log.clear();
    }

    pub fn disconnect_input(&mut self) {
        #[cfg(feature = "live-midi")]
        {
            self._live_in_conn = None;
        }
        self.active_input_name = None;
    }

    pub fn disconnect_output(&mut self) {
        #[cfg(feature = "live-midi")]
        {
            self.live_out_conn = None;
        }
        self.active_output_name = None;
    }

    pub fn connect_input(&mut self, port_name: &str) -> Result<(), MidiError> {
        self.disconnect_input();
        if port_name == VIRTUAL_LOOPBACK_PORT {
            self.active_input_name = Some(VIRTUAL_LOOPBACK_PORT.to_owned());
            return Ok(());
        }

        #[cfg(feature = "live-midi")]
        {
            let midi_in = midir::MidiInput::new("somatic-in")
                .map_err(|e| MidiError::Backend(e.to_string()))?;
            let target = midi_in
                .ports()
                .into_iter()
                .find(|p| midi_in.port_name(p).ok().as_deref() == Some(port_name))
                .ok_or_else(|| MidiError::PortNotFound(port_name.to_owned()))?;

            let queue = Arc::clone(&self.incoming_queue);
            let pname = port_name.to_owned();
            let conn = midi_in
                .connect(
                    &target,
                    "somatic-rx",
                    move |_ts, bytes, _| {
                        if let Some(msg) = MidiMessage::from_bytes(bytes)
                            && let Ok(mut q) = queue.lock()
                        {
                            q.push_back((pname.clone(), msg));
                            while q.len() > 256 {
                                q.pop_front();
                            }
                        }
                    },
                    (),
                )
                .map_err(|e| MidiError::Backend(e.to_string()))?;

            self._live_in_conn = Some(conn);
            self.active_input_name = Some(port_name.to_owned());
            Ok(())
        }

        #[cfg(not(feature = "live-midi"))]
        {
            Err(MidiError::PortNotFound(port_name.to_owned()))
        }
    }

    pub fn connect_output(&mut self, port_name: &str) -> Result<(), MidiError> {
        self.disconnect_output();
        if port_name == VIRTUAL_LOOPBACK_PORT {
            self.active_output_name = Some(VIRTUAL_LOOPBACK_PORT.to_owned());
            return Ok(());
        }

        #[cfg(feature = "live-midi")]
        {
            let midi_out = midir::MidiOutput::new("somatic-out")
                .map_err(|e| MidiError::Backend(e.to_string()))?;
            let target = midi_out
                .ports()
                .into_iter()
                .find(|p| midi_out.port_name(p).ok().as_deref() == Some(port_name))
                .ok_or_else(|| MidiError::PortNotFound(port_name.to_owned()))?;

            let conn = midi_out
                .connect(&target, "somatic-tx")
                .map_err(|e| MidiError::Backend(e.to_string()))?;

            self.live_out_conn = Some(conn);
            self.active_output_name = Some(port_name.to_owned());
            Ok(())
        }

        #[cfg(not(feature = "live-midi"))]
        {
            Err(MidiError::PortNotFound(port_name.to_owned()))
        }
    }

    pub fn send(&mut self, msg: MidiMessage) -> Result<(), MidiError> {
        let port = self
            .active_output_name
            .clone()
            .unwrap_or_else(|| VIRTUAL_LOOPBACK_PORT.to_owned());
        let bytes = msg.to_bytes();

        if port == VIRTUAL_LOOPBACK_PORT {
            self.record_entry(MidiDirection::Loopback, port.clone(), msg.clone());
            if self.active_input_name.as_deref() == Some(VIRTUAL_LOOPBACK_PORT)
                && let Ok(mut q) = self.incoming_queue.lock()
            {
                q.push_back((port, msg));
            }
            return Ok(());
        }

        #[cfg(feature = "live-midi")]
        if let Some(ref mut conn) = self.live_out_conn {
            conn.send(&bytes)
                .map_err(|e| MidiError::Backend(e.to_string()))?;
        }
        self.record_entry(MidiDirection::Outgoing, port, msg);
        Ok(())
    }

    /// Inject a simulated incoming MIDI event (e.g. from test trigger UI or loopback).
    pub fn inject_incoming(&mut self, port_name: impl Into<String>, msg: MidiMessage) {
        if let Ok(mut q) = self.incoming_queue.lock() {
            q.push_back((port_name.into(), msg));
        }
    }

    /// Drain newly received incoming MIDI events, append them to the monitor log, and return them.
    pub fn poll_incoming(&mut self) -> Vec<MidiLogEntry> {
        let mut drained = Vec::new();
        if let Ok(mut q) = self.incoming_queue.lock() {
            while let Some((port, msg)) = q.pop_front() {
                drained.push((port, msg));
            }
        }
        let mut out = Vec::with_capacity(drained.len());
        for (port, msg) in drained {
            let entry = self.record_entry(MidiDirection::Incoming, port, msg);
            out.push(entry);
        }
        out
    }

    fn record_entry(
        &mut self,
        direction: MidiDirection,
        port_name: String,
        message: MidiMessage,
    ) -> MidiLogEntry {
        let raw_hex = message.hex_string();
        let entry = MidiLogEntry {
            seq: self.next_seq,
            timestamp: Utc::now(),
            direction,
            port_name,
            message,
            raw_hex,
        };
        self.next_seq += 1;
        self.monitor_log.push_back(entry.clone());
        while self.monitor_log.len() > self.max_log_entries {
            self.monitor_log.pop_front();
        }
        entry
    }
}
