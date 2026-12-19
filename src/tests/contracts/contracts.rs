use contracts::{AppError, ErrorCode, FolderStyle, IconDescriptor};

#[test]
fn io_not_found_maps_to_not_found() {
    let err = std::io::Error::new(std::io::ErrorKind::NotFound, "missing");
    assert_eq!(AppError::from(err).code, ErrorCode::NotFound);
}

#[test]
fn vector_variants_are_not_bitmap() {
    assert!(!IconDescriptor::fallback().is_bitmap());
    assert!(!IconDescriptor::Folder {
        style: FolderStyle::Default,
        cover: None,
    }
    .is_bitmap());
    assert!(IconDescriptor::Folder {
        style: FolderStyle::Frosted,
        cover: None,
    }
    .is_bitmap());
}
