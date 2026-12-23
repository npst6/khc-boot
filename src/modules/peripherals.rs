use eframe::egui::Color32;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::time::Instant;

pub const SCREEN_COLORS: [(&str, Color32); 6] = [
    ("Do (Red)", Color32::from_rgb(255, 0, 0)),
    ("Xanh la (Green)", Color32::from_rgb(0, 255, 0)),
    ("Xanh duong (Blue)", Color32::from_rgb(0, 0, 255)),
    ("Trang (White)", Color32::from_rgb(255, 255, 255)),
    ("Den (Black - Ho sang)", Color32::from_rgb(0, 0, 0)),
    ("Xam 50% (Gray)", Color32::from_rgb(128, 128, 128)),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeripheralSummary {
    pub keys_tested: usize,
    pub mouse_left: u32,
    pub mouse_right: u32,
    pub mouse_middle: u32,
    pub double_click_faults: u32,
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
    last_left_click: Option<Instant>,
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
            last_left_click: None,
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
        self.last_left_click = None;
    }

    pub fn summary(&self) -> PeripheralSummary {
        PeripheralSummary {
            keys_tested: self.pressed_keys.len(),
            mouse_left: self.mouse_left,
            mouse_right: self.mouse_right,
            mouse_middle: self.mouse_middle,
            double_click_faults: self.double_click_faults,
        }
    }
}

#[cfg(test)]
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
}
