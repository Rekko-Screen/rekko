//! Sound devices on Windows: WASAPI, where system sound is the speakers
//! recorded in loopback (cpal does it when an input stream is built on the
//! output device).

pub fn host() -> cpal::Host {
    cpal::default_host()
}

/// The device whose sound is "system sound": the speakers.
pub fn system_device(host: &cpal::Host) -> Option<cpal::Device> {
    use cpal::traits::HostTrait;
    host.default_output_device()
}

/// The format system sound is recorded in (the speakers' own).
pub fn system_config(dev: &cpal::Device) -> Result<cpal::SupportedStreamConfig, cpal::Error> {
    use cpal::traits::DeviceTrait;
    dev.default_output_config()
}
