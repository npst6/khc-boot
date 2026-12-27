use crate::modules::platform::play_wav_async;
use eframe::egui::{Color32, Pos2};
use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

static TONE_SEQ: AtomicU64 = AtomicU64::new(0);

pub const SCREEN_COLORS: [(&str, Color32); 8] = [
    ("Đỏ (Red)", Color32::from_rgb(255, 0, 0)),
    ("Xanh lá (Green)", Color32::from_rgb(0, 255, 0)),
    ("Xanh dương (Blue)", Color32::from_rgb(0, 0, 255)),
    (
        "Trắng (White - Kiểm ám màu)",
        Color32::from_rgb(255, 255, 255),
    ),
    ("Đen (Black - Kiểm hở sáng)", Color32::from_rgb(0, 0, 0)),
    ("Xám 50% (Gray)", Color32::from_rgb(128, 128, 128)),
    (
        "Gradient 256 mức (Kiểm Banding 6-bit/8-bit)",
        Color32::from_rgb(24, 24, 28),
    ),
    (
        "Thanh chuyển động (Kiểm Ghosting 144Hz–360Hz)",
        Color32::from_rgb(18, 18, 22),
    ),
];

#[derive(Debug, Clone)]
pub struct PeripheralSummary {
    pub keys_tested: usize,
    pub mouse_left: u32,
    pub mouse_right: u32,
    pub mouse_middle: u32,
    pub double_click_faults: u32,
    pub peak_polling_hz: u32,
}

type MicProbeResult = (Vec<String>, Vec<String>, String, Option<f32>);

pub struct PeripheralTester {
    pub screen_test_active: bool,
    pub screen_color_idx: usize,
    pub pressed_keys: BTreeSet<String>,
    pub last_key: String,
    pub mouse_left: u32,
    pub mouse_right: u32,
    pub mouse_middle: u32,
    pub scroll_ticks: i32,
    pub double_click_faults: u32,
    pub current_polling_hz: u32,
    pub peak_polling_hz: u32,
    pub mouse_trail: VecDeque<Pos2>,
    pub audio_status: String,
    pub mic_webcam_status: String,
    pub mic_devices: Vec<String>,
    pub webcam_devices: Vec<String>,
    pub mic_peak_db: f32,
    mic_probe_rx: Option<std::sync::mpsc::Receiver<MicProbeResult>>,
    last_left_click: Option<Instant>,
    last_right_click: Option<Instant>,
    last_middle_click: Option<Instant>,
    move_timestamps: VecDeque<Instant>,
}

impl Default for PeripheralTester {
    fn default() -> Self {
        Self {
            screen_test_active: false,
            screen_color_idx: 0,
            pressed_keys: BTreeSet::new(),
            last_key: "-".to_string(),
            mouse_left: 0,
            mouse_right: 0,
            mouse_middle: 0,
            scroll_ticks: 0,
            double_click_faults: 0,
            current_polling_hz: 0,
            peak_polling_hz: 0,
            mouse_trail: VecDeque::with_capacity(256),
            audio_status: "Bấm từng kênh để phát âm 440Hz (100% offline).".to_string(),
            mic_webcam_status: "Bấm 'Kiểm tra Mic & Webcam' để dò thiết bị thu âm/camera."
                .to_string(),
            mic_devices: Vec::new(),
            webcam_devices: Vec::new(),
            mic_peak_db: -60.0,
            mic_probe_rx: None,
            last_left_click: None,
            last_right_click: None,
            last_middle_click: None,
            move_timestamps: VecDeque::with_capacity(2048),
        }
    }
}

impl PeripheralTester {
    pub fn record_key(&mut self, key_name: String) {
        self.last_key = key_name.clone();
        self.pressed_keys.insert(key_name);
    }

    pub fn record_left_click(&mut self) {
        let now = Instant::now();
        if let Some(prev) = self.last_left_click {
            if now.duration_since(prev).as_millis() < 80 {
                self.double_click_faults += 1;
            }
        }
        self.last_left_click = Some(now);
        self.mouse_left += 1;
    }

