use contracts::{DiskService, ErrorCode, PhotoService};
use system::{parse_df_k, parse_diskutil_info, parse_mdls_lines, parse_sips, SystemManager};

#[test]
fn parses_system_command_output() {
    let df = "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/disk3s1 1000000 400000 600000 40% /\n/dev/disk3s5 2000000 1000000 1000000 50% /System/Volumes/Data\ndevfs 100 0 100 0% /dev\n//nas/share 500 100 400 20% /Volumes/share\n";
    let rows = parse_df_k(df);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].1, "/");
    assert_eq!(rows[1].1, "/Volumes/share");

    let info = parse_diskutil_info("   Volume Name:              Macintosh HD\n   File System Personality:  APFS\n   Device Node:              /dev/disk3s1s1\n   Volume UUID:              ABC-123\n   Internal:                 Yes\n   Ejectable:                No\n");
    assert_eq!(info.name.as_deref(), Some("Macintosh HD"));
    assert_eq!(info.format.as_deref(), Some("apfs"));
    assert_eq!(info.internal, Some(true));

    let image = parse_diskutil_info(
        "   Volume Name:               TestImg\n   Device Node:               /dev/disk15s1\n   File System Personality:   APFS\n   Protocol:                  Disk Image\n   Volume Read-Only:          Yes (read-only mount flag set)\n   Device Location:           External\n   Removable Media:           Removable\n   Media Removal:             Software-Activated\n",
    );
    assert_eq!(image.name.as_deref(), Some("TestImg"));
    assert_eq!(image.internal, Some(false));
    assert_eq!(image.virtual_disk, Some(true));
    assert_eq!(image.ejectable, Some(true));
    assert_eq!(image.read_only, Some(true));

    let root = parse_diskutil_info(
        "   Device Node:               /dev/disk3s1s1\n   Protocol:                  Apple Fabric\n   Volume Read-Only:          Yes\n   Device Location:           Internal\n   Removable Media:           Fixed\n",
    );
    assert_eq!(root.internal, Some(true));
    assert_eq!(root.virtual_disk, None);
    assert_eq!(root.ejectable, None);
    assert_eq!(root.read_only, Some(true));

    let (w, h, c) =
        parse_sips("pixelWidth: 640\npixelHeight: 480\ncreation: 2024:01:02 03:04:05\n");
    assert_eq!((w, h), (Some(640), Some(480)));
    assert_eq!(c.as_deref(), Some("2024:01:02 03:04:05"));
    assert_eq!(
        parse_mdls_lines("31.2304\n121.4737\n"),
        (Some(31.2304), Some(121.4737))
    );
    assert_eq!(parse_mdls_lines("null\nnull\n"), (None, None));
}

#[test]
fn disk_list_contains_root_and_rejects_ejecting_root() {
    let manager = SystemManager::new();
    let disks = manager.list_disks().unwrap();
    assert!(disks.iter().any(|d| d.path == "/"));
    assert_eq!(manager.eject("/").unwrap_err().code, ErrorCode::InvalidPath);
}

#[test]
fn reads_image_metadata_and_folder_cover() {
    let dir = std::env::temp_dir().join(format!("finder-rust-system-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // 1x1 透明 PNG
    let png: &[u8] = &[
        0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0,
        0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 13, b'I', b'D', b'A',
        b'T', 0x78, 0x9c, 0x62, 0, 0, 0, 2, 0, 1, 0x0f, 0x5e, 0x01, 0x8b, 0, 0, 0, 0, b'I', b'E',
        b'N', b'D', 0xae, 0x42, 0x60, 0x82,
    ];
    let input = dir.join("in.png");
    std::fs::write(&input, png).unwrap();
    let manager = SystemManager::new();
    let meta = manager.metadata(&input.to_string_lossy()).unwrap();
    assert_eq!((meta.width, meta.height), (Some(1), Some(1)));
    let cover = manager
        .folder_cover(&dir.to_string_lossy())
        .unwrap()
        .unwrap();
    assert!(cover.path.ends_with(".png"));
    let _ = std::fs::remove_dir_all(&dir);
}
