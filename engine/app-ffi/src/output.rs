//! Keluaran suara: PCM f32 stereo 48 kHz hasil mixdown.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;

pub const RATE: u32 = 48_000;
const CHANNELS: usize = 2;

/// Campuran yang sedang diputar; `cursor` = frame berikutnya.
struct Source {
    samples: Arc<Vec<f32>>,
    cursor: Arc<AtomicUsize>,
}

impl Source {
    /// Isi buffer; lewat ujung campuran diisi hening tapi jam tetap jalan.
    fn fill(&self, out: &mut [f32]) {
        let start = self
            .cursor
            .fetch_add(out.len() / CHANNELS, Ordering::Relaxed)
            * CHANNELS;
        let rest = self.samples.get(start..).unwrap_or_default();
        let count = rest.len().min(out.len());
        out[..count].copy_from_slice(&rest[..count]);
        out[count..].fill(0.0);
    }
}

/// Stream yang hidup di thread sendiri; berhenti saat di-drop.
pub struct Playback {
    cursor: Arc<AtomicUsize>,
    stop: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Playback {
    pub fn start(samples: Arc<Vec<f32>>, from_us: i64) -> Result<Self, String> {
        let first = (from_us.max(0) as u128 * RATE as u128 / 1_000_000) as usize;
        let cursor = Arc::new(AtomicUsize::new(first));
        let source = Source {
            samples,
            cursor: cursor.clone(),
        };
        let (stop, stopped) = mpsc::channel::<()>();
        let (ready, opened) = mpsc::channel();
        let thread = std::thread::spawn(move || match open(source) {
            Ok(stream) => {
                let _ = ready.send(Ok(()));
                // Selesai begitu pengirimnya di-drop.
                let _ = stopped.recv();
                drop(stream);
            }
            Err(error) => {
                let _ = ready.send(Err(error));
            }
        });
        opened.recv().map_err(|e| e.to_string())??;
        Ok(Self {
            cursor,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    pub fn position_us(&self) -> i64 {
        (self.cursor.load(Ordering::Relaxed) as u128 * 1_000_000 / RATE as u128) as i64
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.stop.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(target_os = "android")]
fn open(source: Source) -> Result<ndk::audio::AudioStream, String> {
    use ndk::audio::{AudioCallbackResult, AudioDirection, AudioFormat, AudioStreamBuilder};

    let text = |e: ndk::audio::AudioError| e.to_string();
    let stream = AudioStreamBuilder::new()
        .map_err(text)?
        .direction(AudioDirection::Output)
        .channel_count(CHANNELS as i32)
        .sample_rate(RATE as i32)
        .format(AudioFormat::PCM_Float)
        .data_callback(Box::new(move |_, data, frames| {
            // SAFETY: AAudio memberi buffer f32 sebesar `frames * CHANNELS`.
            let out = unsafe {
                std::slice::from_raw_parts_mut(data.cast::<f32>(), frames as usize * CHANNELS)
            };
            source.fill(out);
            AudioCallbackResult::Continue
        }))
        .open_stream()
        .map_err(text)?;
    stream.request_start().map_err(text)?;
    Ok(stream)
}

#[cfg(not(target_os = "android"))]
fn open(source: Source) -> Result<cpal::Stream, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    let device = cpal::default_host()
        .default_output_device()
        .ok_or("tidak ada perangkat suara")?;
    let config = cpal::StreamConfig {
        channels: CHANNELS as u16,
        sample_rate: RATE,
        buffer_size: cpal::BufferSize::Default,
    };
    let stream = device
        .build_output_stream(
            config,
            move |out: &mut [f32], _| source.fill(out),
            |_| {},
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_pads_silence_and_keeps_time() {
        let cursor = Arc::new(AtomicUsize::new(1));
        let source = Source {
            samples: Arc::new(vec![1.0, 1.0, 2.0, 2.0]),
            cursor: cursor.clone(),
        };
        let mut out = [9.0; 6];
        source.fill(&mut out);
        assert_eq!(out, [2.0, 2.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(cursor.load(Ordering::Relaxed), 4);
    }
}
