use fastnote_store::data::DataTaskControl;

use super::support::*;

fn decode_hex(value: &str) -> Vec<u8> {
    let compact = value.split_whitespace().collect::<String>();
    let (pairs, remainder) = compact.as_bytes().as_chunks::<2>();
    assert!(remainder.is_empty());
    pairs
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn test_fixed_foreign_store_and_deflate_v1_fixtures_preserve_utf8_paths_and_markdown() {
    for (fixture, expected_size) in [
        (include_str!("../fixtures/fnzip/v1-store.hex"), 1990),
        (include_str!("../fixtures/fnzip/v1-deflate.hex"), 1574),
    ] {
        let mut target = Fixture::new();
        let path = target.root.path().join("fixed.fnzip");
        let bytes = decode_hex(fixture);
        assert_eq!(bytes.len(), expected_size);
        std::fs::write(&path, &bytes).unwrap();
        let prepared = target
            .store
            .prepare_import(&path, processor, &mut DataTaskControl::silent())
            .unwrap();
        assert_eq!(prepared.info.counts.notes, 1);
        assert_eq!(prepared.info.counts.note_folders, 1);
        assert_eq!(prepared.info.entries, 11);
        let built = target
            .store
            .build_import(prepared, now(), processor, &mut DataTaskControl::silent())
            .unwrap();
        let connection = rusqlite::Connection::open(&built).unwrap();
        let actual: (String, String, String) = connection.query_row("SELECT n.name,n.content,f.name FROM notes n JOIN note_folders f ON f.id=n.folder_id", [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).unwrap();
        assert_eq!(
            actual,
            (
                "固定样例".into(),
                "# 固定样例\r\n\n**逐字** `源码`\n尾部  ".into(),
                "工作".into()
            )
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        drop(connection);
        built.close().unwrap();
        assert!(temporary(target.root.path()).is_empty());
    }
}
