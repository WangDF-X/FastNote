use std::collections::{BTreeSet, HashMap, VecDeque};

use crate::data::{DataError, DataTaskControl};
use crate::notes::names::NameKey;

use super::archive::{FnzipArchiveReader, PayloadKind};
use super::format::{Manifest, JSON_PATHS};
use super::{invalid, portable_path};

fn virtual_tree(manifest: &Manifest, control: &mut DataTaskControl) -> Result<(), DataError> {
    let folders: HashMap<_, _> = manifest
        .note_folders
        .iter()
        .map(|folder| (folder.id.as_str(), folder))
        .collect();
    if folders.len() != manifest.note_folders.len() {
        return Err(invalid());
    }
    let mut names = HashMap::<Option<&str>, BTreeSet<NameKey>>::new();
    for (entity, id, parent, name) in manifest
        .note_folders
        .iter()
        .map(|folder| {
            (
                "小记目录",
                &folder.id,
                folder.parent_id.as_deref(),
                &folder.name,
            )
        })
        .chain(
            manifest
                .notes
                .iter()
                .map(|note| ("小记", &note.id, note.folder_id.as_deref(), &note.name)),
        )
    {
        control.check()?;
        super::validate::id(id).map_err(|error| error.at(entity, id))?;
        fastnote_core::domain::validate_note_name(name).map_err(|_| invalid().at(entity, id))?;
        if !names
            .entry(parent)
            .or_default()
            .insert(NameKey(name.clone()))
        {
            return Err(invalid().at(entity, id));
        }
        let mut cursor = parent;
        let mut depth = 1;
        while let Some(parent) = cursor {
            depth += 1;
            if depth > fastnote_core::domain::MAX_NOTE_TREE_DEPTH {
                return Err(invalid().at(entity, id));
            }
            cursor = folders
                .get(parent)
                .ok_or_else(invalid)?
                .parent_id
                .as_deref();
        }
    }
    Ok(())
}

fn trim_units(value: &str, maximum: usize) -> String {
    let mut remaining = maximum;
    value
        .chars()
        .take_while(|ch| {
            if ch.len_utf16() > remaining {
                return false;
            }
            remaining -= ch.len_utf16();
            true
        })
        .collect::<String>()
        .trim_end_matches([' ', '.'])
        .to_owned()
}

fn unique_component(
    parent: &str,
    name: &str,
    id: &str,
    file: bool,
    used: &mut BTreeSet<NameKey>,
) -> Result<String, DataError> {
    let base = if file && name.to_ascii_lowercase().ends_with(".md") {
        &name[..name.len() - 3]
    } else {
        name
    };
    let extension = if file { ".md" } else { "" };
    let plain = format!("{base}{extension}");
    if fastnote_core::domain::validate_note_name(&plain).is_ok()
        && used.insert(NameKey(portable_path::normalize(&format!(
            "{parent}{plain}"
        ))?))
    {
        return Ok(plain);
    }
    let compact = id.replace('-', "");
    for suffix in [compact.get(20..).ok_or_else(invalid)?, compact.as_str()] {
        let suffix = format!("~{suffix}{extension}");
        let prefix = trim_units(base, 255 - suffix.encode_utf16().count());
        let candidate = format!("{prefix}{suffix}");
        if used.insert(NameKey(portable_path::normalize(&format!(
            "{parent}{candidate}"
        ))?)) {
            return Ok(candidate);
        }
    }
    Err(invalid())
}

pub(super) fn assign(
    manifest: &mut Manifest,
    control: &mut DataTaskControl,
) -> Result<(), DataError> {
    virtual_tree(manifest, control)?;
    let index: HashMap<_, _> = manifest
        .note_folders
        .iter()
        .enumerate()
        .map(|(number, folder)| (folder.id.clone(), number))
        .collect();
    let mut children = vec![Vec::new(); manifest.note_folders.len()];
    let mut queue = VecDeque::new();
    for (number, folder) in manifest.note_folders.iter().enumerate() {
        control.check()?;
        if let Some(parent) = &folder.parent_id {
            children[*index.get(parent).ok_or_else(invalid)?].push(number);
        } else {
            queue.push_back(number);
        }
    }
    let mut used = BTreeSet::new();
    let mut count = 0;
    while let Some(number) = queue.pop_front() {
        control.check()?;
        count += 1;
        let folder = &manifest.note_folders[number];
        let parent = folder
            .parent_id
            .as_ref()
            .map(|id| manifest.note_folders[index[id]].path.as_str())
            .unwrap_or("notes/");
        let component = unique_component(parent, &folder.name, &folder.id, false, &mut used)?;
        manifest.note_folders[number].path = format!("{parent}{component}/");
        queue.extend(children[number].iter().copied());
    }
    if count != manifest.note_folders.len() {
        return Err(invalid());
    }
    for note in &mut manifest.notes {
        control.check()?;
        let parent = note
            .folder_id
            .as_ref()
            .map(|id| manifest.note_folders[index[id]].path.as_str())
            .unwrap_or("notes/");
        let component = unique_component(parent, &note.name, &note.id, true, &mut used)?;
        note.path = format!("{parent}{component}");
    }
    for journal in &mut manifest.journals {
        control.check()?;
        let date = super::validate::date(&journal.entry_date)?;
        journal.path = format!("journals/{}/{date}.md", date.format("%Y"));
    }
    for attachment in &mut manifest.attachments {
        control.check()?;
        super::validate::id(&attachment.id)?;
        let date = super::validate::date(&attachment.entry_date)?;
        let media =
            fastnote_core::ImageMediaType::parse(&attachment.media_type).ok_or_else(invalid)?;
        attachment.path = format!(
            "journals/{}/{date}.assets/{}.{}",
            date.format("%Y"),
            attachment.id,
            media.extension()
        );
    }
    Ok(())
}

