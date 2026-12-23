use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCategory {
    Storage,
    HardwareStress,
    RescueSystem,
    Utilities,
}

impl ToolCategory {
    pub fn title(self) -> &'static str {
        match self {
            Self::Storage => "1. Ổ cứng · SSD · Phân vùng · Boot USB",
            Self::HardwareStress => "2. Test CPU · GPU · RAM · Nhiệt độ",
            Self::RescueSystem => "3. Cứu hộ · Điều khiển từ xa · Hệ thống",
            Self::Utilities => "4. Quét trùng · Tiện ích văn phòng",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PortableTool {
    pub name: &'static str,
    pub desc: &'static str,
    pub category: ToolCategory,
    pub rel_candidates: &'static [&'static str],
    pub resolved_path: Option<PathBuf>,
}

pub struct ToolLauncher {
    pub tools: Vec<PortableTool>,
    pub last_status: String,
}

impl ToolLauncher {
    pub fn discover() -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));

        let mut search_roots = vec![exe_dir.clone()];
        if let Some(p1) = exe_dir.parent() {
            search_roots.push(p1.to_path_buf());
            if let Some(p2) = p1.parent() {
                search_roots.push(p2.to_path_buf());
            }
        }

        let catalog: Vec<(&'static str, &'static str, ToolCategory, &'static [&'static str])> = vec![
            // Storage & Boot
            (
                "CrystalDiskInfo 9.9.5",
                "Xem % sức khỏe SMART, nhiệt độ, TBW SSD/HDD",
                ToolCategory::Storage,
                &[
                    "CrystalDiskInfo-9.9.5\\DiskInfo64.exe",
                    "Test-Phan-Cung\\CrystalDiskInfo-9.9.5\\DiskInfo64.exe",
                    "02_Ky-Thuat-PC\\Test-Phan-Cung\\CrystalDiskInfo-9.9.5\\DiskInfo64.exe",
                ],
            ),
            (
                "CrystalDiskMark 9.0.3",
                "Đo tốc độ đọc/ghi chuẩn công nghiệp SSD/NVMe",
                ToolCategory::Storage,
                &[
                    "CrystalDiskMark-9.0.3\\DiskMark64.exe",
                    "Test-Phan-Cung\\CrystalDiskMark-9.0.3\\DiskMark64.exe",
                    "02_Ky-Thuat-PC\\Test-Phan-Cung\\CrystalDiskMark-9.0.3\\DiskMark64.exe",
                ],
            ),
            (
                "MiniTool Partition Wizard",
                "Chia ổ, gộp phân vùng, chuyển MBR/GPT, clone ổ",
                ToolCategory::Storage,
                &[
                    "MiniTool Partition Wizard 12\\partitionwizard.exe",
                    "02_Ky-Thuat-PC\\MiniTool Partition Wizard 12\\partitionwizard.exe",
                ],
            ),
            (
                "Rufus 4.16 Portable",
                "Tạo USB cài Windows 10/11 & Boot UEFI/Legacy",
                ToolCategory::Storage,
                &["rufus-4.16p.exe", "02_Ky-Thuat-PC\\rufus-4.16p.exe"],
            ),
            (
                "AVL Boot Master",
                "Quản lý & tạo USB cứu hộ AVL Boot",
                ToolCategory::Storage,
                &[
                    "AVLBootMaster-1.0.0.2-win-x64\\AVLBootMaster.exe",
                    "02_Ky-Thuat-PC\\AVLBootMaster-1.0.0.2-win-x64\\AVLBootMaster.exe",
                ],
            ),
            // Hardware & Stress
            (
                "OCCT 18.0.3",
                "Stress test tổng lực CPU + RAM + GPU + VRAM + PSU",
                ToolCategory::HardwareStress,
                &[
                    "OCCT-18.0.3-Portable.exe",
                    "Test-Phan-Cung\\OCCT-18.0.3-Portable.exe",
                    "02_Ky-Thuat-PC\\Test-Phan-Cung\\OCCT-18.0.3-Portable.exe",
                ],
            ),
            (
                "GPU-Z 2.72",
                "Soi thông số VGA, BIOS, chip VRAM, phát hiện VGA fake",
                ToolCategory::HardwareStress,
                &[
                    "GPU-Z-2.72.0-Portable.exe",
                    "Test-Phan-Cung\\GPU-Z-2.72.0-Portable.exe",
                    "02_Ky-Thuat-PC\\Test-Phan-Cung\\GPU-Z-2.72.0-Portable.exe",
                ],
            ),
            (
                "FurMark 2.10",
                "Stress test nhiệt độ & độ ổn định card đồ họa VGA",
                ToolCategory::HardwareStress,
                &[
                    "FurMark_2.10.2_win64\\FurMark_win64\\FurMark_GUI.exe",
                    "02_Ky-Thuat-PC\\FurMark_2.10.2_win64\\FurMark_win64\\FurMark_GUI.exe",
                ],
            ),
            (
                "HWiNFO64 8.55",
                "Đọc toàn bộ cảm biến Main, CPU, RAM, VRM, Quạt",
                ToolCategory::HardwareStress,
                &[
                    "hwi_855_6110\\HWiNFO64.exe",
                    "02_Ky-Thuat-PC\\hwi_855_6110\\HWiNFO64.exe",
                ],
            ),
            (
                "CPU-Z 3.01",
                "Xem nhanh CPU, Mainboard, từng khe RAM & Bench",
                ToolCategory::HardwareStress,
                &[
                    "cpu-z_3.01-en\\cpuz_x64.exe",
                    "02_Ky-Thuat-PC\\cpu-z_3.01-en\\cpuz_x64.exe",
                ],
            ),
            (
                "LibreHardwareMonitor",
                "Theo dõi nhiệt độ & tốc độ quạt mã nguồn mở",
                ToolCategory::HardwareStress,
                &[
                    "LibreHardwareMonitor\\LibreHardwareMonitor.exe",
                    "Test-Phan-Cung\\LibreHardwareMonitor\\LibreHardwareMonitor.exe",
                    "02_Ky-Thuat-PC\\Test-Phan-Cung\\LibreHardwareMonitor\\LibreHardwareMonitor.exe",
                ],
            ),
            // Rescue & Remote
            (
                "RustDesk 1.5.5",
                "Điều khiển máy tính từ xa thuần Rust (Portable)",
                ToolCategory::RescueSystem,
                &[
                    "rustdesk-1.5.5-x86_64.exe",
                    "02_Ky-Thuat-PC\\rustdesk-1.5.5-x86_64.exe",
                ],
            ),
            (
                "RAMMap (Sysinternals)",
                "Phân tích & giải phóng bộ nhớ RAM chuyên sâu",
                ToolCategory::RescueSystem,
                &[
                    "RAMMap\\RAMMap64a.exe",
                    "02_Ky-Thuat-PC\\RAMMap\\RAMMap64a.exe",
                ],
            ),
            (
                "Revo Uninstaller Pro",
                "Gỡ sạch phần mềm cứng đầu & dọn Registry",
                ToolCategory::RescueSystem,
                &[
                    "RevoUninstallerPro\\RevoUPPort.exe",
                    "02_Ky-Thuat-PC\\RevoUninstallerPro\\RevoUPPort.exe",
                ],
            ),
            // Utilities
            (
                "Krokiet (Czkawka Rust)",
                "Quét file trùng, ảnh giống nhau & thư mục rỗng",
                ToolCategory::Utilities,
                &["krokiet.exe", "01_Dev-Rust\\krokiet.exe"],
            ),
            (
                "UniKey Portable",
                "Bộ gõ Tiếng Việt chạy ngay không cần cài",
                ToolCategory::Utilities,
                &[
                    "03_Van-Phong\\UniKey\\UniKeyNT.exe",
                    "UniKey\\UniKeyNT.exe",
                ],
            ),
        ];

        let tools: Vec<PortableTool> = catalog
            .into_iter()
            .map(|(name, desc, category, rel_candidates)| {
                let resolved_path = resolve_tool(&search_roots, rel_candidates);
                PortableTool {
                    name,
                    desc,
                    category,
                    rel_candidates,
                    resolved_path,
                }
            })
            .collect();

        let found_count = tools.iter().filter(|t| t.resolved_path.is_some()).count();
        let last_status = format!(
            "Đã tự nhận diện {}/{} công cụ Portable trên ổ đĩa hiện tại. Bấm vào thẻ bất kỳ để mở ngay.",
            found_count,
            tools.len()
        );

        Self { tools, last_status }
    }

    pub fn launch(&mut self, index: usize) {
        let Some(tool) = self.tools.get(index) else {
            return;
        };
        let Some(path) = &tool.resolved_path else {
            self.last_status = format!("Không tìm thấy tệp thực thi của {} trên ổ này.", tool.name);
            return;
        };
        let mut cmd = Command::new(path);
        if let Some(dir) = path.parent() {
            cmd.current_dir(dir);
        }
        match cmd.spawn() {
            Ok(_) => self.last_status = format!("Đã mở: {} ({})", tool.name, path.display()),
            Err(e) => self.last_status = format!("Lỗi khi mở {}: {}", tool.name, e),
        }
    }
}

fn resolve_tool(roots: &[PathBuf], candidates: &[&str]) -> Option<PathBuf> {
    for root in roots {
        for rel in candidates {
            let p = root.join(rel);
            if Path::new(&p).is_file() {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_catalog_is_non_empty() {
        let l = ToolLauncher::discover();
        assert!(l.tools.len() >= 15);
    }
}
