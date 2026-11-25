use super::*;

#[test]
fn test_encryption_masked_and_unknown_compression_flags_are_rejected() {
    let bytes = archive(&[(b"manifest.json", b"{}", false)]);
    for flag in [1u16, 0x40, 0x2000, 0x20, 0x1000] {
        let mut corrupt = bytes.clone();
        let cd = central(&corrupt);
        let flags = 8 | flag;
        corrupt[6..8].copy_from_slice(&flags.to_le_bytes());
        corrupt[cd + 8..cd + 10].copy_from_slice(&flags.to_le_bytes());
        with_reader(&corrupt, |reader| assert!(reader.is_err()));
    }
    let mut corrupt = bytes;
    let cd = central(&corrupt);
    corrupt[8..10].copy_from_slice(&12u16.to_le_bytes());
    corrupt[cd + 10..cd + 12].copy_from_slice(&12u16.to_le_bytes());
    with_reader(&corrupt, |reader| assert!(reader.is_err()));
}

#[test]
fn test_special_files_symlinks_and_windows_reparse_attributes_are_rejected() {
    let bytes = archive(&[(b"manifest.json", b"{}", false)]);
    for attributes in [
        0o120644u32 << 16,
        0o010644 << 16,
        0o020644 << 16,
        0o060644 << 16,
        0o140644 << 16,
        0x400,
        0x40,
    ] {
        let mut corrupt = bytes.clone();
        let cd = central(&corrupt);
        corrupt[cd + 4..cd + 6].copy_from_slice(&0x0314u16.to_le_bytes());
        corrupt[cd + 38..cd + 42].copy_from_slice(&attributes.to_le_bytes());
        with_reader(&corrupt, |reader| assert!(reader.is_err()));
    }
}

#[test]
fn test_multivolume_eocd_entry_disks_and_declared_count_mismatches_are_rejected() {
    let bytes = archive(&[(b"manifest.json", b"{}", false)]);
    for offset in [
        eocd(&bytes) + 4,
        eocd(&bytes) + 6,
        eocd(&bytes) + 8,
        central(&bytes) + 34,
    ] {
        let mut corrupt = bytes.clone();
        corrupt[offset] ^= 1;
        with_reader(&corrupt, |reader| assert!(reader.is_err()));
    }
    let mut corrupt = bytes;
    let tail = eocd(&corrupt);
    corrupt[tail + 8..tail + 10].copy_from_slice(&2u16.to_le_bytes());
    corrupt[tail + 10..tail + 12].copy_from_slice(&2u16.to_le_bytes());
    with_reader(&corrupt, |reader| assert!(reader.is_err()));
}

#[test]
fn test_local_name_method_descriptor_flags_and_descriptor_sizes_must_agree() {
    let bytes = archive(&[(b"manifest.json", b"{}", false)]);
    for offset in [30usize, 8, 6, central(&bytes) - 4] {
        let mut corrupt = bytes.clone();
        corrupt[offset] ^= 1;
        with_reader(&corrupt, |reader| assert!(reader.is_err()));
    }
}

#[test]
fn test_prefixed_suffixed_truncated_and_false_directory_ranges_are_rejected() {
    let bytes = archive(&[(b"manifest.json", b"{}", false)]);
    for corrupt in [
        [b"prefix".as_slice(), &bytes].concat(),
        [&bytes, b"suffix".as_slice()].concat(),
        bytes[..bytes.len() - 1].to_vec(),
        b"not a zip".to_vec(),
    ] {
        with_reader(&corrupt, |reader| assert!(reader.is_err()));
    }
    for offset in [eocd(&bytes) + 12, eocd(&bytes) + 16] {
        let mut corrupt = bytes.clone();
        corrupt[offset] ^= 1;
        with_reader(&corrupt, |reader| assert!(reader.is_err()));
    }
}

#[test]
fn test_local_header_alias_and_overlapping_compressed_ranges_are_rejected() {
    let mut bytes = archive(&[
        (b"manifest.json", b"{}", false),
        (b"data/tasks.json", b"[]", false),
    ]);
    let cd = bytes
        .windows(4)
        .rposition(|signature| signature == b"PK\x01\x02")
        .unwrap();
    bytes[cd + 42..cd + 46].copy_from_slice(&0u32.to_le_bytes());
    with_reader(&bytes, |reader| assert!(reader.is_err()));
}

fn with_extra(local: bool, fields: &[u8]) -> Vec<u8> {
    let mut bytes = archive(&[(b"manifest.json", b"{}", false)]);
    let cd = central(&bytes);
    let position = if local {
        30 + "manifest.json".len()
    } else {
        cd + 46 + "manifest.json".len()
    };
    drop(bytes.splice(position..position, fields.iter().copied()));
    let tail = eocd(&bytes);
    let length = u16::try_from(fields.len()).unwrap();
    if local {
        bytes[28..30].copy_from_slice(&length.to_le_bytes());
        bytes[tail + 16..tail + 20]
            .copy_from_slice(&(u32::try_from(cd + fields.len()).unwrap()).to_le_bytes());
    } else {
        bytes[cd + 30..cd + 32].copy_from_slice(&length.to_le_bytes());
        let size = u32::from_le_bytes(bytes[tail + 12..tail + 16].try_into().unwrap());
        bytes[tail + 12..tail + 16].copy_from_slice(&(size + u32::from(length)).to_le_bytes());
    }
    bytes
}

#[test]
fn test_local_and_central_extra_fields_reject_encryption_duplicates_and_incomplete_lengths() {
    use rawzip::extra_fields::ExtraFieldId;
    for local in [false, true] {
        for id in [
            ExtraFieldId::AES,
            ExtraFieldId::STRONG_ENCRYPTION_HEADER,
            ExtraFieldId::PKCS7_ENCRYPTION_RECIPIENT_CERT_LIST,
            ExtraFieldId::FILE_STREAM_AND_FORK_DESCRIPTORS,
            ExtraFieldId::PATCH_DESCRIPTOR,
        ] {
            let mut extra = id.as_u16().to_le_bytes().to_vec();
            extra.extend_from_slice(&0u16.to_le_bytes());
            with_reader(
                &with_extra(local, &extra),
                |reader| assert!(reader.is_err()),
            );
        }
        for fields in [
            vec![0xf0, 0xee, 0, 0, 0xf0, 0xee, 0, 0],
            vec![0xf0, 0xee, 10, 0],
        ] {
            with_reader(&with_extra(local, &fields), |reader| {
                assert!(reader.is_err())
            });
        }
        with_reader(&with_extra(local, &[0xf0, 0xee, 0, 0]), |reader| {
            assert!(reader.is_ok())
        });
    }
}