fn child(path: &str, parent: &str, directory: bool) -> Result<(), DataError> {
    portable_path::validate(path, directory)?;
    let suffix = path.strip_prefix(parent).ok_or_else(invalid)?;
    let suffix = if directory {
        suffix.strip_suffix('/').ok_or_else(invalid)?
    } else {
        suffix
    };
    if suffix.is_empty() || suffix.contains('/') {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn validate(
    manifest: &Manifest,
    control: &mut DataTaskControl,
) -> Result<(), DataError> {
    virtual_tree(manifest, control)?;
    let folders: HashMap<_, _> = manifest
        .note_folders
        .iter()
        .map(|folder| (folder.id.as_str(), folder.path.as_str()))
        .collect();
    for folder in &manifest.note_folders {
        control.check()?;
        let parent = folder
            .parent_id
            .as_deref()
            .map(|id| folders.get(id).copied().ok_or_else(invalid))
            .transpose()?
            .unwrap_or("notes/");
        child(&folder.path, parent, true).map_err(|error| error.at("小记目录", &folder.id))?;
        super::validate::times(&folder.created_at, &folder.updated_at)
            .map_err(|error| error.at("小记目录", &folder.id))?;
    }
    for note in &manifest.notes {
        control.check()?;
        let parent = note
            .folder_id
            .as_deref()
            .map(|id| folders.get(id).copied().ok_or_else(invalid))
            .transpose()?
            .unwrap_or("notes/");
        child(&note.path, parent, false).map_err(|error| error.at("小记", &note.id))?;
        if !note.path.ends_with(".md") {
            return Err(invalid());
        }
    }
    for journal in &manifest.journals {
        control.check()?;
        let date = super::validate::date(&journal.entry_date)?;
        if journal.path != format!("journals/{}/{date}.md", date.format("%Y")) {
            return Err(invalid());
        }
    }
    for attachment in &manifest.attachments {
        control.check()?;
        let date = super::validate::date(&attachment.entry_date)?;
        let prefix = format!(
            "journals/{}/{date}.assets/{}",
            date.format("%Y"),
            attachment.id
        );
        let suffix = attachment.path.strip_prefix(&prefix).ok_or_else(invalid)?;
        let valid = match attachment.media_type.as_str() {
            "image/png" => suffix == ".png",
            "image/jpeg" => matches!(suffix, ".jpg" | ".jpeg"),
            _ => false,
        };
        if !valid {
            return Err(invalid());
        }
    }
    let mut paths = super::portable_path::PathSet::default();
    let (files, directories) = expected(manifest, control)?;
    for directory in directories {
        control.check()?;
        paths.insert(&directory, true)?;
    }
    for file in files {
        control.check()?;
        paths.insert(&file, false)?;
    }
    Ok(())
}

pub(super) fn expected(
    manifest: &Manifest,
    control: &mut DataTaskControl,
) -> Result<(BTreeSet<String>, BTreeSet<String>), DataError> {
    let mut files: BTreeSet<_> = JSON_PATHS.iter().map(|path| path.to_string()).collect();
    for path in manifest
        .notes
        .iter()
        .map(|note| &note.path)
        .chain(manifest.journals.iter().map(|journal| &journal.path))
        .chain(
            manifest
                .attachments
                .iter()
                .map(|attachment| &attachment.path),
        )
    {
        control.check()?;
        if !files.insert(path.clone()) {
            return Err(invalid());
        }
    }
    let mut directories: BTreeSet<_> = ["data/", "notes/", "journals/"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    for path in files
        .iter()
        .chain(manifest.note_folders.iter().map(|folder| &folder.path))
    {
        control.check()?;
        for (index, _) in path.match_indices('/') {
            directories.insert(path[..index + 1].to_owned());
        }
    }
    Ok((files, directories))
}

pub(super) fn whitelist(
    archive: &FnzipArchiveReader,
    manifest: &Manifest,
    control: &mut DataTaskControl,
) -> Result<(), DataError> {
    let (files, directories) = expected(manifest, control)?;
    for file in &files {
        control.check()?;
        archive.file(file)?;
    }
    for (path, entry) in &archive.entries {
        control.check()?;
        if if entry.kind == PayloadKind::Directory {
            !directories.contains(path)
        } else {
            !files.contains(path)
        } {
            return Err(invalid());
        }
    }
    Ok(())
}