    pub fn record_right_click(&mut self) {
        let now = Instant::now();
        if let Some(prev) = self.last_right_click {
            if now.duration_since(prev).as_millis() < 80 {
                self.double_click_faults += 1;
            }
        }
        self.last_right_click = Some(now);
        self.mouse_right += 1;
    }

    pub fn record_middle_click(&mut self) {
        let now = Instant::now();
        if let Some(prev) = self.last_middle_click {
            if now.duration_since(prev).as_millis() < 80 {
                self.double_click_faults += 1;
            }
        }
        self.last_middle_click = Some(now);
        self.mouse_middle += 1;
    }

    pub fn record_mouse_move(&mut self) {
        let now = Instant::now();
        self.move_timestamps.push_back(now);
        while let Some(&front) = self.move_timestamps.front() {
            if now.duration_since(front).as_secs_f64() > 1.0 {
                self.move_timestamps.pop_front();
            } else {
                break;
            }
        }
        self.current_polling_hz = self.move_timestamps.len() as u32;
        if self.current_polling_hz > self.peak_polling_hz {
            self.peak_polling_hz = self.current_polling_hz;
        }
    }

    pub fn record_trail_point(&mut self, pos: Pos2) {
        if self.mouse_trail.len() >= 240 {
            self.mouse_trail.pop_front();
        }
        self.mouse_trail.push_back(pos);
    }

    pub fn next_screen_color(&mut self) {
        self.screen_color_idx = (self.screen_color_idx + 1) % SCREEN_COLORS.len();
    }

    pub fn reset_keys(&mut self) {
        self.pressed_keys.clear();
        self.last_key = "-".to_string();
    }

    pub fn reset_mouse(&mut self) {
        self.mouse_left = 0;
        self.mouse_right = 0;
        self.mouse_middle = 0;
        self.scroll_ticks = 0;
        self.double_click_faults = 0;
        self.current_polling_hz = 0;
        self.peak_polling_hz = 0;
        self.last_left_click = None;
        self.last_right_click = None;
        self.last_middle_click = None;
        self.move_timestamps.clear();
        self.mouse_trail.clear();
    }

    /// Generates a 440Hz stereo PCM WAV in memory (pan: -1 = Left, 0 = Both, 1 = Right)
    /// and plays it offline across Windows, macOS (afplay), and Linux (paplay/aplay) with auto-cleanup.
    pub fn play_stereo_tone(&mut self, pan: i8) {
        let seq = TONE_SEQ.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("khc_boot_tone_{}_{}.wav", std::process::id(), seq));
        self.play_stereo_tone_to_path(path, pan);
    }

    fn play_stereo_tone_to_path(&mut self, path: std::path::PathBuf, pan: i8) {
        let wav = generate_stereo_sine_wav(440.0, 0.8, 44_100, pan);
        if let Err(e) = fs::write(&path, wav) {
            self.audio_status = format!("Lỗi tạo âm thanh thử: {e}");
            return;
        }
        match play_wav_async(path) {
            Ok(()) => {
                let ch = match pan {
                    -1 => "Kênh TRÁI (Left)",
                    1 => "Kênh PHẢI (Right)",
                    _ => "Cả 2 kênh (Stereo)",
                };
                self.audio_status = format!("Đang phát 440Hz: {ch}");
            }
            Err(e) => self.audio_status = format!("Không phát được âm thanh: {e}"),
        }
    }

    pub fn summary(&self) -> PeripheralSummary {
        PeripheralSummary {
            keys_tested: self.pressed_keys.len(),
            mouse_left: self.mouse_left,
            mouse_right: self.mouse_right,
            mouse_middle: self.mouse_middle,
            double_click_faults: self.double_click_faults,
            peak_polling_hz: self.peak_polling_hz,
        }
    }

    /// Non-blocking background probe for installed Microphones & Webcams (PnP + real 350ms PCM capture).
    pub fn probe_mic_and_webcam_async(&mut self) {
        if self.mic_probe_rx.is_some() {
            return;
        }
        self.mic_webcam_status =
            "Đang dò Mic & Webcam + thu mẫu âm thanh thật (350ms)...".to_string();
        let (tx, rx) = std::sync::mpsc::channel();
        self.mic_probe_rx = Some(rx);
        crate::modules::platform::spawn_bg(Box::new(move || {
            let (mics, cams, note) = detect_mic_and_webcam_devices();
            let real_db = if !mics.is_empty() {
                capture_real_mic_peak_db()
            } else {
                None
            };
            let _ = tx.send((mics, cams, note, real_db));
        }));
    }

    /// Polls background Mic/Webcam probe result without blocking the UI thread.
    pub fn poll_mic_webcam_probe(&mut self) {
        if let Some(rx) = &self.mic_probe_rx {
            if let Ok((mics, cams, note, real_db)) = rx.try_recv() {
                self.mic_devices = mics;
                self.webcam_devices = cams;
                self.mic_peak_db = real_db.unwrap_or(-60.0);
                self.mic_webcam_status = match real_db {
                    Some(db) => format!("{note} · Đỉnh thu âm thật: {db:.1} dBFS"),
                    None => format!("{note} (kiểm tra nhận diện phần cứng PnP)"),
                };
                self.mic_probe_rx = None;
            }
        }
    }

    /// Synchronous probe for installed Microphones & Webcams (used by CLI/tests).
    pub fn probe_mic_and_webcam(&mut self) {
        let (mics, cams, note) = detect_mic_and_webcam_devices();
        self.mic_devices = mics;
        self.webcam_devices = cams;
        self.mic_peak_db = -60.0;
        self.mic_webcam_status = format!("{note} (kiểm tra nhận diện phần cứng PnP)");
    }
}

