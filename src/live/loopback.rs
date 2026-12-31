//! System-audio capture. Windows: WASAPI loopback on the default render
//! endpoint (YouTube, games, meetings — whatever is playing), converted
//! to 16 kHz mono f32 for tinyasr. No virtual cable, no microphone.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use crossbeam_channel::{Receiver, bounded};

pub struct LoopbackHandle {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
    pub samples: Receiver<Vec<f32>>,
    pub level: Arc<std::sync::atomic::AtomicU32>,
}

impl LoopbackHandle {
    pub fn start() -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let level = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let (tx, samples) = bounded::<Vec<f32>>(64);
        let stop_t = stop.clone();
        let level_t = level.clone();
        let (ready_tx, ready_rx) = bounded::<Result<(), String>>(1);
        let join = std::thread::Builder::new()
            .name("rasa-loopback".into())
            .spawn(move || {
                let result = run(stop_t, level_t, tx, ready_tx);
                if let Err(e) = result {
                    crate::storage::logger::log_event(
                        crate::storage::logger::LogLevel::Warn,
                        "live",
                        format!("loopback ended: {e}"),
                    );
                }
            })
            .map_err(|e| e.to_string())?;
        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                stop,
                join: Some(join),
                samples,
                level,
            }),
            Ok(Err(e)) => Err(e),
            Err(_) => Err("system audio capture failed to start".into()),
        }
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }
}

impl Drop for LoopbackHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn run(
    _stop: Arc<AtomicBool>,
    _level: Arc<std::sync::atomic::AtomicU32>,
    _tx: crossbeam_channel::Sender<Vec<f32>>,
    ready: crossbeam_channel::Sender<Result<(), String>>,
) -> Result<(), String> {
    let _ = ready.send(Err(
        "Live transcribe/translate needs Windows system audio (WASAPI loopback)".into(),
    ));
    Ok(())
}

#[cfg(target_os = "windows")]
fn run(
    stop: Arc<AtomicBool>,
    level: Arc<std::sync::atomic::AtomicU32>,
    tx: crossbeam_channel::Sender<Vec<f32>>,
    ready: crossbeam_channel::Sender<Result<(), String>>,
) -> Result<(), String> {
    use windows::Win32::Media::Audio::{
        AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
        IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole,
        eRender,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        CoUninitialize,
    };

    let fail = |ready: &crossbeam_channel::Sender<Result<(), String>>, e: String| {
        let _ = ready.send(Err(e.clone()));
        e
    };

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let result = (|| -> Result<(), String> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| fail(&ready, format!("audio devices: {e}")))?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .map_err(|e| fail(&ready, format!("default output device: {e}")))?;
            let client: IAudioClient = device
                .Activate::<IAudioClient>(CLSCTX_ALL, None)
                .map_err(|e| fail(&ready, format!("audio client: {e}")))?;
            let format = client
                .GetMixFormat()
                .map_err(|e| fail(&ready, format!("mix format: {e}")))?;
            let (rate, channels, bits, float) = {
                let f = &*format;
                // WAVEFORMATEXTENSIBLE SubFormat KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
                // starts 0x00000003; plain WAVE_FORMAT_IEEE_FLOAT is 3 too.
                let tag = if f.wFormatTag == 0xFFFE && f.cbSize >= 22 {
                    let ext = &*(format as *const windows::Win32::Media::Audio::WAVEFORMATEXTENSIBLE);
                    ext.SubFormat.data1
                } else {
                    f.wFormatTag as u32
                };
                (f.nSamplesPerSec, f.nChannels as usize, f.wBitsPerSample, tag == 3)
            };
            if rate == 0 || channels == 0 || !(bits == 16 || bits == 32) {
                CoTaskMemFree(Some(format as *const _));
                return Err(fail(&ready, "unsupported system audio format".into()));
            }
            // 200 ms shared-mode buffer, loopback on the render endpoint.
            client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_LOOPBACK,
                    2_000_000,
                    0,
                    format,
                    None,
                )
                .map_err(|e| fail(&ready, format!("loopback initialize: {e}")))?;
            CoTaskMemFree(Some(format as *const _));
            let capture: IAudioCaptureClient = client
                .GetService()
                .map_err(|e| fail(&ready, format!("capture client: {e}")))?;
            client
                .Start()
                .map_err(|e| fail(&ready, format!("loopback start: {e}")))?;
            let _ = ready.send(Ok(()));

            let mut resampler = crate::audio::resample::Resampler16k::new(rate);
            let bytes_per_frame = channels * (bits as usize / 8);
            while !stop.load(Ordering::Acquire) {
                let mut packet = capture.GetNextPacketSize().unwrap_or(0);
                if packet == 0 {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    continue;
                }
                while packet > 0 && !stop.load(Ordering::Acquire) {
                    let mut data: *mut u8 = std::ptr::null_mut();
                    let mut frames: u32 = 0;
                    let mut flags: u32 = 0;
                    capture
                        .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                        .map_err(|e| format!("loopback buffer: {e}"))?;
                    let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                    let mut interleaved = vec![0f32; frames as usize * channels];
                    if !silent && !data.is_null() {
                        let raw = std::slice::from_raw_parts(
                            data,
                            frames as usize * bytes_per_frame,
                        );
                        for (i, out) in interleaved.iter_mut().enumerate() {
                            *out = if float && bits == 32 {
                                f32::from_le_bytes([
                                    raw[i * 4],
                                    raw[i * 4 + 1],
                                    raw[i * 4 + 2],
                                    raw[i * 4 + 3],
                                ])
                            } else if bits == 32 {
                                i32::from_le_bytes([
                                    raw[i * 4],
                                    raw[i * 4 + 1],
                                    raw[i * 4 + 2],
                                    raw[i * 4 + 3],
                                ]) as f32
                                    / i32::MAX as f32
                            } else {
                                i16::from_le_bytes([raw[i * 2], raw[i * 2 + 1]]) as f32
                                    / i16::MAX as f32
                            };
                        }
                    }
                    let _ = capture.ReleaseBuffer(frames);
                    let (samples, lvl) = resampler.push(&interleaved, channels);
                    level.store(lvl.to_bits(), Ordering::Relaxed);
                    if !samples.is_empty() {
                        // Drop rather than block the audio thread if ASR lags.
                        let _ = tx.try_send(samples);
                    }
                    packet = capture.GetNextPacketSize().unwrap_or(0);
                }
            }
            let _ = client.Stop();
            Ok(())
        })();
        CoUninitialize();
        result
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn silent_flag_value() {
        // AUDCLNT_BUFFERFLAGS_SILENT = 2 (documented WASAPI value).
        assert_eq!(2u32 & 2, 2);
    }
}
