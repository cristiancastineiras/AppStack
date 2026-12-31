use super::{
    folder,
    icons::{self, Icon, Spec},
    shell, ui,
    update::{self, Release},
};
use appstack::{model::*, storage::Store};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread,
};
use windows::Win32::{Foundation::*, UI::WindowsAndMessaging::PostMessageW};

pub enum Job {
    Save(Config),
    Import(PathBuf),
    Export(Config, PathBuf),
    Launch(Vec<Entry>),
    Shortcut(Group, bool),
    Synchronize(Config),
    EnsureBrand(Config),
    /// Makes Explorer drop its cached icons; queued after a Synchronize that rewrote them.
    RefreshIcons,
    Startup(bool),
    SendTo(bool),
    /// Lists a folder on disk for the popup whose window asked for it.
    Folder {
        popup: usize,
        entry: Entry,
    },
    /// Whether the user asked, so an automatic check stays quiet unless it finds something.
    CheckUpdate(bool),
    Update(Release),
    /// Refreshes the community styles cache; failures keep the previous copy silently.
    FetchStyles,
    Stop,
}

pub enum Completed {
    Saved,
    Imported(Result<Vec<Group>, String>),
    Exported(Result<(), String>),
    Shortcut(Result<PathBuf, String>),
    Icon {
        generation: u64,
        key: u64,
        result: Result<(Icon, PathBuf), String>,
    },
    Folder {
        popup: usize,
        entry: Entry,
        result: Result<Vec<Entry>, String>,
    },
    Error(String),
    Status(String),
    Release(bool, Result<Option<Release>, String>),
    /// The command that installs the downloaded update once AppStack has exited.
    Updated(Result<std::process::Command, String>),
}

pub struct Background {
    pub jobs: mpsc::Sender<Job>,
    pub icons: mpsc::Sender<(u64, Spec)>,
    pub completed: mpsc::Receiver<Completed>,
    worker: Option<thread::JoinHandle<()>>,
}

/// The group's current icon file for shortcuts, as `Synchronize` last wrote it.
pub fn group_icon(store: &Store, id: &str) -> Option<PathBuf> {
    group_icons(store, id).next()
}

fn group_icons(store: &Store, id: &str) -> impl Iterator<Item = PathBuf> {
    let prefix = format!("{id}-");
    std::fs::read_dir(store.root.join("group-icons"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|file| file.path())
        .filter(move |path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with(&prefix))
        })
}

/// Writes a group's shortcut icon under a name taken from its contents: Windows caches icons
/// by path, so a changed icon needs a new path to show. Older files of the group are left for
/// the caller to remove once no shortcut points at them.
fn write_group_icon(store: &Store, config: &Config, group: &Group) -> Option<PathBuf> {
    let spec = group_spec(config, group, 64, config.settings.grayscale_shortcuts);
    let (_, cached) = icons::load(&spec, &store.root.join("icon-cache")).ok()?;
    let path = store.root.join("group-icons").join(format!(
        "{}-{}",
        group.id,
        cached.file_name()?.to_string_lossy()
    ));
    std::fs::copy(&cached, &path).ok().map(|_| path)
}

