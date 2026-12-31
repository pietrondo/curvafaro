// SPDX-License-Identifier: GPL-2.0-or-later
//! Host audio output: streams the AICA mix (44.1 kHz stereo i16) to the sound
//! card.
//!
//! Windows uses the WinMM `waveOut` API (part of every Windows install, no
//! extra dependency). Linux pipes stereo PCM to `pacat` (PulseAudio/PipeWire)
//! with `aplay` (ALSA) as fallback.
//!
//! The output queue doubles as the emulation clock: when more than
//! [`HIGH_WATER_MS`] of sound is queued the frame loop waits, so the game runs
//! at real Dreamcast speed instead of racing ahead of its music. When the
//! game runs slower than real time the queue drains; the chunk is then
//! stretched a little (linear resampling) so the sound slows down smoothly
//! instead of crackling.

pub const SAMPLE_RATE: u32 = 44_100;
/// Queue length kept in front of the sound card.
const TARGET_MS: u32 = 120;
/// Above this the frame loop waits for the card to catch up.
const HIGH_WATER_MS: u32 = 200;
/// Longest stretch applied to a chunk when the game runs slow.
const MAX_STRETCH: f32 = 1.25;

/// Stretch factor for the next chunk given how much sound is queued.
/// 1.0 when the queue is at or above the target; up to [`MAX_STRETCH`] when it
/// is empty.
pub fn stretch_for(queued_ms: u32) -> f32 {
    if queued_ms >= TARGET_MS {
        1.0
    } else {
        1.0 + (MAX_STRETCH - 1.0) * (TARGET_MS - queued_ms) as f32 / TARGET_MS as f32
    }
}

/// Linear gain from the F9 settings (0-100 %, mute).
pub fn gain_for(master_volume: u8, mute: bool) -> f32 {
    if mute {
        0.0
    } else {
        let v = master_volume.min(100) as f32 / 100.0;
        // Square law: the slider steps sound even to the ear.
        v * v
    }
}

