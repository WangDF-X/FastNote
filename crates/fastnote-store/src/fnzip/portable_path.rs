use std::collections::BTreeMap;

use crate::data::DataError;
use crate::notes::names::NameKey;

use super::{invalid, limits};

pub(super) fn validate(path: &str, directory: bool) -> Result<NameKey, DataError> {
    if path.is_empty() || path.len() > limits::PATH_BYTES || path.starts_with('/') {
        return Err(invalid());
    }
    let body = if directory {
        path.strip_suffix('/').ok_or_else(invalid)?
    } else {
        path
    };
    for component in body.split('/') {
        if component == "." || component == ".." {
            return Err(invalid());
        }
        fastnote_core::domain::validate_note_name(component).map_err(|_| invalid())?;
    }
    Ok(NameKey(normalize(body)?))
}

#[cfg(windows)]
pub(super) fn normalize(value: &str) -> Result<String, DataError> {
    use windows::Win32::Globalization::{
        CompareStringOrdinal, NormalizationC, NormalizeString, CSTR_EQUAL,
    };
    let input: Vec<u16> = value.encode_utf16().collect();
    // SAFETY: 输入 slice 在同步调用期间有效；先查询长度，再分配受路径上限限制的输出。
    let length = unsafe { NormalizeString(NormalizationC, &input, None) };
    if length <= 0 {
        return Err(invalid());
    }
    let mut output = vec![0; length as usize];
    // SAFETY: 输出长度来自同一 API 对同一有效输入的查询，接口不保存借用。
    let written = unsafe { NormalizeString(NormalizationC, &input, Some(&mut output)) };
    if written <= 0 || written as usize > output.len() {
        return Err(invalid());
    }
    output.truncate(written as usize);
    // SAFETY: 确认 ordinal API 可用；比较失败保守拒绝，后续集合复用项目已有 ordinal 比较。
    if unsafe { CompareStringOrdinal(&output, &output, true) } != CSTR_EQUAL {
        return Err(invalid());
    }
    String::from_utf16(&output).map_err(|_| invalid())
}

#[cfg(not(windows))]
pub(super) fn normalize(_: &str) -> Result<String, DataError> {
    Err(invalid()) // v1 只验收 Windows，不用其它语言规则静默替代 ordinal/NFC。
}

#[derive(Default)]
pub(super) struct PathSet(BTreeMap<NameKey, bool>);

impl PathSet {
    pub fn insert(&mut self, path: &str, directory: bool) -> Result<(), DataError> {
        let key = validate(path, directory)?;
        if self.0.contains_key(&key) {
            return Err(invalid());
        }
        let mut prefix = String::new();
        let components: Vec<_> = key.0.split('/').collect();
        for component in components.iter().take(components.len().saturating_sub(1)) {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(component);
            if self.0.get(&NameKey(prefix.clone())) == Some(&false) {
                return Err(invalid());
            }
        }
        if !directory {
            let prefix = format!("{}/", key.0);
            if self
                .0
                .range(NameKey(prefix.clone())..)
                .next()
                .is_some_and(|(candidate, _)| {
                    let candidate_prefix = candidate
                        .0
                        .split('/')
                        .take(components.len())
                        .collect::<Vec<_>>()
                        .join("/");
                    candidate.0.split('/').count() > components.len()
                        && crate::notes::names::same_name(&format!("{candidate_prefix}/"), &prefix)
                })
            {
                return Err(invalid());
            }
        }
        self.0.insert(key, directory);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_path_rejects_traversal_reserved_nonportable_and_empty_components() {
        for path in [
            "",
            "../x",
            "/x",
            "C:/x",
            "//server/x",
            "a\\b",
            "a//b",
            "a/./b",
            "a/../b",
            "a/NUL.md",
            "a/trail.",
            "a/x ",
            "a/x\0",
            "a/x\n",
            "a/x?",
            "a/",
        ] {
            assert!(validate(path, false).is_err(), "{path:?}");
        }
        assert!(validate("notes/工作/记录.md", false).is_ok());
        assert!(validate("notes/工作/", true).is_ok());
        assert!(validate(&format!("notes/{}.md", "a".repeat(256)), false).is_err());
    }

    #[test]
    fn test_paths_reject_case_nfc_duplicates_and_file_directory_prefixes_in_both_orders() {
        for (left, right) in [
            ("notes/A.md", "notes/a.MD"),
            ("notes/é.md", "notes/e\u{301}.md"),
            ("notes/a", "notes/a/x.md"),
            ("notes/a/x.md", "notes/a"),
        ] {
            let mut paths = PathSet::default();
            paths.insert(left, false).unwrap();
            assert!(paths.insert(right, false).is_err());
        }
        let mut paths = PathSet::default();
        paths.insert("notes/", true).unwrap();
        paths.insert("notes/a.md", false).unwrap();
        assert!(paths.insert("notes/", true).is_err());
        assert!(paths.insert("notes", false).is_err());
    }

    #[test]
    fn test_archive_path_byte_limit_is_independent_from_component_utf16_limit() {
        let components = vec!["a".repeat(255); 16];
        let exact = format!("{}/", components.join("/"));
        assert_eq!(exact.len(), super::limits::PATH_BYTES);
        assert!(validate(&exact, true).is_ok());
        assert!(validate(&format!("{exact}a/"), true).is_err());
        let below = exact.replacen(&"a".repeat(255), &"a".repeat(254), 1);
        assert_eq!(below.len(), super::limits::PATH_BYTES - 1);
        assert!(validate(&below, true).is_ok());
    }
}