fn deliver(sender: &mpsc::Sender<Completed>, owner: usize, result: Completed) {
    if sender.send(result).is_ok() {
        unsafe {
            let _ = PostMessageW(Some(HWND(owner as *mut _)), ui::ASYNC, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn group_spec(config: &Config, group: &Group, size: u32, grayscale: bool) -> Spec {
    let paths = if !group.appearance.grid_icon && !group.appearance.icon.is_empty() {
        vec![group.appearance.icon.clone()]
    } else {
        group
            .ordered_entries()
            .into_iter()
            .take(4)
            .map(|entry| {
                if !entry.icon.is_empty() {
                    entry.icon.clone()
                } else {
                    match &entry.target {
                        Target::Application(path) => path.clone(),
                        Target::Group(id) => config
                            .group(id)
                            .map(|group| group.appearance.icon.clone())
                            .unwrap_or_default(),
                    }
                }
            })
            .collect()
    };
    Spec {
        paths,
        composite: group.appearance.grid_icon,
        mosaic: group.appearance.grid_icon && group.appearance.mosaic_icon,
        stack: group.appearance.grid_icon && group.appearance.stack_icon,
        grayscale,
        thumbnail: false,
        size,
    }
}

pub fn entry_spec(config: &Config, entry: &Entry, size: u32) -> Spec {
    let single = |paths| Spec {
        paths,
        composite: false,
        mosaic: false,
        stack: false,
        grayscale: false,
        thumbnail: false,
        size,
    };
    if !entry.icon.is_empty() {
        return single(vec![entry.icon.clone()]);
    }
    match &entry.target {
        Target::Application(path) => Spec {
            // Only files listed from a folder on disk have no identifier.
            thumbnail: entry.id.is_empty(),
            ..single(vec![path.clone()])
        },
        Target::Group(id) => config
            .group(id)
            .map(|group| group_spec(config, group, size, false))
            .unwrap_or_else(|| single(Vec::new())),
    }
}

impl Background {
    pub fn new(owner: HWND, store: Store) -> Self {
        let owner = owner.0 as usize;
        let (jobs, receiver) = mpsc::channel();
        let (icons, icon_receiver) = mpsc::channel::<(u64, Spec)>();
        let (sender, completed) = mpsc::channel();
        let icon_receiver = Arc::new(Mutex::new(icon_receiver));
        for _ in 0..2 {
            let receiver = Arc::clone(&icon_receiver);
            let sender = sender.clone();
            let cache = store.root.join("icon-cache");
            thread::spawn(move || {
                let _apartment = shell::Apartment::new();
                loop {
                    let request = match receiver.lock() {
                        Ok(receiver) => receiver.recv(),
                        Err(_) => break,
                    };
                    let Ok((generation, spec)) = request else {
                        break;
                    };
                    let result = icons::load(&spec, &cache);
                    deliver(
                        &sender,
                        owner,
                        Completed::Icon {
                            generation,
                            key: spec.key(),
                            result,
                        },
                    );
                }
            });
        }
        let worker = thread::spawn(move || {
            let _apartment = shell::Apartment::new();
            while let Ok(job) = receiver.recv() {
                if matches!(&job, Job::EnsureBrand(_))
                    && std::fs::read_to_string(store.root.join("branding.version"))
                        .is_ok_and(|revision| revision == crate::LOGO_REVISION)
                {
                    icons::prune_cache(&store.root.join("icon-cache"));
                    continue;
                }
                let completed = match job {
                    Job::Save(config) => match store.save(&config) {
                        Ok(()) => Completed::Saved,
                        Err(error) => {
                            Completed::Error(format!("Could not save your changes: {error}"))
                        }
                    },
                    Job::Import(path) => Completed::Imported(store.import(&path)),
                    Job::Export(config, path) => Completed::Exported(store.export(&config, &path)),
                    Job::Launch(entries) => {
                        let errors: Vec<_> = entries
                            .iter()
                            .filter_map(|entry| shell::launch(entry).err())
                            .collect();
                        if errors.is_empty() {
                            Completed::Status(String::new())
                        } else {
                            Completed::Error(errors.join("\n"))
                        }
                    }
                    Job::Shortcut(group, desktop) => {
                        let icon = group_icon(&store, &group.id);
                        let result =
                            shell::shortcut(&store, &group, icon.as_deref()).and_then(|path| {
                                if desktop {
                                    let desktop = shell::desktop()?;
                                    let filename =
                                        path.file_name().ok_or("Shortcut has no name")?;
                                    let output = desktop.join(filename);
                                    // Asking again refreshes the group's own shortcut.
                                    if output.exists()
                                        && shell::link_group(&store, &output).as_deref()
                                            != Some(group.id.as_str())
                                    {
                                        return Err(
                                        "A shortcut with this name already exists on the desktop"
                                            .into(),
                                    );
                                    }
                                    std::fs::copy(&path, &output).map_err(shell::failure)?;
                                }
                                Ok(path)
                            });
                        Completed::Shortcut(result)
                    }
                    Job::Synchronize(config) | Job::EnsureBrand(config) => {
                        let _ = std::fs::create_dir_all(store.root.join("group-icons"));
                        let copies = shell::group_copies(&store);
                        let mut errors = Vec::new();
                        for group in &config.groups {
                            let icon = write_group_icon(&store, &config, group)
                                .or_else(|| group_icon(&store, &group.id));
                            match shell::shortcut(&store, group, icon.as_deref()) {
                                Ok(path) => shell::refresh_copies(
                                    &path,
                                    copies.get(&group.id).map_or(&[], Vec::as_slice),
                                ),
                                Err(error) => errors.push(error),
                            }
                            // Only now that every copy points at the current icon.
                            for old in group_icons(&store, &group.id) {
                                if Some(&old) != icon.as_ref() {
                                    let _ = std::fs::remove_file(old);
                                }
                            }
                            if let Err(error) = shell::update_jump_list(
                                &store,
                                group,
                                config.settings.launch_all_enabled,
                            ) {
                                errors.push(error);
                            }
                        }
                        icons::prune_cache(&store.root.join("icon-cache"));
                        if errors.is_empty() {
                            let _ = std::fs::write(
                                store.root.join("branding.version"),
                                crate::LOGO_REVISION,
                            );
                        }
                        Completed::Status(
                            errors
                                .first()
                                .map(|error| format!("Shell integration: {error}"))
                                .unwrap_or_default(),
                        )
                    }
                    Job::RefreshIcons => {
                        shell::refresh_icon_cache();
                        Completed::Status("Shortcuts and icons regenerated".into())
                    }
                    Job::Startup(enabled) => match shell::startup(&store, enabled) {
                        Ok(()) => Completed::Status(String::new()),
                        Err(error) => Completed::Error(error),
                    },
                    Job::SendTo(enabled) => match shell::send_to(&store, enabled) {
                        Ok(()) => Completed::Status(String::new()),
                        Err(error) => Completed::Error(error),
                    },
                    // A sleeping disk or an absent network share can take many seconds.
                    Job::Folder { popup, entry } => {
                        let sender = sender.clone();
                        thread::spawn(move || {
                            let result = match &entry.target {
                                Target::Application(path) => {
                                    folder::read(path.as_ref(), entry.newest_first)
                                }
                                Target::Group(_) => Err("Expected a folder".into()),
                            };
                            deliver(
                                &sender,
                                owner,
                                Completed::Folder {
                                    popup,
                                    entry,
                                    result,
                                },
                            )
                        });
                        continue;
                    }
                    // Network waits get their own thread so saves are never queued behind them.
                    Job::CheckUpdate(manual) => {
                        let sender = sender.clone();
                        thread::spawn(move || {
                            deliver(&sender, owner, Completed::Release(manual, update::latest()))
                        });
                        continue;
                    }
                    Job::FetchStyles => {
                        let root = store.root.clone();
                        thread::spawn(move || {
                            let _ = update::community_styles(&root);
                        });
                        continue;
                    }
                    Job::Update(release) => {
                        let (sender, root) = (sender.clone(), store.root.clone());
                        thread::spawn(move || {
                            deliver(
                                &sender,
                                owner,
                                Completed::Updated(update::prepare(&release, &root)),
                            )
                        });
                        continue;
                    }
                    Job::Stop => break,
                };
                deliver(&sender, owner, completed);
            }
        });
        Self {
            jobs,
            icons,
            completed,
            worker: Some(worker),
        }
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        let _ = self.jobs.send(Job::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
