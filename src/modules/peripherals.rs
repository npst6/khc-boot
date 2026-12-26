use crate::modules::platform::play_wav_async;
use eframe::egui::{Color32, Pos2};
use serde::Serialize;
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

#[derive(Debug, Clone, Serialize)]
pub struct PeripheralSummary {
    pub keys_tested: usize,
    pub mouse_left: u32,
    pub mouse_right: u32,
    pub mouse_middle: u32,
    pub double_click_faults: u32,
    pub peak_polling_hz: u32,
}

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
        crate::modules::platform::clear_test_cmd_mock();
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
}
