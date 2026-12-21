//! Sound devices on Linux: PulseAudio (PipeWire answers it too), where
//! system sound is the speakers' monitor, an input of its own; ALSA when
//! there is no sound server.

use cpal::traits::{DeviceTrait, HostTrait};

pub fn host() -> cpal::Host {
    use std::sync::OnceLock;
    static PULSE: OnceLock<bool> = OnceLock::new();
    let pulse = *PULSE.get_or_init(|| cpal::available_hosts().contains(&cpal::HostId::PulseAudio));
    if pulse {
        match cpal::host_from_id(cpal::HostId::PulseAudio) {
            Ok(h) => return h,
            Err(e) => log::warn!("PulseAudio unavailable ({e}); using ALSA"),
        }
    }
    cpal::default_host()
}

/// The device whose sound is "system sound": the monitor of the speakers.
pub fn system_device(host: &cpal::Host) -> Option<cpal::Device> {
    let out = host.default_output_device()?;
    let monitor = format!("{}.monitor", out.id().ok()?.id());
    let found = host.input_devices().ok()?.find(|d| d.id().map(|id| id.id() == monitor).unwrap_or(false));
    if found.is_none() {
        log::warn!("no monitor of the speakers ({monitor}): system sound can't be recorded");
    }
    found
}

/// The format system sound is recorded in (the monitor's own).
pub fn system_config(dev: &cpal::Device) -> Result<cpal::SupportedStreamConfig, cpal::Error> {
    dev.default_input_config()
}