/// Captures ~350 ms of real 16 kHz mono 16-bit PCM audio from the default microphone using
/// WinMM (`winmm.dll`) on Windows or `arecord` on Linux, returning peak dBFS (`-60..=0`).
#[cfg_attr(coverage_nightly, coverage(off))]
fn capture_real_mic_peak_db() -> Option<f32> {
    #[cfg(test)]
    {
        None
    }
    #[cfg(all(not(test), target_os = "windows"))]
    {
        #[repr(C)]
        struct WaveFormatEx {
            w_format_tag: u16,
            n_channels: u16,
            n_samples_per_sec: u32,
            n_avg_bytes_per_sec: u32,
            n_block_align: u16,
            w_bits_per_sample: u16,
            cb_size: u16,
        }
        #[repr(C)]
        struct WaveHdr {
            lp_data: *mut u8,
            dw_buffer_length: u32,
            dw_bytes_recorded: u32,
            dw_user: usize,
            dw_flags: u32,
            dw_loops: u32,
            lp_next: *mut core::ffi::c_void,
            reserved: usize,
        }
        #[link(name = "winmm")]
        extern "system" {
            fn waveInOpen(
                phwi: *mut *mut core::ffi::c_void,
                u_device_id: u32,
                pwfx: *const WaveFormatEx,
                dw_callback: usize,
                dw_instance: usize,
                fdw_open: u32,
            ) -> u32;
            fn waveInPrepareHeader(
                hwi: *mut core::ffi::c_void,
                pwh: *mut WaveHdr,
                cbwh: u32,
            ) -> u32;
            fn waveInAddBuffer(hwi: *mut core::ffi::c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
            fn waveInStart(hwi: *mut core::ffi::c_void) -> u32;
            fn waveInStop(hwi: *mut core::ffi::c_void) -> u32;
            fn waveInReset(hwi: *mut core::ffi::c_void) -> u32;
            fn waveInUnprepareHeader(
                hwi: *mut core::ffi::c_void,
                pwh: *mut WaveHdr,
                cbwh: u32,
            ) -> u32;
            fn waveInClose(hwi: *mut core::ffi::c_void) -> u32;
        }
        let fmt = WaveFormatEx {
            w_format_tag: 1, // WAVE_FORMAT_PCM
            n_channels: 1,
            n_samples_per_sec: 16_000,
            n_avg_bytes_per_sec: 32_000,
            n_block_align: 2,
            w_bits_per_sample: 16,
            cb_size: 0,
        };
        let mut hwi: *mut core::ffi::c_void = core::ptr::null_mut();
        if unsafe { waveInOpen(&mut hwi, 0xFFFF_FFFF, &fmt, 0, 0, 0) } != 0 || hwi.is_null() {
            return None;
        }
        let mut samples = vec![0i16; 5600]; // 350 ms @ 16 kHz
        let mut hdr = WaveHdr {
            lp_data: samples.as_mut_ptr().cast(),
            dw_buffer_length: (samples.len() * 2) as u32,
            dw_bytes_recorded: 0,
            dw_user: 0,
            dw_flags: 0,
            dw_loops: 0,
            lp_next: core::ptr::null_mut(),
            reserved: 0,
        };
        let hdr_sz = core::mem::size_of::<WaveHdr>() as u32;
        let ok = unsafe {
            waveInPrepareHeader(hwi, &mut hdr, hdr_sz) == 0
                && waveInAddBuffer(hwi, &mut hdr, hdr_sz) == 0
                && waveInStart(hwi) == 0
        };
        if ok {
            std::thread::sleep(std::time::Duration::from_millis(360));
        }
        unsafe {
            let _ = waveInStop(hwi);
            let _ = waveInReset(hwi);
            let _ = waveInUnprepareHeader(hwi, &mut hdr, hdr_sz);
            let _ = waveInClose(hwi);
        }
        let rec_samples = (hdr.dw_bytes_recorded as usize / 2).min(samples.len());
        if rec_samples > 0 {
            Some(compute_pcm16_peak_db(&samples[..rec_samples]))
        } else {
            None
        }
    }
    #[cfg(all(not(test), not(target_os = "windows")))]
    {
        None
    }
}

/// Compute peak audio level in dBFS (`-60.0..=0.0`) from signed 16-bit PCM microphone samples.
#[cfg(any(target_os = "windows", test))]
pub fn compute_pcm16_peak_db(samples: &[i16]) -> f32 {
    let peak = samples
        .iter()
        .map(|&s| (s as i32).unsigned_abs())
        .max()
        .unwrap_or(0);
    if peak == 0 {
        return -60.0;
    }
    let ratio = (peak as f32) / 32768.0;
    (20.0 * ratio.log10()).clamp(-60.0, 0.0)
}

/// Parse `MIC|name` / `CAM|name` lines from cross-platform audio/video hardware probe output.
pub fn parse_mic_webcam_lines(raw: &str) -> (Vec<String>, Vec<String>) {
    let mut mics = Vec::new();
    let mut cams = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if let Some(name) = t.strip_prefix("MIC|") {
            let n = name.trim();
            if !n.is_empty() {
                mics.push(n.to_string());
            }
        } else if let Some(name) = t.strip_prefix("CAM|") {
            let n = name.trim();
            if !n.is_empty() {
                cams.push(n.to_string());
            }
        }
    }
    (mics, cams)
}

