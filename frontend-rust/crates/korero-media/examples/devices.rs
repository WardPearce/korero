//! Lists the platform's audio devices and shows the microphone level for three seconds.
//! `cargo run -p korero-media --example devices`

use korero_media::{AudioBackend, MediaEngine};

fn main() {
    let engine = MediaEngine::start(AudioBackend::Platform, |_| {}).expect("couldn't start the voice engine");
    futures::executor::block_on(async {
        for (label, input) in [("Inputs", true), ("Outputs", false)] {
            println!("{label}:");
            for (index, device) in engine.audio_devices(input).await.unwrap().iter().enumerate() {
                println!("  {index}: {} ({})", device.name, device.id);
            }
        }
    });
}
