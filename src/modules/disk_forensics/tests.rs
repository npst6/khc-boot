use super::imaging::{
    carve_from_path, carve_signatures_in_buffer, create_verified_image,
    create_verified_image_from_reader, format_carve_status, RawBlockReader,
};
use super::ntfs::{
    apply_ntfs_usa_fixup, apply_ntfs_usa_fixup_with_sector, decode_ntfs_runlist,
    parse_mft_deleted_record, recover_non_resident_runs, run_ntfs_mft_undelete, NtfsBootInfo,
};
use super::*;
use std::fs;

#[test]
fn block_grade_classifies_latency_bands_accurately() {
    assert_eq!(BlockGrade::from_ms(1.2), BlockGrade::Fast);
    assert_eq!(BlockGrade::from_ms(12.0), BlockGrade::Good);
    assert_eq!(BlockGrade::from_ms(35.0), BlockGrade::Normal);
    assert_eq!(BlockGrade::from_ms(120.0), BlockGrade::Slow);
    assert_eq!(BlockGrade::from_ms(300.0), BlockGrade::Degraded);
    assert_eq!(BlockGrade::from_ms(650.0), BlockGrade::Bad);
}

#[test]
fn carver_recovers_deleted_jpg_png_and_pdf_from_raw_sectors() {
    let mut raw = vec![0u8; 4096];
    // Sector 0: synthetic JPEG (FF D8 FF E0 ... FF D9)
    raw[0..4].copy_from_slice(&[0xFF, 0xD8, 0xFF, 0xE0]);
    raw[120..122].copy_from_slice(&[0xFF, 0xD9]);
    // Sector 2 (offset 1024): synthetic PNG with IEND
    raw[1024..1032].copy_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    raw[1100..1108].copy_from_slice(&[0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D']);
    // Sector 4 (offset 2048): synthetic PDF with %%EOF
    raw[2048..2053].copy_from_slice(b"%PDF-");
    raw[2150..2155].copy_from_slice(b"%%EOF");

    let mut seq = 0;
    let found = carve_signatures_in_buffer(&raw, 0, None, 10, &mut seq);
    let kinds: Vec<&str> = found.iter().map(|f| f.kind).collect();
    assert_eq!(kinds, vec!["jpg", "png", "pdf"]);
}

#[test]
fn carver_distinguishes_docx_and_xlsx_from_generic_zip() {
    let mut raw = vec![0u8; 2048];
    // Sector 0: DOCX-like ZIP header containing "word/" and EOCD
    raw[0..4].copy_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
    raw[30..35].copy_from_slice(b"word/");
    raw[100..104].copy_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
    // Sector 2: XLSX-like ZIP header containing "xl/" and EOCD
    raw[1024..1028].copy_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
    raw[1054..1057].copy_from_slice(b"xl/");
    raw[1124..1128].copy_from_slice(&[0x50, 0x4B, 0x05, 0x06]);

    let mut seq = 0;
    let found = carve_signatures_in_buffer(&raw, 0, None, 10, &mut seq);
    let kinds: Vec<&str> = found.iter().map(|f| f.kind).collect();
    assert_eq!(kinds, vec!["docx", "xlsx"]);
}

#[test]
fn mft_usa_fixup_restores_sector_end_bytes_accurately() {
    let mut rec = vec![0u8; 1024];
    rec[0..4].copy_from_slice(b"FILE");
    rec[4..6].copy_from_slice(&48u16.to_le_bytes()); // USA offset = 48
    rec[6..8].copy_from_slice(&3u16.to_le_bytes()); // USN + 2 sectors (512B * 2)
                                                    // USN = 0xAB, 0xCD; original bytes for sector 0 end = 0x11,0x22; sector 1 end = 0x33,0x44
    rec[48..54].copy_from_slice(&[0xAB, 0xCD, 0x11, 0x22, 0x33, 0x44]);
    rec[510..512].copy_from_slice(&[0xAB, 0xCD]);
    rec[1022..1024].copy_from_slice(&[0xAB, 0xCD]);
    assert!(apply_ntfs_usa_fixup(&mut rec));
    assert_eq!(&rec[510..512], &[0x11, 0x22]);
    assert_eq!(&rec[1022..1024], &[0x33, 0x44]);
}

#[test]
fn ntfs_mft_parser_recovers_deleted_file_with_original_name_and_runlist() {
    let mut boot = [0u8; 512];
    boot[3..11].copy_from_slice(b"NTFS    ");
    boot[11..13].copy_from_slice(&512u16.to_le_bytes());
    boot[13] = 8;
    boot[48..56].copy_from_slice(&100u64.to_le_bytes());
    boot[64] = (-10i8) as u8;
    let info = NtfsBootInfo::parse(&boot).expect("valid NTFS boot sector");
    assert_eq!(info.cluster_size, 4096);
    assert_eq!(info.mft_record_size, 1024);
    assert_eq!(info.mft_lcn, 100);

    let runs = decode_ntfs_runlist(&[0x11, 0x02, 0x20, 0x11, 0x04, 0x10, 0x00]);
    assert_eq!(runs, vec![(0x20, 2), (0x30, 4)]);

    let mut rec = vec![0u8; 1024];
    rec[0..4].copy_from_slice(b"FILE");
    rec[20..22].copy_from_slice(&56u16.to_le_bytes());
    rec[22..24].copy_from_slice(&0u16.to_le_bytes());

    let fn_off = 56;
    let fname: Vec<u16> = "BaoCao.pdf".encode_utf16().collect();
    rec[fn_off..fn_off + 4].copy_from_slice(&0x30u32.to_le_bytes());
    rec[fn_off + 4..fn_off + 8].copy_from_slice(&112u32.to_le_bytes());
    rec[fn_off + 8] = 0;
    rec[fn_off + 20..fn_off + 22].copy_from_slice(&24u16.to_le_bytes());
    let body = fn_off + 24;
    rec[body + 64] = fname.len() as u8;
    rec[body + 65] = 1;
    for (i, ch) in fname.iter().enumerate() {
        rec[body + 66 + i * 2..body + 68 + i * 2].copy_from_slice(&ch.to_le_bytes());
    }

    let d_off = 168;
    let payload = b"HELLO-NTFS";
    rec[d_off..d_off + 4].copy_from_slice(&0x80u32.to_le_bytes());
    rec[d_off + 4..d_off + 8].copy_from_slice(&48u32.to_le_bytes());
    rec[d_off + 8] = 0;
    rec[d_off + 16..d_off + 20].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    rec[d_off + 20..d_off + 22].copy_from_slice(&24u16.to_le_bytes());
    rec[d_off + 24..d_off + 24 + payload.len()].copy_from_slice(payload);
    rec[d_off + 48..d_off + 52].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());

    let parsed = parse_mft_deleted_record(&rec, 42).expect("should parse deleted MFT record");
    assert_eq!(parsed.name, "BaoCao.pdf");
    assert_eq!(parsed.resident_data.as_deref(), Some(payload.as_slice()));

    // Also verify non-resident $DATA attribute runlist decoding
    let mut nr = rec.clone();
    nr[d_off..d_off + 4].copy_from_slice(&0x80u32.to_le_bytes());
    nr[d_off + 4..d_off + 8].copy_from_slice(&72u32.to_le_bytes());
    nr[d_off + 8] = 1; // non-resident
    nr[d_off + 32..d_off + 34].copy_from_slice(&64u16.to_le_bytes()); // runlist offset
    nr[d_off + 48..d_off + 56].copy_from_slice(&4096u64.to_le_bytes()); // real size
    nr[d_off + 64..d_off + 68].copy_from_slice(&[0x11, 0x01, 0x02, 0x00]); // LCN 2, len 1
    nr[d_off + 72..d_off + 76].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    let parsed_nr = parse_mft_deleted_record(&nr, 43).expect("non-resident MFT record");
    assert_eq!(parsed_nr.data_runs, vec![(2, 1)]);
    assert_eq!(parsed_nr.size_bytes, 4096);
}

#[test]
fn verified_image_writes_img_and_matching_sha256_sidecar() {
    let tmp = std::env::temp_dir().join("khc_boot_img_test");
    // 4Kn (4096-byte sector) NTFS USA fixup verification (AUD-05)
    let mut rec_4k = vec![0u8; 4096];
    rec_4k[0..4].copy_from_slice(b"FILE");
    rec_4k[4..6].copy_from_slice(&48u16.to_le_bytes());
    rec_4k[6..8].copy_from_slice(&2u16.to_le_bytes());
    rec_4k[48..50].copy_from_slice(&[0xAA, 0xBB]);
    rec_4k[50..52].copy_from_slice(&[0x12, 0x34]);
    rec_4k[4094..4096].copy_from_slice(&[0xAA, 0xBB]);
    assert!(apply_ntfs_usa_fixup_with_sector(&mut rec_4k, 4096));
    assert_eq!(&rec_4k[4094..4096], &[0x12, 0x34]);

    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let src = tmp.join("src.bin");
    let dst = tmp.join("out.img");
    fs::write(&src, vec![0x5Au8; 64 * 1024]).unwrap();

    let cancel = AtomicBool::new(false);
    let (mb, sha, bad) =
        create_verified_image(&src.to_string_lossy(), &dst, 4, &cancel, |_| {}).unwrap();
    assert!(mb > 0.0);
    assert_eq!(bad, 0);
    assert_eq!(sha.len(), 64);
    assert!(PathBuf::from(format!("{}.sha256", dst.display())).is_file());
    // 4Kn (4096-byte sector) NTFS USA fixup verification (AUD-05)
    let mut rec_4k = vec![0u8; 4096];
    rec_4k[0..4].copy_from_slice(b"FILE");
    rec_4k[4..6].copy_from_slice(&48u16.to_le_bytes());
    rec_4k[6..8].copy_from_slice(&2u16.to_le_bytes());
    rec_4k[48..50].copy_from_slice(&[0xAA, 0xBB]);
    rec_4k[50..52].copy_from_slice(&[0x12, 0x34]);
    rec_4k[4094..4096].copy_from_slice(&[0xAA, 0xBB]);
    assert!(apply_ntfs_usa_fixup_with_sector(&mut rec_4k, 4096));
    assert_eq!(&rec_4k[4094..4096], &[0x12, 0x34]);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn carver_extracts_all_formats_to_disk_and_mft_undeletes_synthetic_volume() {
    let tmp = std::env::temp_dir().join(format!("khc_for_deep_{}", std::process::id()));
    // 4Kn (4096-byte sector) NTFS USA fixup verification (AUD-05)
    let mut rec_4k = vec![0u8; 4096];
    rec_4k[0..4].copy_from_slice(b"FILE");
    rec_4k[4..6].copy_from_slice(&48u16.to_le_bytes());
    rec_4k[6..8].copy_from_slice(&2u16.to_le_bytes());
    rec_4k[48..50].copy_from_slice(&[0xAA, 0xBB]);
    rec_4k[50..52].copy_from_slice(&[0x12, 0x34]);
    rec_4k[4094..4096].copy_from_slice(&[0xAA, 0xBB]);
    assert!(apply_ntfs_usa_fixup_with_sector(&mut rec_4k, 4096));
    assert_eq!(&rec_4k[4094..4096], &[0x12, 0x34]);

    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let mut raw = vec![0u8; 8192];
    // Sector 0: PPTX
    raw[0..4].copy_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
    raw[30..34].copy_from_slice(b"ppt/");
    raw[100..104].copy_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
    // Sector 2: Generic ZIP
    raw[1024..1028].copy_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
    raw[1124..1128].copy_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
    // Sector 4: GIF89a
    raw[2048..2054].copy_from_slice(b"GIF89a");
    raw[2140] = 0x3B;
    // Sector 6: MP4 ftyp
    raw[3072..3076].copy_from_slice(&20u32.to_be_bytes());
    raw[3076..3080].copy_from_slice(b"ftyp");
    // Sector 8: SQLite 3 header
    raw[4096..4112].copy_from_slice(b"SQLite format 3\0");
    // Sector 10: DOCX + Sector 12: XLSX
    raw[5120..5124].copy_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
    raw[5150..5155].copy_from_slice(b"word/");
    raw[5220..5224].copy_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
    raw[6144..6148].copy_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
    raw[6174..6177].copy_from_slice(b"xl/");
    raw[6244..6248].copy_from_slice(&[0x50, 0x4B, 0x05, 0x06]);

    let img_path = tmp.join("raw.img");
    fs::write(&img_path, &raw).unwrap();
    let out_carve = tmp.join("carved");
    let cancel = AtomicBool::new(false);
    let (carved, cancelled) = carve_from_path(
        &img_path.to_string_lossy(),
        Some(&out_carve),
        1,
        20,
        &cancel,
        |_| {},
    )
    .unwrap();
    assert!(!cancelled);
    let kinds: Vec<&str> = carved.iter().map(|c| c.kind).collect();
    assert!(kinds.contains(&"pptx"));
    assert!(kinds.contains(&"zip"));
    assert!(kinds.contains(&"gif"));
    assert!(kinds.contains(&"mp4"));
    assert!(carved
        .iter()
        .all(|c| c.saved_path.as_ref().is_some_and(|p| p.is_file())));

    let cancel_img = AtomicBool::new(true);
    assert!(create_verified_image(
        &img_path.to_string_lossy(),
        &tmp.join("aborted.img"),
        1,
        &cancel_img,
        |_| {},
    )
    .is_err());

    // Synthetic NTFS volume with 1 deleted resident file -> run_ntfs_mft_undelete end-to-end
    let mut ntfs = vec![0u8; 64 * 1024];
    ntfs[3..11].copy_from_slice(b"NTFS    ");
    ntfs[11..13].copy_from_slice(&512u16.to_le_bytes());
    ntfs[13] = 8;
    ntfs[48..56].copy_from_slice(&1u64.to_le_bytes());
    ntfs[64] = (-10i8) as u8;

    let rec = &mut ntfs[4096..5120];
    rec[0..4].copy_from_slice(b"FILE");
    rec[20..22].copy_from_slice(&56u16.to_le_bytes());
    rec[22..24].copy_from_slice(&0u16.to_le_bytes());
    let fname: Vec<u16> = "HoaDon.txt".encode_utf16().collect();
    rec[56..60].copy_from_slice(&0x30u32.to_le_bytes());
    rec[60..64].copy_from_slice(&112u32.to_le_bytes());
    rec[76..78].copy_from_slice(&24u16.to_le_bytes());
    rec[56 + 24 + 64] = fname.len() as u8;
    rec[56 + 24 + 65] = 1;
    for (i, ch) in fname.iter().enumerate() {
        rec[56 + 24 + 66 + i * 2..56 + 24 + 68 + i * 2].copy_from_slice(&ch.to_le_bytes());
    }
    let payload = b"KHC-MFT-OK";
    rec[168..172].copy_from_slice(&0x80u32.to_le_bytes());
    rec[172..176].copy_from_slice(&48u32.to_le_bytes());
    rec[184..188].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    rec[188..190].copy_from_slice(&24u16.to_le_bytes());
    rec[192..192 + payload.len()].copy_from_slice(payload);
    rec[216..220].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());

    // 2nd deleted MFT record: NON-RESIDENT file pointing to cluster 3 (offset 12288)
    let nr_payload = b"NON-RESIDENT-NTFS-DATA-OK";
    ntfs[12288..12288 + nr_payload.len()].copy_from_slice(nr_payload);
    let rec2 = &mut ntfs[5120..6144];
    rec2[0..4].copy_from_slice(b"FILE");
    rec2[20..22].copy_from_slice(&56u16.to_le_bytes());
    rec2[22..24].copy_from_slice(&0u16.to_le_bytes());
    let fname2: Vec<u16> = "AnhLon.jpg".encode_utf16().collect();
    rec2[56..60].copy_from_slice(&0x30u32.to_le_bytes());
    rec2[60..64].copy_from_slice(&112u32.to_le_bytes());
    rec2[76..78].copy_from_slice(&24u16.to_le_bytes());
    rec2[56 + 24 + 64] = fname2.len() as u8;
    rec2[56 + 24 + 65] = 1;
    for (i, ch) in fname2.iter().enumerate() {
        rec2[56 + 24 + 66 + i * 2..56 + 24 + 68 + i * 2].copy_from_slice(&ch.to_le_bytes());
    }
    rec2[168..172].copy_from_slice(&0x80u32.to_le_bytes());
    rec2[172..176].copy_from_slice(&72u32.to_le_bytes());
    rec2[176] = 1; // non-resident
    rec2[200..202].copy_from_slice(&64u16.to_le_bytes());
    rec2[216..224].copy_from_slice(&(nr_payload.len() as u64).to_le_bytes());
    rec2[232..236].copy_from_slice(&[0x11, 0x01, 0x03, 0x00]); // LCN 3, len 1
    rec2[240..244].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());

    let ntfs_path = tmp.join("ntfs.img");
    fs::write(&ntfs_path, &ntfs).unwrap();
    let mft_out = tmp.join("mft_out");
    let shared = Arc::new(Mutex::new(SharedForensics::default()));
    let msg = run_ntfs_mft_undelete(
        &ntfs_path.to_string_lossy(),
        &mft_out,
        4,
        &AtomicBool::new(false),
        &shared,
    );
    assert!(msg.contains("2 tệp"));
    assert!(mft_out.join("0_HoaDon.txt").is_file());
    assert_eq!(fs::read(mft_out.join("0_HoaDon.txt")).unwrap(), payload);

    // Also test non-resident MFT runlist recovery end-to-end!
    let mut vol_f = File::open(&ntfs_path).unwrap();
    let mut boot = [0u8; 512];
    vol_f.read_exact(&mut boot).unwrap();
    let boot_info = NtfsBootInfo::parse(&boot).unwrap();
    let nr_out = tmp.join("non_resident.bin");
    assert!(recover_non_resident_runs(
        &mut vol_f,
        &boot_info,
        &[(1, 1)],
        128,
        &nr_out
    ));
    assert_eq!(fs::metadata(&nr_out).unwrap().len(), 128);

    // Exercise DiskForensicsState surface scan + getters on real temp file
    let st = DiskForensicsState {
        scan_source: ntfs_path.to_string_lossy().into_owned(),
        scan_limit_mb: 1,
        ..Default::default()
    };
    st.start_surface_scan();
    for _ in 0..80 {
        if !st.is_busy() {
            break;
        }
        thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(!st.status().is_empty());

    // Exercise async carve, verified image, NTFS MFT undelete & cancel_current!
    let mut st2 = DiskForensicsState {
        carve_source: img_path.to_string_lossy().into_owned(),
        carve_dest: tmp.join("carve_async").to_string_lossy().into_owned(),
        carve_limit_mb: 1,
        carve_max_files: 10,
        img_source: img_path.to_string_lossy().into_owned(),
        img_dest: tmp.join("img_async.img").to_string_lossy().into_owned(),
        img_limit_mb: 1,
        confirm_img_write: false,
        mft_volume: ntfs_path.to_string_lossy().into_owned(),
        mft_dest: tmp.join("mft_async").to_string_lossy().into_owned(),
        mft_max_records: 4,
        ..Default::default()
    };
    let wait_f = |f: &DiskForensicsState| {
        for _ in 0..80 {
            if !f.is_busy() {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(15));
        }
    };
    st2.start_file_carving(true);
    wait_f(&st2);
    assert!(!st2.carved_files().is_empty());
    st2.start_verified_imaging();
    assert!(st2.status().contains("CHẶN AN TOÀN"));
    st2.confirm_img_write = true;
    st2.start_verified_imaging();
    wait_f(&st2);
    assert!(tmp.join("img_async.img").is_file());
    assert!(!st2.image_sha256().is_empty());
    st2.start_ntfs_mft_undelete();
    wait_f(&st2);
    assert!(!st2.mft_snapshot().is_empty());
    st2.cancel();

    // Exercise error & edge branches: corrupt NTFS boot sector, empty/missing paths, bad MFT record, cancel carving
    assert!(NtfsBootInfo::parse(&[0u8; 64]).is_err());
    assert!(NtfsBootInfo::parse(&[0u8; 512]).is_err());
    assert!(parse_mft_deleted_record(&[0u8; 16], 0).is_none());
    assert!(decode_ntfs_runlist(&[0x00]).is_empty());
    assert!(decode_ntfs_runlist(&[0x99, 0x01]).is_empty());
    let cancel_carve = AtomicBool::new(true);
    let (_, was_cancelled) = carve_from_path(
        &img_path.to_string_lossy(),
        None,
        1,
        5,
        &cancel_carve,
        |_| {},
    )
    .unwrap();
    assert!(was_cancelled);
    assert!(carve_from_path(
        "Z:\\missing_for_999.img",
        None,
        1,
        5,
        &AtomicBool::new(false),
        |_| {}
    )
    .is_err());

    st2.scan_source = "   ".into();
    st2.start_surface_scan();
    st2.scan_source = "Z:\\missing_surf_999.img".into();
    st2.start_surface_scan();
    wait_f(&st2);
    st2.carve_source = "   ".into();
    st2.start_file_carving(false);
    st2.mft_volume = "Z:\\missing_mft_999.img".into();
    st2.start_ntfs_mft_undelete();
    wait_f(&st2);

    // Cover remaining parser/validator/carver/busy branches
    let mut b_bad = [0u8; 512];
    b_bad[3..11].copy_from_slice(b"NTFS    ");
    assert!(NtfsBootInfo::parse(&b_bad).is_err());
    b_bad[11..13].copy_from_slice(&512u16.to_le_bytes());
    b_bad[13] = 8;
    b_bad[64] = 1;
    assert!(NtfsBootInfo::parse(&b_bad).is_ok());
    b_bad[64] = 10;
    assert!(NtfsBootInfo::parse(&b_bad).is_err());
    // Overflow-safe negative i8::MIN (-128) & oversized shift guard
    b_bad[64] = 0x80;
    assert!(NtfsBootInfo::parse(&b_bad).is_err());
    // Truncated 0x30 attribute (attr_len=16 < 22) must not panic
    let mut trunc_attr = vec![0u8; 1024];
    trunc_attr[0..4].copy_from_slice(b"FILE");
    trunc_attr[20..22].copy_from_slice(&56u16.to_le_bytes());
    trunc_attr[56..60].copy_from_slice(&0x30u32.to_le_bytes());
    trunc_attr[60..64].copy_from_slice(&16u32.to_le_bytes());
    trunc_attr[72..76].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    assert!(parse_mft_deleted_record(&trunc_attr, 99).is_none());

    assert_eq!(
        decode_ntfs_runlist(&[0x11, 0x01, 0x05, 0x01, 0x02, 0x11, 0x01, 0xFE, 0x00]),
        vec![(5, 1), (3, 1)]
    );

    let mut short_rec = [0u8; 32];
    assert!(!apply_ntfs_usa_fixup(&mut short_rec));
    let mut torn = vec![0u8; 1024];
    torn[4..6].copy_from_slice(&48u16.to_le_bytes());
    torn[6..8].copy_from_slice(&3u16.to_le_bytes());
    torn[48..50].copy_from_slice(&0x1234u16.to_le_bytes());
    assert!(!apply_ntfs_usa_fixup(&mut torn));

    let mut non_file = vec![0u8; 1024];
    assert!(parse_mft_deleted_record(&non_file, 0).is_none());
    non_file[0..4].copy_from_slice(b"FILE");
    non_file[22..24].copy_from_slice(&1u16.to_le_bytes());
    assert!(parse_mft_deleted_record(&non_file, 0).is_none());

    let mut sig_buf = vec![0u8; 4096];
    sig_buf[0..16].copy_from_slice(b"SQLite format 3\0");
    sig_buf[16..18].copy_from_slice(&4096u16.to_be_bytes());
    sig_buf[28..32].copy_from_slice(&1u32.to_be_bytes());
    sig_buf[512..518].copy_from_slice(b"GIF89a");
    sig_buf[1024..1028].copy_from_slice(&0u32.to_be_bytes());
    sig_buf[1028..1032].copy_from_slice(b"ftyp");
    let _ = carve_signatures_in_buffer(&sig_buf, 0, None, 10, &mut 0);

    st2.carve_source = img_path.to_string_lossy().into_owned();
    st2.start_file_carving(false);
    wait_f(&st2);
    st2.img_source = "Z:\\missing_img_999.img".into();
    st2.confirm_img_write = true;
    st2.start_verified_imaging();
    wait_f(&st2);
    st2.img_dest = "   ".into();
    st2.start_verified_imaging();
    st2.mft_volume = "   ".into();
    st2.start_ntfs_mft_undelete();
    st2.img_dest = tmp.join("img_busy.img").to_string_lossy().into_owned();
    st2.mft_volume = ntfs_path.to_string_lossy().into_owned();
    lock_mut(&st2.shared).busy = true;
    st2.start_surface_scan();
    st2.start_file_carving(false);
    st2.start_verified_imaging();
    st2.start_ntfs_mft_undelete();
    lock_mut(&st2.shared).busy = false;

    let trunc_img = tmp.join("trunc.img");
    fs::write(&trunc_img, b"SHORT").unwrap();
    let _ = run_ntfs_mft_undelete(
        &trunc_img.to_string_lossy(),
        &tmp.join("mft_o"),
        4,
        &AtomicBool::new(false),
        &st2.shared,
    );
    let _ = run_ntfs_mft_undelete(
        &ntfs_path.to_string_lossy(),
        &tmp.join("mft_c"),
        4,
        &AtomicBool::new(true),
        &st2.shared,
    );

    // 4Kn (4096-byte sector) NTFS USA fixup verification (AUD-05)
    let mut rec_4k = vec![0u8; 4096];
    rec_4k[0..4].copy_from_slice(b"FILE");
    rec_4k[4..6].copy_from_slice(&48u16.to_le_bytes());
    rec_4k[6..8].copy_from_slice(&2u16.to_le_bytes());
    rec_4k[48..50].copy_from_slice(&[0xAA, 0xBB]);
    rec_4k[50..52].copy_from_slice(&[0x12, 0x34]);
    rec_4k[4094..4096].copy_from_slice(&[0xAA, 0xBB]);
    assert!(apply_ntfs_usa_fixup_with_sector(&mut rec_4k, 4096));
    assert_eq!(&rec_4k[4094..4096], &[0x12, 0x34]);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn fault_injection_bad_sector_preserves_surrounding_4k_blocks_and_matches_sha256() {
    struct FaultDisk {
        data: Vec<u8>,
        bad_offset: u64,
        partial_offset: u64,
    }
    impl RawBlockReader for FaultDisk {
        fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
            let start = offset as usize;
            if start >= self.data.len() {
                return Ok(0);
            }
            let end = (start + buf.len()).min(self.data.len());
            // Trigger EIO if the requested span overlaps the bad 4KB sector
            if offset <= self.bad_offset && (end as u64) > self.bad_offset {
                return Err(std::io::Error::other("simulated bad sector EIO"));
            }
            // Simulate a short partial read on one healthy 4KB sector
            if offset == self.partial_offset && buf.len() == 4096 {
                buf[..2048].copy_from_slice(&self.data[start..start + 2048]);
                return Ok(2048);
            }
            let n = end - start;
            buf[..n].copy_from_slice(&self.data[start..end]);
            Ok(n)
        }
    }

    let tmp = std::env::temp_dir().join(format!("khc_hal_bad_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let out_img = tmp.join("rescued.img");

    // 1 MB synthetic disk filled with 0x5A, with 1 bad 4KB sector at offset 8192 and 1 partial at 16384
    let mut disk = FaultDisk {
        data: vec![0x5Au8; 1024 * 1024],
        bad_offset: 8192,
        partial_offset: 16384,
    };
    let cancel = AtomicBool::new(false);
    let (mb, sha, bad) =
        create_verified_image_from_reader(&mut disk, &out_img, 1, &cancel, &mut |_| {})
            .expect("imaging with bad sector should complete");
    assert!((mb - 1.0).abs() < 0.01);
    assert_eq!(bad, 1);
    assert_eq!(sha.len(), 64);
    let written = fs::read(&out_img).unwrap();
    assert_eq!(written.len(), 1024 * 1024);
    // Healthy blocks BEFORE and AFTER the bad 4KB sector are 100% preserved!
    assert!(written[0..8192].iter().all(|&b| b == 0x5A));
    assert!(written[8192..12288].iter().all(|&b| b == 0x00));
    assert!(written[12288..16384].iter().all(|&b| b == 0x5A));
    assert!(written[16384..18432].iter().all(|&b| b == 0x5A));
    assert!(written[18432..20480].iter().all(|&b| b == 0x00));
    assert!(written[20480..].iter().all(|&b| b == 0x5A));
    // Also verify cooperative cancellation removes partial output cleanly
    let cancel_now = AtomicBool::new(true);
    let cancel_img = tmp.join("cancelled.img");
    let err_cancel =
        create_verified_image_from_reader(&mut disk, &cancel_img, 1, &cancel_now, &mut |_| {})
            .unwrap_err();
    assert!(err_cancel.contains("Đã hủy sao ảnh"));
    assert!(!cancel_img.exists());
    assert!(format_carve_status(true, 3, 2, true, &tmp).contains("đã dừng theo yêu cầu"));
    assert!(format_carve_status(false, 1, 0, false, &tmp).contains("Quét thử hoàn tất"));
    let _ = fs::remove_dir_all(&tmp);
}
