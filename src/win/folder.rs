//! Folders on disk shown inside a popup, as a stack of what they hold right now.

use appstack::{model::*, search};
use std::{os::windows::fs::MetadataExt, path::Path, time::SystemTime};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM,
};

/// More than anyone looks through in a popup; the rest is a click away in Explorer.
const MOST: usize = 1000;

/// What a folder holds, as entries to launch: subfolders first by name, or the latest first.
/// Hidden and system files stay out, as Explorer leaves them by default.
pub fn read(path: &Path, newest_first: bool) -> Result<Vec<Entry>, String> {
    let mut items = Vec::new();
    for file in std::fs::read_dir(path).map_err(|error| error.to_string())? {
        // Entries can vanish or be unreadable while listing; the others still show.
        let Some((file, metadata)) = file.ok().and_then(|file| {
            let metadata = file.metadata().ok()?;
            Some((file, metadata))
        }) else {
            continue;
        };
        let attributes = metadata.file_attributes();
        if attributes & (FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0) != 0 {
            continue;
        }
        let folder = attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
        let changed = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let name = file.file_name().to_string_lossy().into_owned();
        items.push((folder, changed, name));
    }
    if newest_first {
        items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| search::natural(&a.2, &b.2)));
    } else {
        items.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| search::natural(&a.2, &b.2)));
    }
    items.truncate(MOST);
    Ok(items
        .into_iter()
        .map(|(folder, _, name)| Entry {
            // Entries read from disk are never saved, so they need no identifier.
            id: String::new(),
            target: Target::Application(path.join(&name).to_string_lossy().into_owned()),
            name: shown_name(name),
            show_contents: folder,
            newest_first,
            ..Entry::default()
        })
        .collect())
}

/// Shortcuts never show their extension, as in Explorer.
fn shown_name(name: String) -> String {
    match name.rsplit_once('.') {
        Some((stem, extension))
            if !stem.is_empty()
                && ["lnk", "url"]
                    .iter()
                    .any(|hidden| extension.eq_ignore_ascii_case(hidden)) =>
        {
            stem.into()
        }
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn folders_list_visible_items_by_name_or_latest_first() {
        let root = std::env::temp_dir().join(format!("AppStack folder test {}", new_id()));
        std::fs::create_dir_all(root.join("Zeta")).unwrap();
        for (age, name) in ["page 10.txt", "page 9.txt", "App.lnk", "desktop.ini"]
            .into_iter()
            .enumerate()
        {
            let file = std::fs::File::create(root.join(name)).unwrap();
            let changed = SystemTime::now() + Duration::from_secs(3600 - age as u64 * 60);
            file.set_modified(changed).unwrap();
        }
        let hidden = super::super::shell::wide(root.join("desktop.ini"));
        unsafe {
            windows::Win32::Storage::FileSystem::SetFileAttributesW(
                windows::core::PCWSTR(hidden.as_ptr()),
                FILE_ATTRIBUTE_HIDDEN,
            )
            .unwrap();
        }
        let names = |newest_first| -> Vec<String> {
            let items = read(&root, newest_first).unwrap();
            items.into_iter().map(|entry| entry.name).collect()
        };
        assert_eq!(names(false), ["Zeta", "App", "page 9.txt", "page 10.txt"]);
        assert_eq!(names(true), ["page 10.txt", "page 9.txt", "App", "Zeta"]);
        let items = read(&root, false).unwrap();
        assert!(items[0].show_contents && !items[1].show_contents);
        assert_eq!(
            items[1].target,
            Target::Application(root.join("App.lnk").to_string_lossy().into_owned())
        );
        std::fs::remove_dir_all(&root).unwrap();
        assert!(read(&root, false).is_err());
    }
}
