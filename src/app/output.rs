//! Where preview sound plays: the system default output or a chosen device
//! (e.g. a headset), remembered between runs.

use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::MixerDeviceSink;
use std::path::PathBuf;

fn setting_file() -> PathBuf {
    crate::transcribe::models_dir().with_file_name("output_device")
}

pub fn load_choice() -> Option<String> {
    std::fs::read_to_string(setting_file()).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub fn save_choice(name: Option<&str>) {
    let f = setting_file();
    let _ = std::fs::create_dir_all(f.parent().unwrap());
    let _ = std::fs::write(f, name.unwrap_or(""));
}

pub fn names() -> Vec<String> {
    let host = rodio::cpal::default_host();
    host.output_devices()
        .map(|ds| ds.filter_map(|d| d.description().ok().map(|x| x.name().to_string())).collect())
        .unwrap_or_default()
}

pub fn default_name() -> Option<String> {
    rodio::cpal::default_host()
        .default_output_device()
        .and_then(|d| d.description().ok().map(|x| x.name().to_string()))
}

/// Opens `name`, or the system default when None or not connected.
/// Returns the sink and the name of the device it plays on.
pub fn open(name: Option<&str>) -> Option<(MixerDeviceSink, String)> {
    let host = rodio::cpal::default_host();
    let chosen = name.and_then(|n| {
        host.output_devices()
            .ok()?
            .find(|d| d.description().map(|x| x.name() == n).unwrap_or(false))
    });
    let dev = chosen.or_else(|| host.default_output_device())?;
    let dev_name = dev.description().ok().map(|x| x.name().to_string()).unwrap_or_default();
    // rodio asks for ~50 ms of buffer (2048 frames), more than some Bluetooth
    // headsets take (max 1024), so keep it inside the device's range.
    let range = dev.default_output_config().ok().map(|c| *c.buffer_size());
    let mut b = rodio::DeviceSinkBuilder::from_device(dev).ok()?;
    if let Some(rodio::cpal::SupportedBufferSize::Range { min, max }) = range {
        b = b.with_buffer_size(rodio::cpal::BufferSize::Fixed(2048u32.clamp(min, max)));
    }
    let mut sink = b.open_stream().ok()?;
    sink.log_on_drop(false);
    Some((sink, dev_name))
}