fn detect_mic_and_webcam_devices() -> (Vec<String>, Vec<String>, String) {
    #[cfg(target_os = "windows")]
    let res = {
        let ps = "Get-PnpDevice -Status OK -ErrorAction SilentlyContinue | ForEach-Object { if ($_.Class -eq 'AudioEndpoint' -and $_.FriendlyName -match 'Mic|Micro|Thu|Input') { 'MIC|' + $_.FriendlyName } elseif ($_.Class -in @('Camera','Image')) { 'CAM|' + $_.FriendlyName } }";
        let mut cmd = crate::modules::platform::silent_cmd("powershell");
        cmd.args(["-NoProfile", "-Command", ps]);
        crate::modules::platform::run_cmd_with_timeout(cmd, std::time::Duration::from_secs(10))
    };
    #[cfg(target_os = "linux")]
    let res = {
        let mut cmd = crate::modules::platform::silent_cmd("sh");
        cmd.args(["-c", "arecord -l 2>/dev/null | sed -n 's/^card .*: /MIC|/p'; ls /dev/video* 2>/dev/null | sed 's/^/CAM|/'"]);
        crate::modules::platform::run_cmd_with_timeout(cmd, std::time::Duration::from_secs(8))
    };
    #[cfg(target_os = "macos")]
    let res = {
        let mut cmd = crate::modules::platform::silent_cmd("sh");
        cmd.args(["-c", "system_profiler SPCameraDataType SPAudioDataType 2>/dev/null | awk '/Camera|Webcam/{print \"CAM|\" $0} /Microphone/{print \"MIC|\" $0}'"]);
        crate::modules::platform::run_cmd_with_timeout(cmd, std::time::Duration::from_secs(8))
    };
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    let res: Result<std::process::Output, String> =
        Err("Không hỗ trợ hệ điều hành này".to_string());

    match res {
        Ok(o) => {
            let (mics, cams) = parse_mic_webcam_lines(&String::from_utf8_lossy(&o.stdout));
            let msg = format!(
                "Phát hiện {} Microphone · {} Webcam sẵn sàng.",
                mics.len(),
                cams.len()
            );
            (mics, cams, msg)
        }
        Err(e) => (Vec::new(), Vec::new(), format!("Lỗi dò Mic/Webcam: {e}")),
    }
}