/// Resamples interleaved stereo `input` by `stretch` (>= 1 lengthens it),
/// applies `gain`, and appends the result to `out`.
pub fn render_chunk(input: &[i16], stretch: f32, gain: f32, out: &mut Vec<i16>) {
    let frames = input.len() / 2;
    if frames == 0 {
        return;
    }
    let scale = |s: f32| (s * gain).clamp(-32768.0, 32767.0) as i16;
    if (stretch - 1.0).abs() < 1e-3 {
        out.extend(input[..frames * 2].iter().map(|&s| scale(s as f32)));
        return;
    }
    let out_frames = ((frames as f32) * stretch).round().max(1.0) as usize;
    let step = frames as f32 / out_frames as f32;
    for i in 0..out_frames {
        let at = i as f32 * step;
        let i0 = (at as usize).min(frames - 1);
        let i1 = (i0 + 1).min(frames - 1);
        let t = at - i0 as f32;
        for side in 0..2 {
            let a = input[i0 * 2 + side] as f32;
            let b = input[i1 * 2 + side] as f32;
            out.push(scale(a + (b - a) * t));
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::c_void;

    #[repr(C, packed)]
    struct WaveFormatEx {
        format_tag: u16,
        channels: u16,
        samples_per_sec: u32,
        avg_bytes_per_sec: u32,
        block_align: u16,
        bits_per_sample: u16,
        cb_size: u16,
    }

    #[repr(C)]
    struct WaveHdr {
        data: *mut i8,
        buffer_length: u32,
        bytes_recorded: u32,
        user: usize,
        flags: u32,
        loops: u32,
        next: *mut WaveHdr,
        reserved: usize,
    }

    #[link(name = "winmm")]
    extern "system" {
        fn waveOutOpen(out: *mut *mut c_void, device: u32, format: *const WaveFormatEx, callback: usize, instance: usize, flags: u32) -> u32;
        fn waveOutPrepareHeader(out: *mut c_void, hdr: *mut WaveHdr, size: u32) -> u32;
        fn waveOutUnprepareHeader(out: *mut c_void, hdr: *mut WaveHdr, size: u32) -> u32;
        fn waveOutWrite(out: *mut c_void, hdr: *mut WaveHdr, size: u32) -> u32;
        fn waveOutReset(out: *mut c_void) -> u32;
        fn waveOutClose(out: *mut c_void) -> u32;
    }

    const WAVE_MAPPER: u32 = 0xFFFF_FFFF;
    const WAVE_FORMAT_PCM: u16 = 1;
    const WHDR_DONE: u32 = 1;
    const WHDR_PREPARED: u32 = 2;
    /// Buffers in flight; each holds one frame loop's worth of sound.
    const SLOTS: usize = 24;
    /// Largest chunk per buffer: 100 ms of stereo samples.
    const SLOT_SAMPLES: usize = (SAMPLE_RATE as usize / 10) * 2;

    pub struct Output {
        handle: *mut c_void,
        // Boxed so the headers and buffers keep their addresses while the
        // driver owns them.
        headers: Box<[WaveHdr; SLOTS]>,
        buffers: Vec<Box<[i16]>>,
        busy: [bool; SLOTS],
        scratch: Vec<i16>,
        stretch: f32,
    }

    impl Output {
        /// Opens the default sound device, or `None` when there is none.
        pub fn open() -> Option<Output> {
            let format = WaveFormatEx {
                format_tag: WAVE_FORMAT_PCM,
                channels: 2,
                samples_per_sec: SAMPLE_RATE,
                avg_bytes_per_sec: SAMPLE_RATE * 4,
                block_align: 4,
                bits_per_sample: 16,
                cb_size: 0,
            };
            let mut handle = std::ptr::null_mut();
            // SAFETY: valid out-pointer and format; CALLBACK_NULL (no callback).
            let rc = unsafe { waveOutOpen(&mut handle, WAVE_MAPPER, &format, 0, 0, 0) };
            if rc != 0 || handle.is_null() {
                eprintln!("audio: no output device (waveOutOpen error {rc}); continuing without sound");
                return None;
            }
            let headers = Box::new(std::array::from_fn(|_| WaveHdr {
                data: std::ptr::null_mut(),
                buffer_length: 0,
                bytes_recorded: 0,
                user: 0,
                flags: 0,
                loops: 0,
                next: std::ptr::null_mut(),
                reserved: 0,
            }));
            let buffers = (0..SLOTS).map(|_| vec![0i16; SLOT_SAMPLES].into_boxed_slice()).collect();
            Some(Output {
                handle,
                headers,
                buffers,
                busy: [false; SLOTS],
                scratch: Vec::with_capacity(SLOT_SAMPLES * 2),
                stretch: 1.0,
            })
        }

        /// Returns finished buffers to the free pool.
        fn reclaim(&mut self) {
            let size = std::mem::size_of::<WaveHdr>() as u32;
            for slot in 0..SLOTS {
                if !self.busy[slot] {
                    continue;
                }
                let hdr = &mut self.headers[slot];
                // SAFETY: the driver sets WHDR_DONE asynchronously; read it volatile.
                let flags = unsafe { std::ptr::read_volatile(&hdr.flags) };
                if flags & WHDR_DONE != 0 {
                    // SAFETY: header was prepared on this handle and is done.
                    unsafe { waveOutUnprepareHeader(self.handle, hdr, size) };
                    self.busy[slot] = false;
                }
            }
        }

        /// Milliseconds of sound queued and not yet played.
        pub fn queued_ms(&mut self) -> u32 {
            self.reclaim();
            let samples: u64 = (0..SLOTS)
                .filter(|&s| self.busy[s])
                .map(|s| self.headers[s].buffer_length as u64 / 2)
                .sum();
            (samples * 1000 / (SAMPLE_RATE as u64 * 2)) as u32
        }

        /// Queues one chunk of AICA output with the given gain.
        pub fn push(&mut self, samples: &[i16], gain: f32) {
            if samples.len() < 2 {
                return;
            }
            let target = stretch_for(self.queued_ms());
            // Smooth the stretch so the pitch glides instead of jumping.
            self.stretch += (target - self.stretch) * 0.2;
            let mut scratch = std::mem::take(&mut self.scratch);
            scratch.clear();
            render_chunk(samples, self.stretch, gain, &mut scratch);
            for chunk in scratch.chunks(SLOT_SAMPLES) {
                let Some(slot) = (0..SLOTS).find(|&s| !self.busy[s]) else {
                    break; // Every buffer is queued: drop the excess.
                };
                let len = chunk.len() & !1;
                self.buffers[slot][..len].copy_from_slice(&chunk[..len]);
                let hdr = &mut self.headers[slot];
                hdr.data = self.buffers[slot].as_mut_ptr() as *mut i8;
                hdr.buffer_length = (len * 2) as u32;
                hdr.flags = 0;
                let size = std::mem::size_of::<WaveHdr>() as u32;
                // SAFETY: header and buffer live in boxes owned by self and are
                // not touched again until WHDR_DONE is set.
                unsafe {
                    if waveOutPrepareHeader(self.handle, hdr, size) == 0 {
                        if waveOutWrite(self.handle, hdr, size) == 0 {
                            self.busy[slot] = true;
                        } else {
                            waveOutUnprepareHeader(self.handle, hdr, size);
                        }
                    }
                }
            }
            self.scratch = scratch;
        }

        /// Waits (at most `max_ms`) while more than the high-water mark of
        /// sound is queued: keeps the game at real-time speed.
        pub fn pace(&mut self, max_ms: u64) {
            let start = std::time::Instant::now();
            while self.queued_ms() > HIGH_WATER_MS && start.elapsed().as_millis() < max_ms as u128 {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
    }

    impl Drop for Output {
        fn drop(&mut self) {
            let size = std::mem::size_of::<WaveHdr>() as u32;
            // SAFETY: reset returns every queued buffer before unprepare/close.
            unsafe {
                waveOutReset(self.handle);
                for slot in 0..SLOTS {
                    if self.headers[slot].flags & WHDR_PREPARED != 0 {
                        waveOutUnprepareHeader(self.handle, &mut self.headers[slot], size);
                    }
                }
                waveOutClose(self.handle);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    use std::io::Write;
    use std::process::{Child, ChildStdin, Command, Stdio};
    use std::time::{Duration, Instant};

    /// Bytes per second for 44.1 kHz stereo signed 16-bit PCM.
    const BYTES_PER_SEC: f64 = (SAMPLE_RATE * 4) as f64;

    /// Milliseconds ahead of wall-clock elapsed time for `bytes_written`.
    pub(super) fn queued_ms_for(bytes_written: u64, elapsed: Duration) -> u32 {
        let played = elapsed.as_secs_f64() * BYTES_PER_SEC;
        let queued = (bytes_written as f64 - played).max(0.0);
        (queued * 1000.0 / BYTES_PER_SEC) as u32
    }

    /// Zero-dependency Linux audio backend: pipes 44.1 kHz stereo `s16le` PCM
    /// to `pacat` (PulseAudio/PipeWire) or falls back to `aplay` (ALSA).
    pub struct Output {
        child: Child,
        stdin: ChildStdin,
        bytes_written: u64,
        started: Instant,
        scratch: Vec<i16>,
        raw_bytes: Vec<u8>,
        stretch: f32,
        broken: bool,
    }

    pub(super) fn spawn_output(bin: &str, args: &[&str]) -> Option<Output> {
        let mut child = Command::new(bin)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let Some(stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        };
        std::thread::sleep(Duration::from_millis(60));
        match child.try_wait() {
            Ok(Some(_)) => {
                let _ = child.wait();
                return None;
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => {}
        }
        eprintln!("audio: streaming 44.1 kHz stereo via {bin}");
        Some(Output {
            child,
            stdin,
            bytes_written: 0,
            started: Instant::now(),
            scratch: Vec::with_capacity(8192),
            raw_bytes: Vec::with_capacity(16384),
            stretch: 1.0,
            broken: false,
        })
    }

    impl Output {
        pub fn open() -> Option<Output> {
            let candidates: [(&str, &[&str]); 2] = [
                (
                    "pacat",
                    &[
                        "--raw",
                        "--format=s16le",
                        "--rate=44100",
                        "--channels=2",
                        "--latency-msec=70",
                    ],
                ),
                (
                    "aplay",
                    &[
                        "-q",
                        "-f",
                        "S16_LE",
                        "-r",
                        "44100",
                        "-c",
                        "2",
                        "-t",
                        "raw",
                        "--buffer-time=100000",
                    ],
                ),
            ];
            for (bin, args) in candidates {
                if let Some(output) = spawn_output(bin, args) {
                    return Some(output);
                }
            }
            None
        }

        pub fn queued_ms(&mut self) -> u32 {
            queued_ms_for(self.bytes_written, self.started.elapsed())
        }

        pub fn push(&mut self, samples: &[i16], gain: f32) {
            if self.broken || samples.len() < 2 {
                return;
            }
            let queued = self.queued_ms();
            // Reset wall-clock anchor if we fell behind by more than 0.5s so
            // silence/stalls don't cause a burst of catch-up audio.
            if queued == 0 && self.started.elapsed().as_secs_f64() * BYTES_PER_SEC > self.bytes_written as f64 + BYTES_PER_SEC * 0.5 {
                self.bytes_written = 0;
                self.started = Instant::now();
            }
            let target = stretch_for(queued);
            self.stretch += (target - self.stretch) * 0.2;
            let mut scratch = std::mem::take(&mut self.scratch);
            scratch.clear();
            render_chunk(samples, self.stretch, gain, &mut scratch);
            self.raw_bytes.clear();
            self.raw_bytes.reserve(scratch.len() * 2);
            for &s in &scratch {
                self.raw_bytes.extend_from_slice(&s.to_le_bytes());
            }
            if self.stdin.write_all(&self.raw_bytes).is_ok() {
                self.bytes_written += self.raw_bytes.len() as u64;
            } else {
                self.broken = true;
            }
            self.scratch = scratch;
        }

        pub fn pace(&mut self, max_ms: u64) {
            if self.broken {
                return;
            }
            let start = Instant::now();
            while self.queued_ms() > HIGH_WATER_MS && start.elapsed().as_millis() < max_ms as u128 {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }

    impl Drop for Output {
        fn drop(&mut self) {
            let _ = self.stdin.flush();
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

pub use imp::Output;

/// Writes interleaved stereo 44.1 kHz i16 samples as a WAV file.
#[cfg(test)]
pub fn write_wav(path: &str, samples: &[i16]) -> std::io::Result<()> {
    let data_len = (samples.len() * 2) as u32;
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM
    bytes.extend_from_slice(&2u16.to_le_bytes()); // stereo
    bytes.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    bytes.extend_from_slice(&(SAMPLE_RATE * 4).to_le_bytes());
    bytes.extend_from_slice(&4u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(path, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stretch_is_neutral_at_target_and_grows_when_the_queue_drains() {
        assert_eq!(stretch_for(TARGET_MS), 1.0);
        assert_eq!(stretch_for(500), 1.0);
        assert!((stretch_for(0) - MAX_STRETCH).abs() < 1e-6);
        assert!(stretch_for(TARGET_MS / 2) > 1.0 && stretch_for(TARGET_MS / 2) < MAX_STRETCH);
    }

    #[test]
    fn gain_follows_f9_volume_and_mute() {
        assert_eq!(gain_for(100, false), 1.0);
        assert_eq!(gain_for(80, true), 0.0);
        assert_eq!(gain_for(0, false), 0.0);
        assert!((gain_for(50, false) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn render_chunk_copies_scales_and_stretches_stereo() {
        let input = [100i16, -100, 200, -200];
        let mut out = Vec::new();
        render_chunk(&input, 1.0, 0.5, &mut out);
        assert_eq!(out, [50, -50, 100, -100]);

        out.clear();
        render_chunk(&input, 2.0, 1.0, &mut out);
        assert_eq!(out.len(), 8);
        assert_eq!(&out[..2], &[100, -100]);
        assert_eq!(out.len() % 2, 0);
    }

    #[cfg(not(windows))]
    #[test]
    fn linux_audio_probe_rejects_immediate_exit_and_accepts_live_process() {
        assert!(imp::spawn_output("sh", &["-c", "exit 1"]).is_none());
        assert!(imp::spawn_output("cat", &[]).is_some());
    }

    #[test]
    fn wav_header_describes_stereo_44k_pcm() {
        let dir = std::env::temp_dir().join("curvafaro-wav-test.wav");
        let path = dir.to_string_lossy().to_string();
        write_wav(&path, &[1, 2, 3, 4]).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), 44_100);
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 8);
        assert_eq!(bytes.len(), 52);
    }
}
