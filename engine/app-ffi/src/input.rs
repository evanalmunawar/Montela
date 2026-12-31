//! Rekam suara mikrofon ke WAV 16-bit mono.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

type Samples = Arc<Mutex<Vec<f32>>>;

fn push(samples: &Samples, data: &[f32], channels: usize) {
    let mut out = samples.lock().unwrap_or_else(PoisonError::into_inner);
    out.extend(data.chunks_exact(channels.max(1)).map(|frame| frame[0]));
}

pub struct Recording {
    path: PathBuf,
    samples: Samples,
    rate: u32,
    stop: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Recording {
    pub fn start(path: &Path) -> Result<Self, String> {
        let samples = Samples::default();
        let target = samples.clone();
        let (stop, stopped) = mpsc::channel::<()>();
        let (ready, opened) = mpsc::channel();
        // Stream hidup di thread sendiri sampai pengirimnya di-drop.
        let thread = std::thread::spawn(move || match open(target) {
            Ok((stream, rate)) => {
                let _ = ready.send(Ok(rate));
                let _ = stopped.recv();
                drop(stream);
            }
            Err(error) => {
                let _ = ready.send(Err(error));
            }
        });
        let rate = opened.recv().map_err(|e| e.to_string())??;
        Ok(Self {
            path: path.to_path_buf(),
            samples,
            rate,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    fn close(&mut self) {
        self.stop.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    /// Hentikan dan tulis file. Mengembalikan panjang rekaman (mikrodetik).
    pub fn finish(mut self) -> Result<i64, String> {
        self.close();
        let samples = self.samples.lock().unwrap_or_else(PoisonError::into_inner);
        if samples.is_empty() {
            return Err("tidak ada suara terekam".into());
        }
        write_wav(&self.path, &samples, self.rate).map_err(|e| e.to_string())?;
        Ok((samples.len() as i64) * 1_000_000 / self.rate as i64)
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.close();
    }
}

fn write_wav(path: &Path, samples: &[f32], rate: u32) -> std::io::Result<()> {
    let data = u32::try_from(samples.len() * 2).unwrap_or(u32::MAX - 36);
    let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
    file.write_all(b"RIFF")?;
    file.write_all(&(36 + data).to_le_bytes())?;
    file.write_all(b"WAVEfmt ")?;
    file.write_all(&16u32.to_le_bytes())?;
    // PCM, mono.
    file.write_all(&1u16.to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?;
    file.write_all(&rate.to_le_bytes())?;
    file.write_all(&(rate * 2).to_le_bytes())?;
    file.write_all(&2u16.to_le_bytes())?;
    file.write_all(&16u16.to_le_bytes())?;
    file.write_all(b"data")?;
    file.write_all(&data.to_le_bytes())?;
    for sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        file.write_all(&value.to_le_bytes())?;
    }
    file.flush()
}

#[cfg(target_os = "android")]
fn open(samples: Samples) -> Result<(ndk::audio::AudioStream, u32), String> {
    use ndk::audio::{AudioCallbackResult, AudioDirection, AudioFormat, AudioStreamBuilder};

    let text = |e: ndk::audio::AudioError| e.to_string();
    let stream = AudioStreamBuilder::new()
        .map_err(text)?
        .direction(AudioDirection::Input)
        .channel_count(1)
        .sample_rate(crate::output::RATE as i32)
        .format(AudioFormat::PCM_Float)
        .data_callback(Box::new(move |_, data, frames| {
            // SAFETY: AAudio memberi buffer f32 mono sebesar `frames`.
            let input = unsafe { std::slice::from_raw_parts(data.cast::<f32>(), frames as usize) };
            push(&samples, input, 1);
            AudioCallbackResult::Continue
        }))
        .open_stream()
        .map_err(text)?;
    let rate = stream.sample_rate().max(1) as u32;
    stream.request_start().map_err(text)?;
    Ok((stream, rate))
}

#[cfg(not(target_os = "android"))]
fn open(samples: Samples) -> Result<(cpal::Stream, u32), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    let device = cpal::default_host()
        .default_input_device()
        .ok_or("tidak ada mikrofon")?;
    let config = device
        .default_input_config()
        .map_err(|e| e.to_string())?
        .config();
    let (channels, rate) = (config.channels as usize, config.sample_rate);
    let stream = device
        .build_input_stream(
            config,
            move |input: &[f32], _| push(&samples, input, channels),
            |_| {},
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, rate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_and_first_channel() {
        let samples = Samples::default();
        push(&samples, &[1.0, 0.0, -1.0, 0.0], 2);
        let path = std::env::temp_dir().join("montela_rec_test.wav");
        write_wav(&path, &samples.lock().unwrap(), 48_000).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes.len(), 48);
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[44..], &[0xff, 0x7f, 0x01, 0x80]);
        let _ = std::fs::remove_file(path);
    }
}