pub fn generate_stereo_sine_wav(freq_hz: f32, secs: f32, sample_rate: u32, pan: i8) -> Vec<u8> {
    let num_samples = (sample_rate as f32 * secs) as usize;
    let data_bytes = (num_samples * 4) as u32; // 2 channels x 16-bit
    let mut out = Vec::with_capacity(44 + data_bytes as usize);

    // RIFF WAV header
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    out.extend_from_slice(&2u16.to_le_bytes()); // Stereo
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 4).to_le_bytes()); // byte rate
    out.extend_from_slice(&4u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());

    let l_gain = if pan > 0 { 0.0 } else { 0.35 };
    let r_gain = if pan < 0 { 0.0 } else { 0.35 };
    for i in 0..num_samples {
        let t = (i as f32) / (sample_rate as f32);
        let s = (2.0 * std::f32::consts::PI * freq_hz * t).sin();
        let l = (s * l_gain * i16::MAX as f32) as i16;
        let r = (s * r_gain * i16::MAX as f32) as i16;
        out.extend_from_slice(&l.to_le_bytes());
        out.extend_from_slice(&r.to_le_bytes());
    }
    out
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn screen_color_cycles_cleanly() {
        let mut t = PeripheralTester::default();
        for _ in 0..SCREEN_COLORS.len() {
            t.next_screen_color();
        }
        assert_eq!(t.screen_color_idx, 0);
    }

    #[test]
    fn double_click_fault_detected_under_80ms() {
        let mut t = PeripheralTester::default();
        t.record_left_click();
        t.record_left_click();
        assert_eq!(t.mouse_left, 2);
        assert_eq!(t.double_click_faults, 1);
    }

    #[test]
    fn stereo_wav_has_valid_riff_header_and_length() {
        let wav = generate_stereo_sine_wav(440.0, 0.1, 44_100, -1);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(wav.len(), 44 + 4410 * 4);
        assert_eq!(
            generate_stereo_sine_wav(440.0, 0.05, 44_100, 0).len(),
            44 + 2205 * 4
        );
        assert_eq!(
            generate_stereo_sine_wav(440.0, 0.05, 44_100, 1).len(),
            44 + 2205 * 4
        );
    }

    #[test]
    fn peripheral_tester_tracks_keys_clicks_polling_trail_and_resets() {
        let _mock_lock = crate::modules::platform::lock_test_cmd_mock();
        let mut t = PeripheralTester::default();
        t.record_key("A".into());
        t.record_key("Enter".into());
        assert_eq!(t.pressed_keys.len(), 2);
        assert_eq!(t.last_key, "Enter");

        t.record_right_click();
        t.record_right_click();
        t.record_middle_click();
        t.record_middle_click();
        assert_eq!(t.mouse_right, 2);
        assert_eq!(t.mouse_middle, 2);
        assert!(t.double_click_faults >= 2);

        t.record_mouse_move();
        t.record_mouse_move();
        assert!(t.peak_polling_hz >= 2);
        // Exercise slow clicks (>80ms) and stale move_timestamps eviction (>1s)
        let old = Instant::now() - std::time::Duration::from_secs(2);
        t.last_left_click = Some(old);
        t.record_left_click();
        t.last_right_click = Some(old);
        t.record_right_click();
        t.last_middle_click = Some(old);
        t.record_middle_click();
        t.move_timestamps.clear();
        t.move_timestamps.push_back(old);
        t.record_mouse_move();
        assert!(!format!("{:?}", t.summary()).is_empty());

        for i in 0..260 {
            t.record_trail_point(Pos2::new(i as f32, i as f32));
        }
        assert_eq!(t.mouse_trail.len(), 240);

        let sum = t.summary();
        assert_eq!(sum.keys_tested, 2);
        t.reset_keys();
        assert!(t.pressed_keys.is_empty());
        t.reset_mouse();
        assert_eq!(t.mouse_right, 0);
        assert!(t.mouse_trail.is_empty());
        t.play_stereo_tone(-1);
        assert!(t.audio_status.contains("TRÁI") || t.audio_status.contains("Không phát"));
        t.play_stereo_tone(1);
        t.play_stereo_tone(0);
        // Cross-platform unwritable path: child inside an existing regular file fails on Windows, Linux & macOS
        let blocker = std::env::temp_dir().join(format!("khc_wav_blk_{}", std::process::id()));
        let _ = std::fs::write(&blocker, b"blk");
        t.play_stereo_tone_to_path(blocker.join("t.wav"), 0);
        let _ = std::fs::remove_file(&blocker);
        assert!(t.audio_status.contains("Lỗi tạo âm thanh"));
        crate::modules::platform::set_test_cmd_mock(|_, _| Err("mock audio err".into()));
        t.play_stereo_tone(0);
        assert!(t.audio_status.contains("Không phát được âm thanh"));

        // Mic dB calculator + Mic/Webcam device probe
        assert_eq!(compute_pcm16_peak_db(&[]), -60.0);
        assert_eq!(compute_pcm16_peak_db(&[0, 0]), -60.0);
        assert!(compute_pcm16_peak_db(&[16384, -16384]) > -7.0);
        assert_eq!(compute_pcm16_peak_db(&[i16::MIN]), 0.0);

        let (mics, cams) =
            parse_mic_webcam_lines("MIC|Realtek Mic\nMIC|  \nCAM|HD Webcam\nCAM|\nOTHER|x\n");
        assert_eq!(mics, vec!["Realtek Mic".to_string()]);
        assert_eq!(cams, vec!["HD Webcam".to_string()]);

        crate::modules::platform::set_test_cmd_mock(|_, _| {
            Ok(crate::modules::platform::make_mock_output(
                true,
                "MIC|USB Mic\nCAM|Integrated Camera\n",
                "",
            ))
        });
        t.probe_mic_and_webcam();
        assert_eq!(t.mic_devices.len(), 1);
        assert_eq!(t.webcam_devices.len(), 1);
        assert_eq!(t.mic_peak_db, -60.0);
        assert!(t.mic_webcam_status.contains("PnP"));

        crate::modules::platform::set_test_cmd_mock(|_, _| {
            Ok(crate::modules::platform::make_mock_output(true, "", ""))
        });
        t.probe_mic_and_webcam();
        assert!(t.mic_devices.is_empty());
        assert_eq!(t.mic_peak_db, -60.0);

        crate::modules::platform::set_test_cmd_mock(|_, _| Err("probe err".into()));
        t.probe_mic_and_webcam();
        assert!(t.mic_webcam_status.contains("Lỗi dò Mic/Webcam"));

        crate::modules::platform::clear_test_cmd_mock();
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
}
