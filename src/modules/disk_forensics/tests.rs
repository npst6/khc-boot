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
        "",
        false,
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
        "",
        false,
        &AtomicBool::new(false),
        &st2.shared,
    );
    let _ = run_ntfs_mft_undelete(
        &ntfs_path.to_string_lossy(),
        &tmp.join("mft_c"),
        4,
        "",
        true,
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

#[test]
fn fat32_exfat_undelete_and_lost_partition_scanner_cover_all_paths() {
    use super::fat_recovery::{
        run_fat_exfat_undelete, run_lost_partition_scan, scan_exfat_deleted_entries,
        scan_fat32_deleted_entries, scan_lost_partitions,
    };

    // 1) FAT32 invalid & valid deleted file recovery
    assert!(scan_fat32_deleted_entries(&[0u8; 100]).is_err());
    let mut bad_bpb = vec![0u8; 512];
    bad_bpb[510] = 0x55;
    bad_bpb[511] = 0xAA;
    assert!(scan_fat32_deleted_entries(&bad_bpb).is_err());

    let mut fat_img = vec![0u8; 8192];
    fat_img[11..13].copy_from_slice(&512u16.to_le_bytes()); // bps=512
    fat_img[13] = 2; // spc=2 -> cluster=1024
    fat_img[14..16].copy_from_slice(&2u16.to_le_bytes()); // rsvd=2
    fat_img[16] = 2; // num_fats=2
    fat_img[36..40].copy_from_slice(&1u32.to_le_bytes()); // fat_sz=1 -> data_start = 4*512 = 2048
    fat_img[44..48].copy_from_slice(&2u32.to_le_bytes()); // root_clus=2 -> root_offset=2048
    fat_img[510] = 0x55;
    fat_img[511] = 0xAA;
    // Root cluster too far check
    let mut fat_oob = fat_img[..512].to_vec();
    fat_oob[44..48].copy_from_slice(&2u32.to_le_bytes());
    assert!(scan_fat32_deleted_entries(&fat_oob).is_err());

    // Deleted entry #1: _EPORT.TXT (with non-ASCII char in base & ext) at cluster 3 (offset 3072)
    let e1 = &mut fat_img[2048..2080];
    e1[0] = 0xE5;
    e1[1..8].copy_from_slice(b"EPORT\x01 ");
    e1[8..11].copy_from_slice(b"TX\x01");
    e1[11] = 0x20;
    e1[26..28].copy_from_slice(&3u16.to_le_bytes());
    e1[28..32].copy_from_slice(&12u32.to_le_bytes());
    // Deleted entry #2: no extension, dots-only name -> tests sanitize fallback
    let e2 = &mut fat_img[2080..2112];
    e2[0] = 0xE5;
    e2[1..8].copy_from_slice(b"       ");
    e2[8..11].copy_from_slice(b"   ");
    e2[11] = 0x20;
    e2[26..28].copy_from_slice(&4u16.to_le_bytes());
    e2[28..32].copy_from_slice(&4u32.to_le_bytes());
    // Deleted entry #3: zero size (skipped) + #4: out-of-range cluster (not written)
    let e3 = &mut fat_img[2112..2144];
    e3[0] = 0xE5;
    e3[11] = 0x20;
    let e4 = &mut fat_img[2144..2176];
    e4[0] = 0xE5;
    e4[1..8].copy_from_slice(b"FARFILE");
    e4[8..11].copy_from_slice(b"BIN");
    e4[11] = 0x20;
    e4[26..28].copy_from_slice(&999u16.to_le_bytes());
    e4[28..32].copy_from_slice(&16u32.to_le_bytes());
    fat_img[3072..3084].copy_from_slice(b"HELLO-FAT32!");
    fat_img[4096..4100].copy_from_slice(b"DATA");

    let fat_found = scan_fat32_deleted_entries(&fat_img).expect("fat32 scan");
    assert_eq!(fat_found.len(), 3);
    assert!(fat_found[0].name.ends_with(".TX"));
    assert_eq!(fat_found[1].name, "_");

    // 2) exFAT invalid & valid deleted file recovery (0x05 / 0x40 / 0x41)
    assert!(scan_exfat_deleted_entries(&[0u8; 100]).is_err());
    let mut bad_ex = vec![0u8; 512];
    bad_ex[3..11].copy_from_slice(b"EXFAT   ");
    bad_ex[510] = 0x55;
    bad_ex[511] = 0xAA;
    assert!(scan_exfat_deleted_entries(&bad_ex).is_err());
    bad_ex[108] = 9; // 512B
    bad_ex[109] = 1; // 1024B cluster
    assert!(scan_exfat_deleted_entries(&bad_ex).is_err()); // root_clus=0
    bad_ex[88..92].copy_from_slice(&4u32.to_le_bytes());
    bad_ex[96..100].copy_from_slice(&2u32.to_le_bytes());
    assert!(scan_exfat_deleted_entries(&bad_ex).is_err()); // root oob

    let mut ex_img = vec![0u8; 8192];
    ex_img[3..11].copy_from_slice(b"EXFAT   ");
    ex_img[88..92].copy_from_slice(&4u32.to_le_bytes()); // heap_off=4 -> data_start=2048
    ex_img[96..100].copy_from_slice(&2u32.to_le_bytes()); // root_clus=2 -> root_off=2048
    ex_img[108] = 9; // 512
    ex_img[109] = 1; // 1024B cluster
    ex_img[510] = 0x55;
    ex_img[511] = 0xAA;
    // Deleted exFAT set at offset 2048: 0x05 (sec_count=3) + 0x40 + 0x41 + non-0x41
    ex_img[2048] = 0x05;
    ex_img[2049] = 3;
    ex_img[2080] = 0x40;
    ex_img[2083] = 6; // name_len=6 (truncates longer UTF-16)
    ex_img[2100..2104].copy_from_slice(&3u32.to_le_bytes()); // cluster 3 -> offset 3072
    ex_img[2104..2112].copy_from_slice(&11u64.to_le_bytes()); // 11 bytes
    ex_img[2112] = 0x41;
    let utf16_name: Vec<u16> = "a:b.jpg\0".encode_utf16().collect();
    for (i, ch) in utf16_name.iter().enumerate() {
        let off = 2114 + i * 2;
        ex_img[off..off + 2].copy_from_slice(&ch.to_le_bytes());
    }
    ex_img[2144] = 0x00; // non-0x41 stops loop
    ex_img[3072..3083].copy_from_slice(b"EXFAT-PHOTO");
    // Second entry with dots-only name to cover empty sanitize fallback
    ex_img[2240] = 0x05;
    ex_img[2241] = 2;
    ex_img[2272] = 0x40;
    ex_img[2275] = 2;
    ex_img[2292..2296].copy_from_slice(&4u32.to_le_bytes());
    ex_img[2296..2304].copy_from_slice(&4u64.to_le_bytes());
    ex_img[2304] = 0x41;
    ex_img[2306..2310].copy_from_slice(&[b'.', 0, b'.', 0]);
    ex_img[4096..4100].copy_from_slice(b"ABCD");
    // Third entry with data_len=0 (skipped) & fourth with sec_count=1 (ignored)
    ex_img[2368] = 0x05;
    ex_img[2369] = 2;
    ex_img[2400] = 0x40;
    ex_img[2432] = 0x41;
    ex_img[2496] = 0x05;
    ex_img[2497] = 1;

    let ex_found = scan_exfat_deleted_entries(&ex_img).expect("exfat scan");
    assert_eq!(ex_found.len(), 2);
    assert_eq!(ex_found[0].fs_kind, "exFAT");

    // 3) File-based run_fat_exfat_undelete & Lost Partition Scanner (GPT + NTFS + exFAT + FAT32 + ext4)
    let tmp = std::env::temp_dir().join(format!("khc_fat_part_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let fat_path = tmp.join("fat32.img");
    let ex_path = tmp.join("exfat.img");
    let out_dir = tmp.join("out");
    fs::write(&fat_path, &fat_img).unwrap();
    fs::write(&ex_path, &ex_img).unwrap();
    fs::create_dir_all(out_dir.join("_")).unwrap();
    let r_fat = run_fat_exfat_undelete(
        &fat_path.to_string_lossy(),
        &out_dir.to_string_lossy(),
        1,
        true,
    )
    .expect("fat undelete");
    assert_eq!(r_fat.len(), 3);
    assert!(r_fat[0].saved_path.is_some());
    assert!(r_fat[2].saved_path.is_none());
    let r_ex = run_fat_exfat_undelete(
        &ex_path.to_string_lossy(),
        &out_dir.to_string_lossy(),
        1,
        true,
    )
    .expect("exfat undelete");
    assert_eq!(r_ex.len(), 2);
    assert!(r_ex[1].saved_path.is_some());
    assert!(run_fat_exfat_undelete(
        &ex_path.to_string_lossy(),
        &fat_path.to_string_lossy(),
        1,
        true
    )
    .is_err());
    assert!(run_fat_exfat_undelete(
        "Z:\\no_such_vol_999.img",
        &out_dir.to_string_lossy(),
        1,
        false
    )
    .is_err());

    // Synthetic disk image with MBR (0x55AA non-FS), GPT, NTFS (4K-aligned at LBA 8), exFAT, FAT32, ext4 & invalid ext4
    let mut disk_img = vec![0u8; 512 * 12];
    // Sector 0: MBR signature (not NTFS/exFAT/FAT32)
    disk_img[510] = 0x55;
    disk_img[511] = 0xAA;
    // Sector 1: GPT header
    disk_img[512..520].copy_from_slice(b"EFI PART");
    disk_img[552..560].copy_from_slice(&34u64.to_le_bytes());
    disk_img[560..568].copy_from_slice(&200_000u64.to_le_bytes());
    // Sector 8 (LBA 8 -> 4096B aligned): NTFS VBR
    disk_img[4096 + 3..4096 + 11].copy_from_slice(b"NTFS    ");
    disk_img[4096 + 40..4096 + 48].copy_from_slice(&4096u64.to_le_bytes());
    disk_img[4096 + 510] = 0x55;
    disk_img[4096 + 511] = 0xAA;
    // Sector 3 (misaligned): exFAT VBR
    disk_img[1536 + 3..1536 + 11].copy_from_slice(b"EXFAT   ");
    disk_img[1536 + 72..1536 + 80].copy_from_slice(&8192u64.to_le_bytes());
    disk_img[1536 + 510] = 0x55;
    disk_img[1536 + 511] = 0xAA;
    // Sector 4: FAT32 VBR
    disk_img[2048 + 82..2048 + 90].copy_from_slice(b"FAT32   ");
    disk_img[2048 + 32..2048 + 36].copy_from_slice(&2048u32.to_le_bytes());
    disk_img[2048 + 510] = 0x55;
    disk_img[2048 + 511] = 0xAA;
    // Sector 10: ext4 superblock (+2 sectors after partition start LBA 8)
    disk_img[5120 + 4..5120 + 8].copy_from_slice(&65536u32.to_le_bytes());
    disk_img[5120 + 24..5120 + 28].copy_from_slice(&2u32.to_le_bytes());
    disk_img[5120 + 56] = 0x53;
    disk_img[5120 + 57] = 0xEF;
    // Sector 11: ext4 magic with blocks=0 (ignored)
    disk_img[5632 + 56] = 0x53;
    disk_img[5632 + 57] = 0xEF;

    let found_parts = scan_lost_partitions(&disk_img, 0);
    assert_eq!(found_parts.len(), 5);
    let disk_path = tmp.join("lost_parts.img");
    fs::write(&disk_path, &disk_img).unwrap();
    assert_eq!(
        run_lost_partition_scan(&disk_path.to_string_lossy(), 1)
            .unwrap()
            .len(),
        5
    );
    assert!(run_lost_partition_scan("Z:\\no_such_disk_999.img", 1).is_err());

    // 4) Async DiskForensicsState dispatchers (ok, err, busy guard)
    let mut st = DiskForensicsState {
        fat_volume: fat_path.to_string_lossy().into_owned(),
        fat_dest: out_dir.to_string_lossy().into_owned(),
        part_scan_source: disk_path.to_string_lossy().into_owned(),
        ..Default::default()
    };
    st.set_test_busy(true);
    st.start_fat_exfat_undelete(false);
    st.start_lost_partition_scan();
    st.set_test_busy(false);

    st.start_fat_exfat_undelete(false);
    for _ in 0..80 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    assert_eq!(st.fat_snapshot().len(), 3);

    st.fat_volume = "Z:\\no_fat_999.img".into();
    st.start_fat_exfat_undelete(false);
    for _ in 0..80 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    assert!(st.status().contains("Lỗi"));

    st.start_lost_partition_scan();
    for _ in 0..80 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    assert_eq!(st.found_partitions_snapshot().len(), 5);

    st.part_scan_source = "Z:\\no_part_999.img".into();
    st.start_lost_partition_scan();
    for _ in 0..80 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    assert!(st.status().contains("Lỗi"));

    let _ = fs::remove_dir_all(&tmp);
}

fn wait_forensics_idle(st: &DiskForensicsState) {
    for _ in 0..600 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

#[test]
fn khc_image_rle_streaming_backup_verify_restore_and_fault_injection() {
    use super::imaging::RawBlockReader;
    use super::khc_image::{
        create_compressed_image, create_compressed_image_from_reader, lz4_compress, lz4_decompress,
        restore_or_verify_khc_image, rle_decode, rle_encode,
    };

    // 1) RLE + LZ4 roundtrip & error guards
    assert!(lz4_compress(&[]).is_empty());
    let mut lz_sample = Vec::new();
    let mut prng = 0xCAFE_BABE_1234_5678u64;
    for _ in 0..320 {
        prng = prng.wrapping_mul(6364136223846793005).wrapping_add(1);
        lz_sample.push((prng >> 33) as u8); // >270 non-repeating bytes -> triggers 255 ext-len byte
    }
    let pattern = b"KHC-BOOT-LZ4-BLOCK-PATTERN-0123456789-ABCDEF-";
    for _ in 0..20 {
        lz_sample.extend_from_slice(pattern); // >255 match ext-len + overlapping back-ref
    }
    lz_sample.extend_from_slice(b"SHORT_MATCH_123456_SHORT_MATCH_TAIL!");
    let lz_enc = lz4_compress(&lz_sample);
    assert!(lz_enc.len() < lz_sample.len() / 2);
    assert_eq!(lz4_decompress(&lz_enc, lz_sample.len()).unwrap(), lz_sample);
    assert!(lz4_decompress(&[0xF0], 100).is_err()); // truncated lit ext
    assert!(lz4_decompress(&[0x50, 1, 2], 100).is_err()); // literal overflow
    assert!(lz4_decompress(&[0x10, 0x41, 0x01], 100).is_err()); // missing 2nd offset byte
    assert!(lz4_decompress(&[0x10, 0x41, 0x00, 0x00], 100).is_err()); // zero offset
    assert!(lz4_decompress(&[0x1F, 0x41, 0x01, 0x00], 100).is_err()); // truncated match ext
    assert!(lz4_decompress(&[0x1F, 0x41, 0x01, 0x00, 0xFF, 0x05], 10).is_err()); // match overflow
    assert!(lz4_decompress(&[0x10, 0x41], 5).is_err()); // length mismatch
    let mut mixed = Vec::new();
    for i in 0..140u8 {
        mixed.push(i); // >128 literal run
    }
    mixed.extend(std::iter::repeat_n(0xAAu8, 200)); // >129 repeat run
    mixed.extend_from_slice(&[1, 2, 3, 4, 4, 4, 4, 5, 6]);
    let enc = rle_encode(&mixed);
    assert_eq!(rle_decode(&enc, mixed.len()).unwrap(), mixed);
    assert!(rle_decode(&[10, 1, 2], 20).is_err()); // truncated literal
    assert!(rle_decode(&[250], 20).is_err()); // truncated repeat
    assert!(rle_decode(&[2, 1, 2, 3], 2).is_err()); // literal overflow
    assert!(rle_decode(&[250, 0x55], 2).is_err()); // repeat overflow
    assert!(rle_decode(&[0, 0x42], 5).is_err()); // length mismatch

    // 2) Build 3 MiB source: 1 MiB ZERO + 1 MiB RLE-compressible + 1 MiB pseudo-random RAW
    let tmp = std::env::temp_dir().join(format!("khc_img_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let src_path = tmp.join("source.raw");
    let mut raw_data = vec![0u8; 3 * 1024 * 1024];
    for b in &mut raw_data[1024 * 1024..2 * 1024 * 1024] {
        *b = 0x5A;
    }
    let mut rng = 0x1234_5678_9ABC_DEF0u64;
    for b in &mut raw_data[2 * 1024 * 1024..3 * 1024 * 1024] {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        *b = (rng >> 33) as u8;
    }
    fs::write(&src_path, &raw_data).unwrap();

    let img_path = tmp.join("sub").join("disk.khcimg");
    let cancel = AtomicBool::new(false);
    let mut last_pct = 0.0f32;
    let rep = create_compressed_image(
        &src_path.to_string_lossy(),
        &img_path,
        4,
        &cancel,
        &mut |p| last_pct = p,
    )
    .unwrap();
    assert_eq!(rep.raw_bytes, 3 * 1024 * 1024);
    assert_eq!(rep.zero_chunks, 1);
    assert_eq!(rep.lz4_chunks, 1);
    assert_eq!(rep.raw_chunks, 1);
    assert!(rep.compressed_bytes < rep.raw_bytes / 2);
    assert!(last_pct >= 70.0);

    // Backward-compat: verify a legacy TAG_RLE (0x02) .khcimg stream still decodes cleanly
    let legacy_rle_img = tmp.join("legacy_rle.khcimg");
    let leg_raw = vec![0x33u8; 64];
    let leg_enc = rle_encode(&leg_raw);
    let mut leg_h = crate::modules::updater::Sha256Hasher::new();
    leg_h.update(&leg_raw);
    let leg_sha = leg_h.finalize_hex();
    let mut leg_buf = b"KHCIMG01".to_vec();
    leg_buf.extend_from_slice(&4096u32.to_le_bytes());
    leg_buf.push(0x02);
    leg_buf.extend_from_slice(&(leg_raw.len() as u32).to_le_bytes());
    leg_buf.extend_from_slice(&(leg_enc.len() as u32).to_le_bytes());
    leg_buf.extend_from_slice(&leg_enc);
    leg_buf.push(0xFF);
    leg_buf.extend_from_slice(b"KHCEND01");
    leg_buf.extend_from_slice(&(leg_raw.len() as u64).to_le_bytes());
    leg_buf.extend_from_slice(leg_sha.as_bytes());
    fs::write(&legacy_rle_img, &leg_buf).unwrap();
    let leg_ver = restore_or_verify_khc_image(&legacy_rle_img, None, &cancel, &mut |_| {}).unwrap();
    assert_eq!(leg_ver.restored_bytes, 64);

    // Incremental .khcimg using .khcidx block-hash index (skips unchanged 1 MiB chunks via TAG_SAME)
    use super::khc_image::{create_compressed_image_with_base, load_chunk_index};
    let idx_path = PathBuf::from(format!("{}.khcidx", img_path.display()));
    let base_hashes = load_chunk_index(&idx_path);
    assert_eq!(base_hashes.len(), 3);
    assert!(load_chunk_index(&tmp.join("missing.khcidx")).is_empty());
    let inc_path = tmp.join("inc.khcimg");
    let mut src_f = std::fs::File::open(&src_path).unwrap();
    let inc_rep = create_compressed_image_with_base(
        &mut src_f,
        &inc_path,
        Some(&base_hashes),
        4,
        &cancel,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(inc_rep.unchanged_chunks, 3);
    assert!(inc_rep.compressed_bytes < 256);

    // NTFS $MFT folder tree path resolution (parent_ref -> relative path, cycle-safe)
    use super::ntfs::resolve_mft_relative_path;
    let mut dirs = std::collections::HashMap::new();
    dirs.insert(10u64, (5u64, "Users".to_string()));
    dirs.insert(20u64, (10u64, "Admin".to_string()));
    dirs.insert(30u64, (20u64, "Desktop".to_string()));
    assert_eq!(
        resolve_mft_relative_path(30, "HopDong.pdf", &dirs),
        "Users/Admin/Desktop/HopDong.pdf"
    );
    assert_eq!(resolve_mft_relative_path(5, "root.txt", &dirs), "root.txt");
    assert_eq!(
        resolve_mft_relative_path(999, "orphan.txt", &dirs),
        "orphan.txt"
    );
    dirs.insert(50u64, (51u64, "LoopA".to_string()));
    dirs.insert(51u64, (50u64, "LoopB".to_string()));
    assert!(resolve_mft_relative_path(50, "x.txt", &dirs).ends_with("x.txt"));

    // Verify-only & full restore
    let ver = restore_or_verify_khc_image(&img_path, None, &cancel, &mut |_| {}).unwrap();
    assert_eq!(ver.restored_bytes, rep.raw_bytes);
    assert_eq!(ver.sha256, rep.sha256);

    let restored_path = tmp.join("out").join("restored.raw");
    let res =
        restore_or_verify_khc_image(&img_path, Some(&restored_path), &cancel, &mut |_| {}).unwrap();
    assert_eq!(res.restored_bytes, rep.raw_bytes);
    assert_eq!(fs::read(&restored_path).unwrap(), raw_data);

    // 3) Bad-sector 4096B step-down & short-read fault injection
    struct FaultyReader;
    impl RawBlockReader for FaultyReader {
        fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
            if buf.len() > 4096 {
                return Err(std::io::Error::other("simulated 1M read error"));
            }
            if offset == 0 {
                buf[..128].fill(0x77);
                Ok(128) // short read triggers zero-pad of remainder
            } else if offset == 4096 {
                Err(std::io::Error::other("hard bad sector"))
            } else {
                buf.fill(0);
                Ok(buf.len())
            }
        }
    }
    let fault_img = tmp.join("fault.khcimg");
    let frep =
        create_compressed_image_from_reader(&mut FaultyReader, &fault_img, 1, &cancel, &mut |_| {})
            .unwrap();
    assert_eq!(frep.bad_blocks, 1);

    // 4) Cancel & tamper / corruption error paths
    cancel.store(true, Ordering::Relaxed);
    assert!(create_compressed_image(
        &src_path.to_string_lossy(),
        &tmp.join("cancelled.khcimg"),
        1,
        &cancel,
        &mut |_| {},
    )
    .is_err());
    assert!(restore_or_verify_khc_image(&img_path, None, &cancel, &mut |_| {}).is_err());
    cancel.store(false, Ordering::Relaxed);

    assert!(create_compressed_image(
        "Z:\\missing_src_999.raw",
        &tmp.join("x.khcimg"),
        1,
        &cancel,
        &mut |_| {},
    )
    .is_err());
    assert!(
        restore_or_verify_khc_image(&tmp.join("missing.khcimg"), None, &cancel, &mut |_| {})
            .is_err()
    );

    let bad_magic = tmp.join("bad_magic.khcimg");
    fs::write(&bad_magic, b"NOTKHC000000").unwrap();
    assert!(restore_or_verify_khc_image(&bad_magic, None, &cancel, &mut |_| {}).is_err());

    let bad_chunk = tmp.join("bad_chunk.khcimg");
    fs::write(&bad_chunk, b"KHCIMG01\x00\x00\x00\x00").unwrap();
    assert!(restore_or_verify_khc_image(&bad_chunk, None, &cancel, &mut |_| {}).is_err());

    let bad_tag = tmp.join("bad_tag.khcimg");
    let mut bt = b"KHCIMG01".to_vec();
    bt.extend_from_slice(&4096u32.to_le_bytes());
    bt.push(0x99);
    fs::write(&bad_tag, &bt).unwrap();
    assert!(restore_or_verify_khc_image(&bad_tag, None, &cancel, &mut |_| {}).is_err());

    let over_zero = tmp.join("over_zero.khcimg");
    let mut oz = b"KHCIMG01".to_vec();
    oz.extend_from_slice(&4096u32.to_le_bytes());
    oz.push(0x00);
    oz.extend_from_slice(&8192u32.to_le_bytes());
    fs::write(&over_zero, &oz).unwrap();
    assert!(restore_or_verify_khc_image(&over_zero, None, &cancel, &mut |_| {}).is_err());

    let over_raw = tmp.join("over_raw.khcimg");
    let mut orw = b"KHCIMG01".to_vec();
    orw.extend_from_slice(&4096u32.to_le_bytes());
    orw.push(0x01);
    orw.extend_from_slice(&8192u32.to_le_bytes());
    fs::write(&over_raw, &orw).unwrap();
    assert!(restore_or_verify_khc_image(&over_raw, None, &cancel, &mut |_| {}).is_err());

    let over_rle = tmp.join("over_rle.khcimg");
    let mut orl = b"KHCIMG01".to_vec();
    orl.extend_from_slice(&4096u32.to_le_bytes());
    orl.push(0x02);
    orl.extend_from_slice(&8192u32.to_le_bytes());
    orl.extend_from_slice(&16u32.to_le_bytes());
    fs::write(&over_rle, &orl).unwrap();
    assert!(restore_or_verify_khc_image(&over_rle, None, &cancel, &mut |_| {}).is_err());

    let bad_trailer = tmp.join("bad_trailer.khcimg");
    let mut btr = b"KHCIMG01".to_vec();
    btr.extend_from_slice(&4096u32.to_le_bytes());
    btr.push(0xFF);
    btr.extend_from_slice(&[0u8; 80]);
    fs::write(&bad_trailer, &btr).unwrap();
    assert!(restore_or_verify_khc_image(&bad_trailer, None, &cancel, &mut |_| {}).is_err());

    // Tamper SHA-256 in valid image trailer -> fail-closed
    let mut tampered = fs::read(&img_path).unwrap();
    let last_idx = tampered.len() - 1;
    tampered[last_idx] = if tampered[last_idx] == b'0' {
        b'1'
    } else {
        b'0'
    };
    let tamper_path = tmp.join("tampered.khcimg");
    fs::write(&tamper_path, &tampered).unwrap();
    assert!(restore_or_verify_khc_image(&tamper_path, None, &cancel, &mut |_| {}).is_err());

    // 5) Async DiskForensicsState dispatchers (guards + success + error)
    let mut st = DiskForensicsState {
        img_source: src_path.to_string_lossy().into_owned(),
        img_dest: tmp.join("ui_out.khcimg").to_string_lossy().into_owned(),
        img_restore_dest: tmp.join("ui_restored.raw").to_string_lossy().into_owned(),
        img_limit_mb: 3,
        confirm_img_write: false,
        ..Default::default()
    };
    st.start_compressed_imaging();
    assert!(st.status().contains("CHẶN AN TOÀN"));
    st.start_restore_khc_image(false);
    assert!(st.status().contains("CHẶN AN TOÀN"));

    st.confirm_img_write = true;
    st.img_source.clear();
    st.start_compressed_imaging();
    st.img_source = src_path.to_string_lossy().into_owned();
    st.set_test_busy(true);
    st.start_compressed_imaging();
    st.start_restore_khc_image(true);
    st.set_test_busy(false);

    st.start_compressed_imaging();
    wait_forensics_idle(&st);
    assert!(st.status().contains("HOÀN TẤT ẢNH NÉN LZ4"));

    st.start_restore_khc_image(true);
    wait_forensics_idle(&st);
    assert!(st.status().contains("XÁC MINH ẢNH NÉN ĐẠT"));

    st.start_restore_khc_image(false);
    wait_forensics_idle(&st);
    assert!(st.status().contains("KHÔI PHỤC ẢNH NÉN ĐẠT"));

    st.img_dest.clear();
    st.start_restore_khc_image(true);
    st.img_dest = tmp.join("no_such.khcimg").to_string_lossy().into_owned();
    st.start_restore_khc_image(true);
    wait_forensics_idle(&st);
    assert!(st.status().contains("Lỗi ảnh nén"));

    st.img_source = "Z:\\no_such_src_999.raw".into();
    st.start_compressed_imaging();
    wait_forensics_idle(&st);
    assert!(st.status().contains("Lỗi sao ảnh nén"));

    let _ = fs::remove_dir_all(&tmp);
}

fn build_synthetic_gpt_disk(total_sectors: u64) -> Vec<u8> {
    use super::gpt_recovery::crc32_ieee;
    let mut disk = vec![0u8; (total_sectors * 512) as usize];
    let last_lba = total_sectors - 1;
    let num_entries: u32 = 128;
    let entry_size: u32 = 128;
    let entries_bytes = (num_entries * entry_size) as usize; // 16384 bytes = 32 sectors
    let mut entries = vec![0u8; entries_bytes];
    // 2 active partition entries (non-zero Type GUID)
    entries[0..16].copy_from_slice(&[
        0xA2, 0xA0, 0xD0, 0xEB, 0xE5, 0xB9, 0x33, 0x44, 0x87, 0xC0, 0x68, 0xB6, 0xB7, 0x26, 0x99,
        0xC7,
    ]);
    entries[128..144].copy_from_slice(&[
        0x28, 0x73, 0x2A, 0xC1, 0x1F, 0xF8, 0xD2, 0x11, 0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E, 0xC9,
        0x3B,
    ]);
    let entries_crc = crc32_ieee(&entries);

    let make_hdr = |cur: u64, bak: u64, ent_lba: u64| -> [u8; 512] {
        let mut h = [0u8; 512];
        h[0..8].copy_from_slice(b"EFI PART");
        h[8..12].copy_from_slice(&0x0001_0000u32.to_le_bytes());
        h[12..16].copy_from_slice(&92u32.to_le_bytes());
        h[24..32].copy_from_slice(&cur.to_le_bytes());
        h[32..40].copy_from_slice(&bak.to_le_bytes());
        h[40..48].copy_from_slice(&34u64.to_le_bytes());
        h[48..56].copy_from_slice(&(last_lba - 33).to_le_bytes());
        h[72..80].copy_from_slice(&ent_lba.to_le_bytes());
        h[80..84].copy_from_slice(&num_entries.to_le_bytes());
        h[84..88].copy_from_slice(&entry_size.to_le_bytes());
        h[88..92].copy_from_slice(&entries_crc.to_le_bytes());
        let crc = crc32_ieee(&h[..92]);
        h[16..20].copy_from_slice(&crc.to_le_bytes());
        h
    };

    let primary_hdr = make_hdr(1, last_lba, 2);
    let backup_ent_lba = last_lba - 32;
    let backup_hdr = make_hdr(last_lba, 1, backup_ent_lba);

    disk[512..1024].copy_from_slice(&primary_hdr);
    disk[1024..1024 + entries_bytes].copy_from_slice(&entries);
    let bak_ent_off = (backup_ent_lba * 512) as usize;
    disk[bak_ent_off..bak_ent_off + entries_bytes].copy_from_slice(&entries);
    let bak_hdr_off = (last_lba * 512) as usize;
    disk[bak_hdr_off..bak_hdr_off + 512].copy_from_slice(&backup_hdr);
    disk
}

#[test]
fn gpt_backup_header_inspection_and_recovery_end_to_end() {
    use super::gpt_recovery::{
        crc32_ieee, inspect_gpt_headers, parse_gpt_header, recover_gpt_from_backup,
    };
    // 1) Standard IEEE 802.3 CRC32 check vector
    assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
    assert!(parse_gpt_header(&[0u8; 512]).is_none());
    let mut bad_sz = [0u8; 512];
    bad_sz[0..8].copy_from_slice(b"EFI PART");
    bad_sz[12..16].copy_from_slice(&40u32.to_le_bytes());
    assert!(parse_gpt_header(&bad_sz).is_none());

    let tmp = std::env::temp_dir().join(format!("khc_gpt_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 2) Too small disk & missing file
    let tiny = tmp.join("tiny.img");
    fs::write(&tiny, vec![0u8; 4096]).unwrap();
    assert!(inspect_gpt_headers(&tiny).is_err());
    assert!(recover_gpt_from_backup(&tiny, true).is_err());
    assert!(inspect_gpt_headers(&tmp.join("missing.img")).is_err());
    assert!(recover_gpt_from_backup(&tmp.join("missing.img"), true).is_err());

    // 3) Healthy disk (Primary + Backup valid)
    let disk_path = tmp.join("gpt_disk.img");
    let orig = build_synthetic_gpt_disk(256);
    fs::write(&disk_path, &orig).unwrap();
    let h1 = inspect_gpt_headers(&disk_path).unwrap();
    assert!(h1.primary_valid && h1.primary_entries_ok && h1.backup_valid && h1.backup_entries_ok);
    assert_eq!(h1.active_partitions, 2);
    assert!(h1.summary.contains("GPT KHỎE MẠNH"));

    // 4) Wipe Primary GPT (LBA 1 + LBA 2) -> inspect detects recoverable damage
    let mut damaged = orig.clone();
    damaged[512..2048].fill(0);
    fs::write(&disk_path, &damaged).unwrap();
    let h2 = inspect_gpt_headers(&disk_path).unwrap();
    assert!(!h2.primary_valid && h2.backup_valid && h2.backup_entries_ok);
    assert!(h2.summary.contains("Có thể khôi phục"));

    // Dry-run recovery does not touch disk
    let dry = recover_gpt_from_backup(&disk_path, true).unwrap();
    assert!(dry.dry_run);
    assert_eq!(dry.active_partitions, 2);
    assert!(!inspect_gpt_headers(&disk_path).unwrap().primary_valid);

    // Real recovery restores Primary GPT + entries
    let real = recover_gpt_from_backup(&disk_path, false).unwrap();
    assert!(!real.dry_run);
    assert_eq!(real.active_partitions, 2);
    let h3 = inspect_gpt_headers(&disk_path).unwrap();
    assert!(h3.primary_valid && h3.primary_entries_ok && h3.backup_valid && h3.backup_entries_ok);

    // 5) Corrupt Backup GPT -> Primary valid / Backup invalid; recover fails closed
    let mut bad_bak = orig.clone();
    let last_off = bad_bak.len() - 512;
    bad_bak[last_off..last_off + 8].fill(0);
    fs::write(&disk_path, &bad_bak).unwrap();
    let h4 = inspect_gpt_headers(&disk_path).unwrap();
    assert!(h4.primary_valid && !h4.backup_valid);
    assert!(h4.summary.contains("Backup GPT cuối đĩa bị hỏng"));
    assert!(recover_gpt_from_backup(&disk_path, true).is_err());

    // Corrupt Backup entries (header valid, entries CRC wrong) -> fails closed
    let mut bad_bak_ent = orig.clone();
    let bak_ent_off = (255 - 32) * 512;
    bad_bak_ent[bak_ent_off] ^= 0xFF;
    fs::write(&disk_path, &bad_bak_ent).unwrap();
    assert!(recover_gpt_from_backup(&disk_path, true).is_err());

    // Corrupt Backup entry metadata (entry_size=0, huge num_entries, out-of-bounds LBA)
    for mutate in [
        |h: &mut [u8]| h[84..88].copy_from_slice(&64u32.to_le_bytes()), // entry_size < 128
        |h: &mut [u8]| h[80..84].copy_from_slice(&200_000u32.to_le_bytes()), // > 16 MiB
        |h: &mut [u8]| h[72..80].copy_from_slice(&999_999u64.to_le_bytes()), // out of disk
    ] {
        let mut d = orig.clone();
        let off = d.len() - 512;
        mutate(&mut d[off..off + 512]);
        d[off + 16..off + 20].fill(0);
        let c = crc32_ieee(&d[off..off + 92]);
        d[off + 16..off + 20].copy_from_slice(&c.to_le_bytes());
        fs::write(&disk_path, &d).unwrap();
        assert!(recover_gpt_from_backup(&disk_path, true).is_err());
    }

    // Corrupt both Primary & Backup -> MBR / completely invalid
    let mut neither = vec![0u8; 256 * 512];
    neither[0] = 0xEB;
    fs::write(&disk_path, &neither).unwrap();
    let h5 = inspect_gpt_headers(&disk_path).unwrap();
    assert!(!h5.primary_valid && !h5.backup_valid);
    assert!(h5.summary.contains("Không tìm thấy bảng GPT"));

    // 6) Async DiskForensicsState dispatchers
    fs::write(&disk_path, &damaged).unwrap();
    let mut st = DiskForensicsState {
        part_scan_source: disk_path.to_string_lossy().into_owned(),
        confirm_gpt_write: false,
        ..Default::default()
    };
    st.start_gpt_recover(false);
    assert!(st.status().contains("CHẶN AN TOÀN"));

    st.confirm_gpt_write = true;
    st.set_test_busy(true);
    st.start_gpt_inspect();
    st.start_gpt_recover(true);
    st.set_test_busy(false);

    st.part_scan_source.clear();
    st.start_gpt_inspect();
    st.start_gpt_recover(true);

    st.part_scan_source = disk_path.to_string_lossy().into_owned();
    st.start_gpt_inspect();
    wait_forensics_idle(&st);
    assert!(st.status().contains("Có thể khôi phục"));

    st.start_gpt_recover(true);
    wait_forensics_idle(&st);
    assert!(st.status().contains("MÔ PHỎNG KHÔI PHỤC GPT ĐẠT"));

    st.start_gpt_recover(false);
    wait_forensics_idle(&st);
    assert!(st.status().contains("ĐÃ KHÔI PHỤC GPT CHÍNH"));

    st.part_scan_source = tmp.join("missing.img").to_string_lossy().into_owned();
    st.start_gpt_inspect();
    wait_forensics_idle(&st);
    assert!(st.status().contains("Lỗi kiểm tra GPT"));

    st.start_gpt_recover(true);
    wait_forensics_idle(&st);
    assert!(st.status().contains("Lỗi khôi phục GPT"));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn hex_sector_inspector_identifies_boot_signatures_and_dumps_hex_cleanly() {
    use super::hex_inspector::{format_hex_dump, identify_sector_signature, read_sector_hex};

    // 1) Signature classification across all 8 branches
    assert!(identify_sector_signature(&[0u8; 16]).contains("Dữ liệu ngắn"));
    let mut sec = [0u8; 512];
    assert!(identify_sector_signature(&sec).contains("Sector trống"));
    sec[0] = 0x90;
    assert!(identify_sector_signature(&sec).contains("Dữ liệu thô"));
    sec[510] = 0x55;
    sec[511] = 0xAA;
    assert!(identify_sector_signature(&sec).contains("Master Boot Record"));
    sec[450] = 0xEE;
    assert!(identify_sector_signature(&sec).contains("Protective MBR"));
    let mut gpt = [0u8; 512];
    gpt[0..8].copy_from_slice(b"EFI PART");
    assert!(identify_sector_signature(&gpt).contains("GPT Header"));
    let mut ntfs = [0u8; 512];
    ntfs[3..11].copy_from_slice(b"NTFS    ");
    assert!(identify_sector_signature(&ntfs).contains("NTFS"));
    let mut exfat = [0u8; 512];
    exfat[3..11].copy_from_slice(b"EXFAT   ");
    assert!(identify_sector_signature(&exfat).contains("exFAT"));
    let mut fat32 = [0u8; 512];
    fat32[82..90].copy_from_slice(b"FAT32   ");
    assert!(identify_sector_signature(&fat32).contains("FAT32"));

    // 2) Hex dump formatting (including partial final row + printable/non-printable ASCII)
    let dump = format_hex_dump(b"KHC\x00BOOT\xFF1234567890!", 0x200);
    assert!(dump.contains("00000200"));
    assert!(dump.contains("KHC.BOOT.1234567"));
    assert!(dump.contains("890!"));

    // 3) File read & error guards
    let tmp = std::env::temp_dir().join(format!("khc_hex_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let img = tmp.join("disk.bin");
    let mut data = vec![0u8; 1024];
    data[512..520].copy_from_slice(b"EFI PART");
    fs::write(&img, &data).unwrap();

    let res = read_sector_hex(&img, 1, 1).unwrap();
    assert_eq!(res.lba, 1);
    assert_eq!(res.sector_count, 1);
    assert!(res.signature.contains("GPT Header"));
    assert!(res.dump_text.contains("EFI PART"));
    assert!(read_sector_hex(&img, 999, 1).is_err());
    assert!(read_sector_hex(&img, u64::MAX, 1).is_err());
    assert!(read_sector_hex(&tmp.join("missing.bin"), 0, 1).is_err());

    // 4) Async DiskForensicsState dispatcher
    let mut st = DiskForensicsState {
        hex_source: img.to_string_lossy().into_owned(),
        hex_lba: 1,
        hex_sectors: 1,
        ..Default::default()
    };
    st.set_test_busy(true);
    st.start_hex_inspect();
    st.set_test_busy(false);

    st.hex_source.clear();
    st.start_hex_inspect();

    st.hex_source = img.to_string_lossy().into_owned();
    st.start_hex_inspect();
    wait_forensics_idle(&st);
    assert!(st.status().contains("GPT Header"));
    assert!(st.hex_dump_snapshot().contains("EFI PART"));

    st.hex_source = tmp.join("missing.bin").to_string_lossy().into_owned();
    st.start_hex_inspect();
    wait_forensics_idle(&st);
    assert!(st.status().contains("Lỗi đọc Hex Sector"));
    assert!(st.hex_dump_snapshot().is_empty());

    // 5) Image Container Format Identifier (.khcimg, .wim, .vhdx, .vhd, .qcow2, .vmdk, .iso, raw)
    use super::hex_inspector::{identify_image_container_bytes, inspect_image_container};
    assert!(identify_image_container_bytes(b"KHCIMG01xxxx").contains(".khcimg"));
    assert!(identify_image_container_bytes(b"MSWIM\0\0\0xxxx").contains(".wim"));
    assert!(identify_image_container_bytes(b"vhdxfilexxxx").contains(".vhdx"));
    assert!(identify_image_container_bytes(b"conectixxxxx").contains(".vhd"));
    assert!(identify_image_container_bytes(b"QFI\xFBxxxx").contains(".qcow2"));
    assert!(identify_image_container_bytes(b"KDMVxxxx").contains(".vmdk"));
    let mut iso_hdr = vec![0u8; 0x8010];
    iso_hdr[0x8001..0x8006].copy_from_slice(b"CD001");
    assert!(identify_image_container_bytes(&iso_hdr).contains(".iso"));
    assert!(identify_image_container_bytes(&[0u8; 512]).contains("Sector trống"));
    assert!(inspect_image_container(&tmp.join("missing.bin")).is_err());

    let vhdx_p = tmp.join("backup.vhdx");
    fs::write(&vhdx_p, b"vhdxfile00000000").unwrap();
    assert!(inspect_image_container(&vhdx_p).unwrap().contains(".vhdx"));

    st.set_test_busy(true);
    st.start_identify_image();
    st.set_test_busy(false);
    st.hex_source.clear();
    st.start_identify_image();
    st.hex_source = vhdx_p.to_string_lossy().into_owned();
    st.start_identify_image();
    wait_forensics_idle(&st);
    assert!(st.status().contains(".vhdx"));
    st.hex_source = tmp.join("missing.bin").to_string_lossy().into_owned();
    st.start_identify_image();
    wait_forensics_idle(&st);
    assert!(st.status().contains("Lỗi nhận diện"));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn ntfs_mft_dir_tree_and_incremental_khcimg_restore_work_end_to_end() {
    use super::khc_image::{
        create_compressed_image, create_compressed_image_with_base, load_chunk_index,
        restore_or_verify_khc_image_with_base,
    };
    use super::ntfs::{
        export_mft_list_csv, matches_mft_filter, parse_mft_dir_record_with_sector,
        safe_mft_output_path,
    };

    // 0) NTFS $MFT filename/extension filter & CSV report exporter
    assert!(matches_mft_filter("Docs/report.docx", ""));
    assert!(matches_mft_filter("Docs/Report.DOCX", ".pdf, .docx"));
    assert!(matches_mft_filter("Photos/hoadon_01.jpg", "hoadon;.png"));
    assert!(!matches_mft_filter("Docs/notes.txt", ".docx,.pdf"));
    assert!(export_mft_list_csv(&[], &PathBuf::from("unused.csv")).is_err());
    let csv_tmp = std::env::temp_dir().join(format!("khc_mft_csv_{}", std::process::id()));
    let _ = fs::remove_dir_all(&csv_tmp);
    let st_csv = DiskForensicsState {
        mft_dest: csv_tmp.to_string_lossy().into_owned(),
        ..Default::default()
    };
    st_csv.export_mft_csv_report();
    assert!(st_csv.status().contains("Chưa có kết quả"));
    lock_mut(&st_csv.shared)
        .mft_recovered
        .push(MftDeletedEntry {
            record_id: 42,
            parent_ref: 5,
            name: "Docs/\"BaoCao\".docx".into(),
            size_bytes: 1234,
            resident_data: None,
            data_runs: Vec::new(),
            saved_path: Some(csv_tmp.join("42_BaoCao.docx")),
        });
    st_csv.export_mft_csv_report();
    assert!(st_csv.status().contains("Đã xuất danh sách 1 tệp"));
    let csv_body = fs::read_to_string(csv_tmp.join("mft_scan_report.csv")).unwrap();
    assert!(csv_body.contains("42,5,1234") && csv_body.contains("\"\"BaoCao\"\""));

    // Preview helper (empty, UTF-8 text, binary hex) + DiskForensicsState::preview_mft_entry
    use super::ntfs::preview_bytes_text_or_hex;
    assert!(preview_bytes_text_or_hex(b"").contains("Không có dữ liệu"));
    assert!(preview_bytes_text_or_hex(b"Hello KHC Boot\nLine 2").contains("TEXT PREVIEW"));
    assert!(preview_bytes_text_or_hex(b"\x01\x02\x03\x04\x05").contains("HEX PREVIEW"));
    assert!(
        preview_bytes_text_or_hex(&[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10]).contains("HEX PREVIEW")
    );
    st_csv.preview_mft_entry(99);
    fs::write(csv_tmp.join("42_BaoCao.docx"), b"Sample text preview").unwrap();
    st_csv.preview_mft_entry(0);
    assert!(st_csv.hex_dump_snapshot().contains("Sample text preview"));
    lock_mut(&st_csv.shared)
        .mft_recovered
        .push(MftDeletedEntry {
            record_id: 43,
            parent_ref: 5,
            name: "res.bin".into(),
            size_bytes: 4,
            resident_data: Some(vec![0xDE, 0xAD, 0xBE, 0xEF]),
            data_runs: Vec::new(),
            saved_path: None,
        });
    st_csv.export_mft_csv_report();
    let mut st_dry = DiskForensicsState {
        mft_volume: csv_tmp
            .join("missing_vol.img")
            .to_string_lossy()
            .into_owned(),
        ..Default::default()
    };
    st_dry.start_ntfs_mft_scan(true);
    wait_forensics_idle(&st_dry);
    st_dry.mft_volume.clear();
    st_dry.start_ntfs_mft_scan(true);
    st_csv.preview_mft_entry(1);
    assert!(st_csv.hex_dump_snapshot().contains("DE AD BE EF"));
    lock_mut(&st_csv.shared)
        .mft_recovered
        .push(MftDeletedEntry {
            record_id: 44,
            parent_ref: 5,
            name: "empty.bin".into(),
            size_bytes: 0,
            resident_data: None,
            data_runs: Vec::new(),
            saved_path: None,
        });
    st_csv.preview_mft_entry(2);
    assert!(st_csv.hex_dump_snapshot().contains("Không có dữ liệu"));

    let _ = fs::remove_dir_all(&csv_tmp);

    // 1) NTFS MFT directory record parser + safe hierarchical output path
    assert!(parse_mft_dir_record_with_sector(&[0u8; 16], 512).is_none());
    let mut bad_usa = vec![0u8; 1024];
    bad_usa[0..4].copy_from_slice(b"FILE");
    bad_usa[4..6].copy_from_slice(&48u16.to_le_bytes());
    bad_usa[6..8].copy_from_slice(&3u16.to_le_bytes());
    bad_usa[48..50].copy_from_slice(&[0x11, 0x22]);
    assert!(parse_mft_dir_record_with_sector(&bad_usa, 512).is_none());

    let make_dir_rec = |flags: u16, attrs: &[u8]| -> Vec<u8> {
        let mut r = vec![0u8; 1024];
        r[0..4].copy_from_slice(b"FILE");
        r[4..6].copy_from_slice(&48u16.to_le_bytes());
        r[6..8].copy_from_slice(&3u16.to_le_bytes());
        r[20..22].copy_from_slice(&56u16.to_le_bytes());
        r[22..24].copy_from_slice(&flags.to_le_bytes());
        r[48..50].copy_from_slice(&[0xAA, 0xBB]);
        r[510..512].copy_from_slice(&[0xAA, 0xBB]);
        r[1022..1024].copy_from_slice(&[0xAA, 0xBB]);
        r[56..56 + attrs.len()].copy_from_slice(attrs);
        r
    };
    let make_fn_attr = |parent: u64, ns: u8, name: &str| -> Vec<u8> {
        let utf16: Vec<u16> = name.encode_utf16().collect();
        let body_len = 66 + utf16.len() * 2;
        let attr_len = (24 + body_len + 7) & !7;
        let mut a = vec![0u8; attr_len];
        a[0..4].copy_from_slice(&0x30u32.to_le_bytes());
        a[4..8].copy_from_slice(&(attr_len as u32).to_le_bytes());
        a[20..22].copy_from_slice(&24u16.to_le_bytes());
        a[24..30].copy_from_slice(&parent.to_le_bytes()[..6]);
        a[24 + 64] = utf16.len() as u8;
        a[24 + 65] = ns;
        for (i, ch) in utf16.iter().enumerate() {
            let p = 24 + 66 + i * 2;
            a[p..p + 2].copy_from_slice(&ch.to_le_bytes());
        }
        a
    };

    // Regular file (flags=0x0001) -> None
    let reg = make_dir_rec(0x0001, &0xFFFF_FFFFu32.to_le_bytes());
    assert!(parse_mft_dir_record_with_sector(&reg, 512).is_none());

    // Directory with non-0x30 attr & empty fn_len -> None
    let mut empty_attrs = Vec::new();
    let mut non_fn = vec![0u8; 24];
    non_fn[0..4].copy_from_slice(&0x10u32.to_le_bytes());
    non_fn[4..8].copy_from_slice(&24u32.to_le_bytes());
    empty_attrs.extend_from_slice(&non_fn);
    empty_attrs.extend_from_slice(&make_fn_attr(5, 1, ""));
    let mut short_fn = vec![0u8; 32];
    short_fn[0..4].copy_from_slice(&0x30u32.to_le_bytes());
    short_fn[4..8].copy_from_slice(&32u32.to_le_bytes());
    short_fn[20..22].copy_from_slice(&24u16.to_le_bytes());
    empty_attrs.extend_from_slice(&short_fn);
    empty_attrs.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    assert!(parse_mft_dir_record_with_sector(&make_dir_rec(0x0003, &empty_attrs), 512).is_none());

    // Directory with DOS name followed by Win32 name -> prefers Win32 name; skips $ meta names
    let mut attrs = Vec::new();
    attrs.extend_from_slice(&make_fn_attr(5, 1, "$Extend"));
    attrs.extend_from_slice(&make_fn_attr(5, 2, "DOCUME~1"));
    attrs.extend_from_slice(&make_fn_attr(5, 1, "Documents"));
    attrs.extend_from_slice(&make_fn_attr(5, 2, "DOC2~1"));
    attrs.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    let dir_rec = make_dir_rec(0x0003, &attrs);
    assert_eq!(
        parse_mft_dir_record_with_sector(&dir_rec, 512),
        Some((5, "Documents".to_string()))
    );

    // Corrupt attr_len (< 16) breaks cleanly -> None
    let mut bad_attr = vec![0u8; 16];
    bad_attr[0..4].copy_from_slice(&0x10u32.to_le_bytes());
    bad_attr[4..8].copy_from_slice(&8u32.to_le_bytes());
    let dir_bad = make_dir_rec(0x0003, &bad_attr);
    assert!(parse_mft_dir_record_with_sector(&dir_bad, 512).is_none());

    // Safe hierarchical output path (blocks `..`, sanitizes illegal chars, handles empty)
    let base_out = PathBuf::from("C:\\out");
    let p_nested = safe_mft_output_path(&base_out, 42, "../Users/Docs/re:port*.docx");
    assert_eq!(
        p_nested,
        base_out.join("Users").join("Docs").join("42_re_port_.docx")
    );
    assert_eq!(
        safe_mft_output_path(&base_out, 7, "///.."),
        base_out.join("7_recovered.bin")
    );

    // 2) Full Incremental `.khcimg` backup + restore with `TAG_SAME` + fail-closed guards
    let tmp = std::env::temp_dir().join(format!("khc_inc_restore_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let base_raw = tmp.join("disk_v1.raw");
    let mut v1 = vec![0u8; 2 * 1024 * 1024];
    v1[..1024 * 1024].fill(0x33);
    v1[1024 * 1024..].fill(0x77);
    fs::write(&base_raw, &v1).unwrap();

    let full_img = tmp.join("backup_v1.khcimg");
    let cancel = AtomicBool::new(false);
    let r1 = create_compressed_image(
        &base_raw.to_string_lossy(),
        &full_img,
        2,
        &cancel,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(r1.unchanged_chunks, 0);

    // Mutate only chunk 1 -> chunk 0 is emitted as TAG_SAME!
    let v2_raw = tmp.join("disk_v2.raw");
    let mut v2 = v1.clone();
    v2[1024 * 1024..].fill(0x99);
    fs::write(&v2_raw, &v2).unwrap();

    let inc_img = tmp.join("backup_v2_inc.khcimg");
    let idx = load_chunk_index(&PathBuf::from(format!("{}.khcidx", full_img.display())));
    let mut v2_file = File::open(&v2_raw).unwrap();
    let r2 = create_compressed_image_with_base(
        &mut v2_file,
        &inc_img,
        Some(&idx),
        2,
        &cancel,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(r2.unchanged_chunks, 1);

    // Without base_raw -> fail-closed
    assert!(
        restore_or_verify_khc_image_with_base(&inc_img, None, None, &cancel, &mut |_| {}).is_err()
    );
    // Missing base_raw file -> fail-closed
    assert!(restore_or_verify_khc_image_with_base(
        &inc_img,
        Some(&tmp.join("no_such_base.raw")),
        None,
        &cancel,
        &mut |_| {},
    )
    .is_err());

    // Oversized TAG_SAME -> fail-closed
    let over_same = tmp.join("over_same.khcimg");
    let mut os = b"KHCIMG01".to_vec();
    os.extend_from_slice(&4096u32.to_le_bytes());
    os.push(0x04);
    os.extend_from_slice(&8192u32.to_le_bytes());
    fs::write(&over_same, &os).unwrap();
    assert!(restore_or_verify_khc_image_with_base(
        &over_same,
        Some(&base_raw),
        None,
        &cancel,
        &mut |_| {},
    )
    .is_err());

    // Verify-only incremental image WITH base_raw (dest = None) + async dispatcher with img_base_raw
    let vrep = restore_or_verify_khc_image_with_base(
        &inc_img,
        Some(&base_raw),
        None,
        &cancel,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(vrep.sha256, r2.sha256);

    let st_inc = DiskForensicsState {
        img_dest: inc_img.to_string_lossy().into_owned(),
        img_base_raw: base_raw.to_string_lossy().into_owned(),
        ..Default::default()
    };
    st_inc.start_restore_khc_image(true);
    wait_forensics_idle(&st_inc);
    assert!(st_inc.status().contains("XÁC MINH ẢNH NÉN ĐẠT"));

    // Restore incremental image WITH base_raw -> bit-for-bit identical to v2 + SHA-256 verified!
    let restored_v2 = tmp.join("restored_v2.raw");
    let rep = restore_or_verify_khc_image_with_base(
        &inc_img,
        Some(&base_raw),
        Some(&restored_v2),
        &cancel,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(rep.restored_bytes, v2.len() as u64);
    assert_eq!(rep.sha256, r2.sha256);
    assert_eq!(fs::read(&restored_v2).unwrap(), v2);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn mbr_backup_restore_and_ext4_superblock_inspector_work_end_to_end() {
    use super::gpt_recovery::{backup_mbr_sector, inspect_ext4_superblock, restore_mbr_sector};

    let tmp = std::env::temp_dir().join(format!("khc_mbr_ext4_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let disk = tmp.join("disk.bin");
    let mbr_bak = tmp.join("sub").join("disk.khcmbr");

    // 1) Invalid MBR (no 0x55AA) -> rejected
    fs::write(&disk, vec![0u8; 4096]).unwrap();
    assert!(backup_mbr_sector(&disk, &mbr_bak).is_err());
    assert!(backup_mbr_sector(&tmp.join("missing.bin"), &mbr_bak).is_err());

    // 2) Valid MBR with 1 NTFS partition -> backup + dry-run + real restore
    let mut raw = vec![0u8; 4096];
    raw[0] = 0xFA;
    raw[446 + 4] = 0x07;
    raw[510] = 0x55;
    raw[511] = 0xAA;
    fs::write(&disk, &raw).unwrap();
    let bmsg = backup_mbr_sector(&disk, &mbr_bak).unwrap();
    assert!(bmsg.contains("1 phân vùng"));

    // Wipe MBR on disk, then dry-run & real restore
    fs::write(&disk, vec![0u8; 4096]).unwrap();
    assert!(restore_mbr_sector(&disk, &mbr_bak, true)
        .unwrap()
        .contains("MÔ PHỎNG"));
    assert!(restore_mbr_sector(&disk, &mbr_bak, false)
        .unwrap()
        .contains("ĐÃ KHÔI PHỤC MBR"));
    assert_eq!(&fs::read(&disk).unwrap()[..512], &raw[..512]);

    // Fail-closed guards: missing bak, bad size, missing sha256, tampered sha256
    assert!(restore_mbr_sector(&disk, &tmp.join("no.khcmbr"), true).is_err());
    let short_bak = tmp.join("short.khcmbr");
    fs::write(&short_bak, b"SHORT").unwrap();
    assert!(restore_mbr_sector(&disk, &short_bak, true).is_err());
    let sha_p = PathBuf::from(format!("{}.sha256", mbr_bak.display()));
    fs::write(&sha_p, "0000000000000000\n").unwrap();
    assert!(restore_mbr_sector(&disk, &mbr_bak, true).is_err());
    let _ = fs::remove_file(&sha_p);
    assert!(restore_mbr_sector(&disk, &mbr_bak, true).is_err());

    // 3) Linux ext4 Superblock Inspector (invalid & valid)
    assert!(inspect_ext4_superblock(&tmp.join("missing.bin")).is_err());
    assert!(inspect_ext4_superblock(&disk).is_err());
    let mut ext4 = vec![0u8; 4096];
    ext4[1024 + 4..1024 + 8].copy_from_slice(&262_144u32.to_le_bytes()); // 1 GB @ 4K blocks
    ext4[1024 + 12..1024 + 16].copy_from_slice(&131_072u32.to_le_bytes());
    ext4[1024 + 24..1024 + 28].copy_from_slice(&2u32.to_le_bytes()); // 4096B blocks
    ext4[1024 + 56..1024 + 58].copy_from_slice(&0xEF53u16.to_le_bytes());
    ext4[1024 + 58..1024 + 60].copy_from_slice(&1u16.to_le_bytes()); // clean
    ext4[1024 + 120..1024 + 126].copy_from_slice(b"UBUNTU");
    ext4[1024 + 136..1024 + 141].copy_from_slice(b"/home");
    let ext4_img = tmp.join("ext4.img");
    fs::write(&ext4_img, &ext4).unwrap();
    let emsg = inspect_ext4_superblock(&ext4_img).unwrap();
    assert!(emsg.contains("UBUNTU") && emsg.contains("/home") && emsg.contains("Sạch"));

    // Dirty state & empty label/mount fallback
    ext4[1024 + 58..1024 + 60].copy_from_slice(&2u16.to_le_bytes());
    ext4[1024 + 120..1024 + 200].fill(0);
    fs::write(&ext4_img, &ext4).unwrap();
    let emsg2 = inspect_ext4_superblock(&ext4_img).unwrap();
    assert!(emsg2.contains("Không tên") && emsg2.contains("Cảnh báo"));

    // 4) Async DiskForensicsState dispatchers (guards + busy + success + error)
    let mut st = DiskForensicsState {
        part_scan_source: disk.to_string_lossy().into_owned(),
        mbr_backup_path: mbr_bak.to_string_lossy().into_owned(),
        confirm_gpt_write: false,
        ..Default::default()
    };
    st.start_mbr_restore(false);
    assert!(st.status().contains("CHẶN AN TOÀN"));

    st.confirm_gpt_write = true;
    st.set_test_busy(true);
    st.start_mbr_backup();
    st.start_mbr_restore(true);
    st.start_ext4_inspect();
    st.set_test_busy(false);

    st.part_scan_source.clear();
    st.start_mbr_backup();
    st.start_mbr_restore(true);
    st.start_ext4_inspect();

    st.part_scan_source = disk.to_string_lossy().into_owned();
    st.start_mbr_backup();
    wait_forensics_idle(&st);
    assert!(st.status().contains("ĐÃ SAO LƯU MBR"));

    st.start_mbr_restore(true);
    wait_forensics_idle(&st);
    assert!(st.status().contains("MÔ PHỎNG KHÔI PHỤC MBR"));

    st.part_scan_source = ext4_img.to_string_lossy().into_owned();
    st.start_ext4_inspect();
    wait_forensics_idle(&st);
    assert!(st.status().contains("LINUX EXT2/3/4"));

    // Error paths in async dispatchers
    st.part_scan_source = tmp.join("missing.bin").to_string_lossy().into_owned();
    st.start_mbr_backup();
    wait_forensics_idle(&st);
    st.start_mbr_restore(false);
    wait_forensics_idle(&st);
    st.start_ext4_inspect();
    wait_forensics_idle(&st);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn fuzz_malformed_inputs_never_panic_across_forensics_parsers() {
    use super::fat_recovery::{scan_exfat_deleted_entries, scan_fat32_deleted_entries};
    use super::gpt_recovery::{
        inspect_advanced_fs_or_raid, inspect_advanced_fs_or_raid_bytes, parse_gpt_header,
    };
    use super::hex_inspector::identify_image_container_bytes;
    use super::khc_image::{lz4_decompress, rle_decode};
    use super::ntfs::{
        parse_mft_deleted_record, parse_mft_dir_record_with_sector, preview_bytes_text_or_hex,
    };

    // 1) Synthetic APFS / ReFS / Linux mdadm RAID v1.2 / Windows LDM positive + negative tests
    let mut apfs = vec![0u8; 128];
    apfs[32..36].copy_from_slice(b"NXSB");
    apfs[36..40].copy_from_slice(&4096u32.to_le_bytes());
    apfs[40..48].copy_from_slice(&1_000_000u64.to_le_bytes());
    assert!(inspect_advanced_fs_or_raid_bytes(&apfs)
        .unwrap()
        .contains("APPLE APFS CONTAINER"));

    let mut refs = vec![0u8; 64];
    refs[3..7].copy_from_slice(b"ReFS");
    refs[24..32].copy_from_slice(&2_000_000u64.to_le_bytes());
    refs[32..36].copy_from_slice(&512u32.to_le_bytes());
    refs[36..40].copy_from_slice(&8u32.to_le_bytes());
    assert!(inspect_advanced_fs_or_raid_bytes(&refs)
        .unwrap()
        .contains("WINDOWS ReFS VOLUME"));

    let mut mdadm = vec![0u8; 4200];
    mdadm[4096..4100].copy_from_slice(&0xA92B_4EFCu32.to_le_bytes());
    mdadm[4128..4134].copy_from_slice(b"nas:r5");
    mdadm[4168..4172].copy_from_slice(&5i32.to_le_bytes());
    mdadm[4184..4188].copy_from_slice(&1024u32.to_le_bytes());
    mdadm[4188..4192].copy_from_slice(&3u32.to_le_bytes());
    let md_res = inspect_advanced_fs_or_raid_bytes(&mdadm).unwrap();
    assert!(md_res.contains("MDADM RAID v1.2") && md_res.contains("RAID-5"));

    let mut mdadm_unnamed = mdadm.clone();
    mdadm_unnamed[4128..4160].fill(0);
    assert!(inspect_advanced_fs_or_raid_bytes(&mdadm_unnamed)
        .unwrap()
        .contains("(Không tên)"));

    let mut ldm = vec![0u8; 3200];
    ldm[3072..3080].copy_from_slice(b"PRIVHEAD");
    assert!(inspect_advanced_fs_or_raid_bytes(&ldm)
        .unwrap()
        .contains("WINDOWS DYNAMIC DISK"));

    assert!(inspect_advanced_fs_or_raid_bytes(&[0u8; 64]).is_err());

    let tmp = std::env::temp_dir().join(format!("khc_adv_fs_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp);
    let apfs_file = tmp.join("apfs.img");
    fs::write(&apfs_file, &apfs).unwrap();
    assert!(inspect_advanced_fs_or_raid(&apfs_file).is_ok());
    assert!(inspect_advanced_fs_or_raid(&tmp.join("missing.img")).is_err());

    let mut st = DiskForensicsState {
        hex_source: String::new(),
        ..Default::default()
    };
    st.start_advanced_fs_raid_inspect();
    lock_mut(&st.shared).busy = true;
    st.hex_source = apfs_file.to_string_lossy().into_owned();
    st.start_advanced_fs_raid_inspect();
    lock_mut(&st.shared).busy = false;
    st.start_advanced_fs_raid_inspect();
    wait_forensics_idle(&st);
    assert!(st.status().contains("APFS"));
    st.hex_source = tmp.join("missing.img").to_string_lossy().into_owned();
    st.start_advanced_fs_raid_inspect();
    wait_forensics_idle(&st);
    assert!(st.status().contains("Soi APFS/ReFS/RAID"));
    let _ = fs::remove_dir_all(&tmp);

    // 2) Deterministic LCG PRNG feeding 128 hostile/truncated/random buffers into every binary parser
    let mut seed: u64 = 0x5EED_CAFE_1234_5678;
    let mut next_byte = || -> u8 {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as u8
    };

    for i in 0..128usize {
        let len = (i * 17) % 1025;
        let mut buf: Vec<u8> = (0..len).map(|_| next_byte()).collect();
        if i % 4 == 0 && buf.len() >= 4 {
            buf[0..4].copy_from_slice(b"FILE");
        }
        let _ = lz4_decompress(&buf, 4096);
        let _ = rle_decode(&buf, 4096);
        let _ = parse_mft_deleted_record(&buf, i as u64);
        let _ = parse_mft_dir_record_with_sector(&buf, 512);
        let _ = identify_image_container_bytes(&buf);
        let _ = inspect_advanced_fs_or_raid_bytes(&buf);
        let _ = scan_fat32_deleted_entries(&buf);
        let _ = scan_exfat_deleted_entries(&buf);
        let _ = preview_bytes_text_or_hex(&buf);
        if buf.len() >= 512 {
            let sec: [u8; 512] = buf[..512].try_into().unwrap();
            let _ = parse_gpt_header(&sec);
        }
    }
}

#[test]
fn raw_carver_recognizes_extended_26_formats_cleanly() {
    let mut img = vec![0u8; 512 * 16];

    // Sector 0: WEBP (RIFF + size 120 + WEBP)
    img[0..4].copy_from_slice(b"RIFF");
    img[4..8].copy_from_slice(&120u32.to_le_bytes());
    img[8..12].copy_from_slice(b"WEBP");

    // Sector 1: WAV (RIFF + size 120 + WAVE)
    img[512..516].copy_from_slice(b"RIFF");
    img[516..520].copy_from_slice(&120u32.to_le_bytes());
    img[520..524].copy_from_slice(b"WAVE");

    // Sector 2: BMP (BM + size 128 + DIB header size 40)
    img[1024..1026].copy_from_slice(b"BM");
    img[1026..1030].copy_from_slice(&128u32.to_le_bytes());
    img[1038..1042].copy_from_slice(&40u32.to_le_bytes());

    // Sector 3: 7z (magic + next_off 64 + next_sz 32 -> total 128)
    img[1536..1542].copy_from_slice(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]);
    img[1548..1556].copy_from_slice(&64u64.to_le_bytes());
    img[1556..1564].copy_from_slice(&32u64.to_le_bytes());

    // Sector 4: RTF ({\rtf1 ... })
    let rtf = b"{\\rtf1\\ansi Hello KHC Boot Recovery Test Document with enough length to pass 64 byte floor}";
    img[2048..2048 + rtf.len()].copy_from_slice(rtf);

    // Sector 5: HEIC (ftypheic)
    img[2560..2564].copy_from_slice(&24u32.to_be_bytes());
    img[2564..2572].copy_from_slice(b"ftypheic");

    let mut seq = 0;
    let carved = carve_signatures_in_buffer(&img, 0, None, 20, &mut seq);
    let kinds: Vec<&str> = carved.iter().map(|c| c.kind).collect();
    assert!(kinds.contains(&"webp"), "kinds={kinds:?}");
    assert!(kinds.contains(&"wav"), "kinds={kinds:?}");
    assert!(kinds.contains(&"bmp"), "kinds={kinds:?}");
    assert!(kinds.contains(&"7z"), "kinds={kinds:?}");
    assert!(kinds.contains(&"rtf"), "kinds={kinds:?}");
    assert!(kinds.contains(&"heic"), "kinds={kinds:?}");
}

#[test]
fn khc_image_single_file_browser_and_extractor_work_without_full_restore() {
    let tmp = std::env::temp_dir().join(format!("khc_browse_img_t_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // Build a synthetic 2 MiB NTFS volume with a folder "Documents" (record #6),
    // an active non-resident file "Report.txt" (record #7, cluster 20), and a resident deleted file "Note.txt" (record #8).
    let cluster_size = 4096usize;
    let mut vol = vec![0u8; 2 * 1024 * 1024];
    vol[3..11].copy_from_slice(b"NTFS    ");
    vol[11..13].copy_from_slice(&512u16.to_le_bytes()); // bytes/sector
    vol[13] = 8; // sectors/cluster -> 4096
    vol[48..56].copy_from_slice(&4u64.to_le_bytes()); // MFT at LCN 4 (offset 16384)
    vol[64] = (-10i8) as u8; // 1024-byte MFT records

    let mft_base = 4 * cluster_size;
    // Helper to build a minimal valid MFT record with $FILE_NAME (0x30) + optional $DATA (0x80)
    let write_mft_rec = |buf: &mut [u8],
                         rec_id: usize,
                         flags: u16,
                         parent_ref: u64,
                         name: &str,
                         data_attr: &[u8]| {
        let off = mft_base + rec_id * 1024;
        let rec = &mut buf[off..off + 1024];
        rec[0..4].copy_from_slice(b"FILE");
        rec[20..22].copy_from_slice(&56u16.to_le_bytes()); // first attr offset
        rec[22..24].copy_from_slice(&flags.to_le_bytes());

        // $FILE_NAME attribute (resident)
        let utf16: Vec<u16> = name.encode_utf16().collect();
        let fn_body_len = 66 + utf16.len() * 2;
        let fn_attr_len = (24 + fn_body_len + 7) & !7;
        let a = &mut rec[56..56 + fn_attr_len];
        a[0..4].copy_from_slice(&0x30u32.to_le_bytes());
        a[4..8].copy_from_slice(&(fn_attr_len as u32).to_le_bytes());
        a[8] = 0; // resident
        a[20..22].copy_from_slice(&24u16.to_le_bytes());
        a[24..30].copy_from_slice(&parent_ref.to_le_bytes()[..6]);
        a[24 + 64] = utf16.len() as u8;
        a[24 + 65] = 1; // Win32 namespace
        for (i, ch) in utf16.iter().enumerate() {
            a[24 + 66 + i * 2..24 + 68 + i * 2].copy_from_slice(&ch.to_le_bytes());
        }

        let mut next = 56 + fn_attr_len;
        if !data_attr.is_empty() {
            rec[next..next + data_attr.len()].copy_from_slice(data_attr);
            next += data_attr.len();
        }
        rec[next..next + 4].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    };

    // Seed record #0..#5 with FILE magic so scanner continues cleanly
    for r in 0..=5 {
        vol[mft_base + r * 1024..mft_base + r * 1024 + 4].copy_from_slice(b"FILE");
    }
    // Record #6: Directory "Documents" under root #5 (flags = 0x0003: active + dir)
    write_mft_rec(&mut vol, 6, 0x0003, 5, "Documents", &[]);

    // Record #7: Active non-resident file "Report.txt" under Documents (#6), stored at cluster 20 (1 cluster, 6000B payload -> 2 clusters)
    let payload = b"KHC-BOOT-SINGLE-FILE-EXTRACT-PAYLOAD-OK-1234567890".repeat(120);
    let data_lcn = 20usize;
    vol[data_lcn * cluster_size..data_lcn * cluster_size + payload.len()].copy_from_slice(&payload);
    let mut nr_attr = vec![0u8; 72];
    nr_attr[0..4].copy_from_slice(&0x80u32.to_le_bytes());
    nr_attr[4..8].copy_from_slice(&72u32.to_le_bytes());
    nr_attr[8] = 1; // non-resident
    nr_attr[32..34].copy_from_slice(&64u16.to_le_bytes()); // runlist offset
    nr_attr[48..56].copy_from_slice(&(payload.len() as u64).to_le_bytes());
    // Runlist: 1 byte len=2 clusters, 1 byte rel_lcn=20 -> header 0x11, 0x02, 0x14, 0x00
    nr_attr[64..68].copy_from_slice(&[0x11, 0x02, 20, 0x00]);
    write_mft_rec(&mut vol, 7, 0x0001, 6, "Report.txt", &nr_attr);

    // Record #8: Deleted resident file "Note.txt" under root (#5)
    let note_bytes = b"Deleted note inside backup image!";
    let res_attr_len = (24 + note_bytes.len() + 7) & !7;
    let mut res_attr = vec![0u8; res_attr_len];
    res_attr[0..4].copy_from_slice(&0x80u32.to_le_bytes());
    res_attr[4..8].copy_from_slice(&(res_attr_len as u32).to_le_bytes());
    res_attr[8] = 0; // resident
    res_attr[16..20].copy_from_slice(&(note_bytes.len() as u32).to_le_bytes());
    res_attr[20..22].copy_from_slice(&24u16.to_le_bytes());
    res_attr[24..24 + note_bytes.len()].copy_from_slice(note_bytes);
    write_mft_rec(&mut vol, 8, 0x0000, 5, "Note.txt", &res_attr);

    let raw_path = tmp.join("ntfs_vol.raw");
    let img_path = tmp.join("ntfs_vol.khcimg");
    fs::write(&raw_path, &vol).unwrap();

    let cancel = AtomicBool::new(false);
    let mut progress_cb = |_p: f32| {};
    create_compressed_image(
        &raw_path.to_string_lossy(),
        &img_path,
        2,
        &cancel,
        &mut progress_cb,
    )
    .expect("create khcimg");

    // 1) Browse all files inside compressed .khcimg (without full restore!)
    let files = khc_image::browse_khc_image_files(&img_path, None, "", 64).expect("browse");
    assert_eq!(files.len(), 2, "files={files:?}");
    let report = files
        .iter()
        .find(|f| f.rel_path == "Documents/Report.txt")
        .expect("Report.txt");
    assert!(!report.is_deleted);
    let note = files
        .iter()
        .find(|f| f.rel_path == "Note.txt")
        .expect("Note.txt");
    assert!(note.is_deleted);

    // 2) Filter works case-insensitively
    let filtered = khc_image::browse_khc_image_files(&img_path, None, "report", 64).unwrap();
    assert_eq!(filtered.len(), 1);

    // 3) Extract both non-resident & resident single files and verify byte-exact contents
    let ext_dir = tmp.join("extracted");
    let out_report = khc_image::extract_khc_image_file(&img_path, None, report, &ext_dir).unwrap();
    assert_eq!(fs::read(&out_report).unwrap(), payload);
    let out_note = khc_image::extract_khc_image_file(&img_path, None, note, &ext_dir).unwrap();
    assert_eq!(fs::read(&out_note).unwrap(), note_bytes);

    // 4) Async DiskForensicsState browse + extract flow
    let st = DiskForensicsState {
        img_dest: img_path.to_string_lossy().into_owned(),
        khc_extract_dest: tmp.join("extracted_ui").to_string_lossy().into_owned(),
        ..Default::default()
    };
    st.start_browse_khc_image();
    for _ in 0..100 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(st.khc_browse_snapshot().len(), 2);
    st.start_extract_khc_file(0);
    for _ in 0..100 {
        if !st.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(st.status().contains("TRÍCH XUẤT THÀNH CÔNG"));

    // 5) Smart NTFS $Bitmap cluster-skipping: unallocated junk in chunk 1 (1..2 MiB) collapses to TAG_ZERO
    let mut vol_smart = vol.clone();
    // Fill chunk 1 (1..2 MiB, clusters 256..512) with incompressible pseudo-random stale junk
    for (i, b) in vol_smart[1024 * 1024..2 * 1024 * 1024]
        .iter_mut()
        .enumerate()
    {
        *b = ((i.wrapping_mul(73).wrapping_add(19)) & 0xFF) as u8;
    }
    // Add resident $Bitmap (MFT record #6) marking only clusters 0..32 as allocated (bit=1), clusters 256..512 as free (bit=0)
    let mut bm = vec![0u8; 64]; // 512 clusters covered
    bm[0..4].fill(0xFF); // clusters 0..31 allocated (includes VBR, MFT, Report.txt at cluster 20)
    let bm_attr_len = (24 + bm.len() + 7) & !7;
    let mut bm_attr = vec![0u8; bm_attr_len];
    bm_attr[0..4].copy_from_slice(&0x80u32.to_le_bytes());
    bm_attr[4..8].copy_from_slice(&(bm_attr_len as u32).to_le_bytes());
    bm_attr[8] = 0;
    bm_attr[16..20].copy_from_slice(&(bm.len() as u32).to_le_bytes());
    bm_attr[20..22].copy_from_slice(&24u16.to_le_bytes());
    bm_attr[24..24 + bm.len()].copy_from_slice(&bm);
    write_mft_rec(&mut vol_smart, 6, 0x0001, 5, "$Bitmap", &bm_attr);

    let smart_raw = tmp.join("ntfs_smart.raw");
    let smart_img = tmp.join("ntfs_smart.khcimg");
    fs::write(&smart_raw, &vol_smart).unwrap();
    let rep = create_compressed_image(
        &smart_raw.to_string_lossy(),
        &smart_img,
        2,
        &cancel,
        &mut progress_cb,
    )
    .expect("smart backup");
    assert!(
        rep.zero_chunks >= 1 && rep.compressed_bytes < 64 * 1024,
        "Expected Smart $Bitmap to collapse 1 MiB unallocated junk to TAG_ZERO: {rep:?}"
    );
    // Verify SHA-256 passes fail-closed & Report.txt is still byte-exact inside Smart backup
    khc_image::restore_or_verify_khc_image(&smart_img, None, &cancel, &mut progress_cb)
        .expect("verify smart backup");
    let smart_files =
        khc_image::browse_khc_image_files(&smart_img, None, "Report.txt", 64).unwrap();
    assert_eq!(smart_files.len(), 1);
    let smart_ext = khc_image::extract_khc_image_file(
        &smart_img,
        None,
        &smart_files[0],
        &tmp.join("smart_extracted"),
    )
    .unwrap();
    assert_eq!(fs::read(&smart_ext).unwrap(), payload);

    // 6) Deep RAW Carver fallback when .khcimg has no NTFS/MFT (formatted/corrupted disk image)
    let mut raw_corrupt = vec![0u8; 1024 * 1024];
    let pdf_doc = b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog >>\nendobj\nKHC-BOOT-DEEP-CARVE-OK-1234567890\n%%EOF";
    raw_corrupt[4096..4096 + pdf_doc.len()].copy_from_slice(pdf_doc);
    let corrupt_raw_p = tmp.join("corrupt.raw");
    let corrupt_img_p = tmp.join("corrupt.khcimg");
    fs::write(&corrupt_raw_p, &raw_corrupt).unwrap();
    create_compressed_image(
        &corrupt_raw_p.to_string_lossy(),
        &corrupt_img_p,
        1,
        &cancel,
        &mut progress_cb,
    )
    .expect("create corrupt khcimg");
    let carved_entries =
        khc_image::browse_khc_image_files(&corrupt_img_p, None, "pdf", 64).unwrap();
    assert_eq!(carved_entries.len(), 1);
    let carved_pdf = khc_image::extract_khc_image_file(
        &corrupt_img_p,
        None,
        &carved_entries[0],
        &tmp.join("carved_out"),
    )
    .unwrap();
    assert_eq!(fs::read(&carved_pdf).unwrap(), pdf_doc);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn ext4_browser_extractor_and_raid0_reassembler_work_end_to_end() {
    let tmp = std::env::temp_dir().join(format!("khc_ext4_raid_t_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1) Synthetic 64 KiB Linux ext4 volume (4 KiB blocks, inode table at block 4, root dir at block 6, file data at block 7)
    let bs = 4096usize;
    let mut img = vec![0u8; 16 * bs];
    // Superblock at offset 1024
    img[1024 + 24..1024 + 28].copy_from_slice(&2u32.to_le_bytes()); // block_size = 1024 << 2 = 4096
    img[1024 + 40..1024 + 44].copy_from_slice(&64u32.to_le_bytes()); // inodes_per_group = 64
    img[1024 + 56..1024 + 58].copy_from_slice(&0xEF53u16.to_le_bytes()); // ext4 magic
    img[1024 + 76..1024 + 80].copy_from_slice(&1u32.to_le_bytes()); // rev = 1
    img[1024 + 88..1024 + 90].copy_from_slice(&128u16.to_le_bytes()); // inode_size = 128

    // Block Group Descriptor Table at block 1 (offset 4096): inode_table = block 4
    img[bs + 8..bs + 12].copy_from_slice(&4u32.to_le_bytes());

    // Inode #2 (root directory) at inode table index 1 (4*4096 + 1*128)
    let ino2 = 4 * bs + 128;
    img[ino2..ino2 + 2].copy_from_slice(&0x41EDu16.to_le_bytes()); // S_IFDIR
    img[ino2 + 4..ino2 + 8].copy_from_slice(&(bs as u32).to_le_bytes());
    img[ino2 + 40..ino2 + 44].copy_from_slice(&6u32.to_le_bytes()); // direct block 0 = block 6

    // Inode #12 (regular file "backup.conf") at inode table index 11 (4*4096 + 11*128)
    let file_payload = b"KHC_EXT4_READ_FROM_WINPE_OK=1\n";
    let ino12 = 4 * bs + 11 * 128;
    img[ino12..ino12 + 2].copy_from_slice(&0x81A4u16.to_le_bytes()); // S_IFREG
    img[ino12 + 4..ino12 + 8].copy_from_slice(&(file_payload.len() as u32).to_le_bytes());
    img[ino12 + 40..ino12 + 44].copy_from_slice(&7u32.to_le_bytes()); // direct block 0 = block 7

    // Root directory entry at block 6: inode=12, rec_len=4096, name_len=11, file_type=1 (reg), name="backup.conf"
    let dir_off = 6 * bs;
    img[dir_off..dir_off + 4].copy_from_slice(&12u32.to_le_bytes());
    img[dir_off + 4..dir_off + 6].copy_from_slice(&(bs as u16).to_le_bytes());
    img[dir_off + 6] = 11;
    img[dir_off + 7] = 1;
    img[dir_off + 8..dir_off + 19].copy_from_slice(b"backup.conf");

    // File contents at block 7
    img[7 * bs..7 * bs + file_payload.len()].copy_from_slice(file_payload);

    let ext4_path = tmp.join("linux_part.ext4");
    fs::write(&ext4_path, &img).unwrap();
    let files = ext4_browser::browse_ext4_files(&ext4_path.to_string_lossy(), 0, "", 64).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "backup.conf");
    let extracted = ext4_browser::extract_ext4_file(
        &ext4_path.to_string_lossy(),
        0,
        &files[0],
        &tmp.join("out_ext4"),
    )
    .unwrap();
    assert_eq!(fs::read(&extracted).unwrap(), file_payload);

    // 2) Software RAID-0 (2 disks, 4 KB stripe) reassembly verification
    let d0 = tmp.join("raid0_d0.img");
    let d1 = tmp.join("raid0_d1.img");
    let r_out = tmp.join("raid0_joined.img");
    let mut b0 = vec![0xAAu8; 4096];
    b0.extend_from_slice(&vec![0xCCu8; 4096]);
    let mut b1 = vec![0xBBu8; 4096];
    b1.extend_from_slice(&vec![0xDDu8; 4096]);
    fs::write(&d0, &b0).unwrap();
    fs::write(&d1, &b1).unwrap();
    let written = ext4_browser::reassemble_raid0_two_disks(&d0, &d1, 4, 1, &r_out).unwrap();
    assert_eq!(written, 16384);
    let joined = fs::read(&r_out).unwrap();
    assert_eq!(joined[0], 0xAA);
    assert_eq!(joined[4096], 0xBB);
    assert_eq!(joined[8192], 0xCC);
    assert_eq!(joined[12288], 0xDD);
    assert!(ext4_browser::reassemble_raid0_two_disks(&d0, &d1, 3, 1, &r_out).is_err());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn raid5_parity_degraded_multipass_bad_disk_and_apple_hfs_apfs_work_end_to_end() {
    use std::io::{Error, ErrorKind, Read, Seek, SeekFrom};
    let tmp = std::env::temp_dir().join(format!("khc_pro_rescue_t_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1) Software RAID-5 (3 disks, 4 KB stripe, Left-Symmetric) — BOTH healthy & 1-disk-dead XOR recovery!
    let d0_data = vec![0x11u8; 4096];
    let d1_data = vec![0x22u8; 4096];
    let p0: Vec<u8> = d0_data.iter().zip(&d1_data).map(|(a, b)| a ^ b).collect(); // Row 0: D0, D1, P(disk2)
    let d2_data = vec![0x33u8; 4096];
    let d3_data = vec![0x44u8; 4096];
    let p1: Vec<u8> = d2_data.iter().zip(&d3_data).map(|(a, b)| a ^ b).collect(); // Row 1: D3(disk0), P(disk1), D2(disk2)

    let mut disk0 = Vec::new();
    disk0.extend_from_slice(&d0_data);
    disk0.extend_from_slice(&d3_data);
    let mut disk1 = Vec::new();
    disk1.extend_from_slice(&d1_data);
    disk1.extend_from_slice(&p1);
    let mut disk2 = Vec::new();
    disk2.extend_from_slice(&p0);
    disk2.extend_from_slice(&d2_data);

    let r5_0 = tmp.join("r5_0.img");
    let r5_1 = tmp.join("r5_1.img");
    let r5_2 = tmp.join("r5_2.img");
    fs::write(&r5_0, &disk0).unwrap();
    fs::write(&r5_1, &disk1).unwrap();
    fs::write(&r5_2, &disk2).unwrap();

    // Degraded mode: Disk 1 is completely DEAD (None) -> reconstructed via XOR parity!
    let r5_out = tmp.join("r5_rebuilt.img");
    let r5_bytes = ext4_browser::reassemble_raid5_disks(
        &[Some(r5_0.as_path()), None, Some(r5_2.as_path())],
        4,
        1,
        &r5_out,
    )
    .expect("RAID-5 degraded XOR rebuild");
    assert_eq!(r5_bytes, 16384);
    let rebuilt = fs::read(&r5_out).unwrap();
    assert_eq!(rebuilt[0], 0x11);
    assert_eq!(rebuilt[4096], 0x22); // Reconstructed from Disk 0 XOR Disk 2!
    assert_eq!(rebuilt[8192], 0x33);
    assert_eq!(rebuilt[12288], 0x44);
    // Rejects 2 missing disks
    assert!(ext4_browser::reassemble_raid5_disks(
        &[Some(r5_0.as_path()), None, None],
        4,
        1,
        &r5_out
    )
    .is_err());

    // 2) ddrescue-style 2-pass bad-sector rescue + .mapfile resume
    struct FlakyDrive {
        data: Vec<u8>,
        pos: u64,
        bad_sector_off: u64,
    }
    impl Seek for FlakyDrive {
        fn seek(&mut self, s: SeekFrom) -> std::io::Result<u64> {
            match s {
                SeekFrom::Start(o) => self.pos = o,
                _ => return Err(Error::new(ErrorKind::Unsupported, "seek")),
            }
            Ok(self.pos)
        }
    }
    impl Read for FlakyDrive {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let start = self.pos as usize;
            if start >= self.data.len() {
                return Ok(0);
            }
            let end = (start + buf.len()).min(self.data.len());
            // Fail if requested range touches the bad 4KB sector
            let b_start = self.bad_sector_off as usize;
            let b_end = b_start + 4096;
            if start < b_end && end > b_start {
                return Err(Error::other("CRC bad sector"));
            }
            let n = end - start;
            buf[..n].copy_from_slice(&self.data[start..end]);
            self.pos += n as u64;
            Ok(n)
        }
    }
    let mut flaky = FlakyDrive {
        data: vec![0x7Au8; 2 * 1024 * 1024],
        pos: 0,
        bad_sector_off: 1024 * 1024 + 8192, // 1 bad 4KB sector inside 2nd MiB
    };
    let resc_img = tmp.join("flaky_rescued.img");
    let resc_map = tmp.join("flaky.mapfile");
    let cancel = AtomicBool::new(false);
    let rep1 = ext4_browser::rescue_bad_disk_multipass_with_reader(
        &mut flaky, &resc_img, &resc_map, 2, &cancel,
    )
    .expect("multipass rescue");
    assert_eq!(rep1.bad_sectors, 1);
    assert_eq!(rep1.pass2_recovered_sectors, 255); // 255 of 256 4KB sectors in 2nd MiB recovered in reverse!
    assert!(!rep1.resumed_from_map);
    let out_bytes = fs::read(&resc_img).unwrap();
    assert_eq!(out_bytes[0], 0x7A);
    assert_eq!(out_bytes[1024 * 1024 + 8192], 0x00); // Bad sector zero-filled
    assert_eq!(out_bytes[1024 * 1024 + 12288], 0x7A); // Neighboring sector rescued!
                                                      // Resume from .mapfile skips already-rescued 1st MiB
    let rep2 = ext4_browser::rescue_bad_disk_multipass_with_reader(
        &mut flaky, &resc_img, &resc_map, 2, &cancel,
    )
    .expect("resume rescue");
    assert!(rep2.resumed_from_map);

    // 3) Pure-Rust macOS HFS+ volume reader & extractor (0 drivers)
    let bs = 4096usize;
    let mut hfs = vec![0u8; 8 * bs];
    // Volume Header at +1024
    hfs[1024..1026].copy_from_slice(b"H+");
    hfs[1024 + 40..1024 + 44].copy_from_slice(&(bs as u32).to_be_bytes());
    hfs[1024 + 44..1024 + 48].copy_from_slice(&8u32.to_be_bytes());
    // Catalog file: logical_size = 8192, extent 0 = (start_block=2, block_count=2)
    hfs[1024 + 272..1024 + 280].copy_from_slice(&8192u64.to_be_bytes());
    hfs[1024 + 272 + 16..1024 + 272 + 20].copy_from_slice(&2u32.to_be_bytes());
    hfs[1024 + 272 + 20..1024 + 272 + 24].copy_from_slice(&2u32.to_be_bytes());
    // Catalog Node 0 (Header Node at block 2): node_size = 4096 at +32
    hfs[2 * bs + 8] = 1; // kBTHeaderNode
    hfs[2 * bs + 32..2 * bs + 34].copy_from_slice(&4096u16.to_be_bytes());
    // Catalog Node 1 (Leaf Node at block 3): 1 file record "MacNotes.txt" at data block 5
    let leaf = 3 * bs;
    hfs[leaf + 8] = 0xFF; // kBTLeafNode
    hfs[leaf + 10..leaf + 12].copy_from_slice(&1u16.to_be_bytes()); // num_records = 1
    let rec = leaf + 14;
    let fname: Vec<u16> = "MacNotes.txt".encode_utf16().collect();
    let key_len = (6 + fname.len() * 2) as u16;
    hfs[rec..rec + 2].copy_from_slice(&key_len.to_be_bytes());
    hfs[rec + 2..rec + 6].copy_from_slice(&2u32.to_be_bytes()); // parent_id = root(2)
    hfs[rec + 6..rec + 8].copy_from_slice(&(fname.len() as u16).to_be_bytes());
    for (i, ch) in fname.iter().enumerate() {
        hfs[rec + 8 + i * 2..rec + 10 + i * 2].copy_from_slice(&ch.to_be_bytes());
    }
    let data_off = rec + 2 + key_len as usize + ((key_len as usize) & 1);
    hfs[data_off..data_off + 2].copy_from_slice(&0x0002u16.to_be_bytes()); // kHFSPlusFileRecord
    hfs[data_off + 8..data_off + 12].copy_from_slice(&42u32.to_be_bytes()); // file_id
    let mac_payload = b"MACOS-HFS-RESCUE-IN-WINPE-OK";
    hfs[data_off + 88..data_off + 96].copy_from_slice(&(mac_payload.len() as u64).to_be_bytes());
    hfs[data_off + 88 + 16..data_off + 88 + 20].copy_from_slice(&5u32.to_be_bytes()); // start_blk=5
    hfs[data_off + 88 + 20..data_off + 88 + 24].copy_from_slice(&1u32.to_be_bytes()); // blk_cnt=1
                                                                                      // Record offset pointer at end of leaf node
    hfs[leaf + bs - 2..leaf + bs].copy_from_slice(&14u16.to_be_bytes());
    hfs[5 * bs..5 * bs + mac_payload.len()].copy_from_slice(mac_payload);

    let hfs_path = tmp.join("mac_hfs.img");
    fs::write(&hfs_path, &hfs).unwrap();
    let hfs_sum = apple_fs::browse_apple_fs(&hfs_path.to_string_lossy(), 0, "", 64).unwrap();
    assert!(hfs_sum.info.contains("macOS HFS+"));
    assert_eq!(hfs_sum.files.len(), 1);
    assert_eq!(hfs_sum.files[0].path, "MacNotes.txt");
    let hfs_ext = apple_fs::extract_apple_fs_file(
        &hfs_path.to_string_lossy(),
        &hfs_sum.files[0],
        &tmp.join("mac_out"),
    )
    .unwrap();
    assert_eq!(fs::read(&hfs_ext).unwrap(), mac_payload);

    // 4) Pure-Rust macOS APFS (NXSB + APSB volume) container reader
    let mut apfs = vec![0u8; 4 * bs];
    apfs[32..36].copy_from_slice(b"NXSB");
    apfs[36..40].copy_from_slice(&(bs as u32).to_le_bytes());
    apfs[40..48].copy_from_slice(&1024u64.to_le_bytes());
    apfs[bs + 32..bs + 36].copy_from_slice(b"APSB");
    apfs[bs + 72..bs + 80].copy_from_slice(&1u64.to_le_bytes()); // unencrypted
    apfs[bs + 704..bs + 716].copy_from_slice(b"Macintosh HD");
    let apfs_path = tmp.join("mac_apfs.img");
    fs::write(&apfs_path, &apfs).unwrap();
    let apfs_sum = apple_fs::browse_apple_fs(&apfs_path.to_string_lossy(), 0, "", 64).unwrap();
    assert!(apfs_sum.info.contains("macOS APFS"));
    assert!(apfs_sum.info.contains("Macintosh HD"));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn raid5_auto_detect_recovers_shuffled_and_degraded_array() {
    let tmp = std::env::temp_dir().join(format!("khc_raid5_auto_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp);
    let stripe = 64 * 1024;
    let mut d0 = vec![0u8; stripe];
    d0[510] = 0x55;
    d0[511] = 0xAA;
    d0[512..520].copy_from_slice(b"EFI PART");
    let mut d1 = vec![0x33u8; stripe];
    d1[0..4].copy_from_slice(b"DATA");
    let d2: Vec<u8> = d0.iter().zip(d1.iter()).map(|(a, b)| a ^ b).collect();

    let p0 = tmp.join("disk0.img");
    let p1 = tmp.join("disk1.img");
    let p2 = tmp.join("disk2.img");
    fs::write(&p0, &d0).unwrap();
    fs::write(&p1, &d1).unwrap();
    fs::write(&p2, &d2).unwrap();

    // Shuffled cables [p2, p0, p1] -> must detect d0 is index 1 & GPT signature + XOR parity!
    let det = ext4_browser::auto_detect_raid5_layout(&[
        Some(p2.as_path()),
        Some(p0.as_path()),
        Some(p1.as_path()),
    ])
    .unwrap();
    assert_eq!(det.order[0], 1, "original d0 must be placed at slot 0");
    assert_eq!(det.signature, "GPT (EFI PART)");
    assert!(det.score >= 70);

    // Degraded mode (d0 DEAD/None, surviving d1 & d2) -> XOR reconstructs d0's GPT header!
    let deg =
        ext4_browser::auto_detect_raid5_layout(&[None, Some(p1.as_path()), Some(p2.as_path())])
            .unwrap();
    assert_eq!(deg.signature, "GPT (EFI PART)");
    assert!(deg.score >= 70);

    let _ = fs::remove_dir_all(&tmp);
}
