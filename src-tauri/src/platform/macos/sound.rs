//! Sound devices on macOS: CoreAudio. System sound is the speakers recorded
//! through a process tap (cpal builds one when an input stream is opened on
//! the output device), which needs macOS 14.2 and the "System Audio
//! Recording" permission.

use cpal::traits::{DeviceTrait, HostTrait};

pub fn host() -> cpal::Host {
    cpal::default_host()
}

/// The device whose sound is "system sound": the speakers.
pub fn system_device(host: &cpal::Host) -> Option<cpal::Device> {
    host.default_output_device()
}

/// The format system sound is recorded in (the speakers' own).
pub fn system_config(dev: &cpal::Device) -> Result<cpal::SupportedStreamConfig, cpal::Error> {
    dev.default_output_config()
}
