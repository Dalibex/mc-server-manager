//! Backups of the world of a server, in `.zip` files.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::{
    files,
    properties::{is_safe, safe_world as world_name},
};
use serde::Serialize;

use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

/// What a backup contains besides the world.
const SETTINGS: [&str; 13] = [
    "config",
    "defaultconfigs",
    "datapacks",
    "server.properties",
    "user_jvm_args.txt",
    "whitelist.json",
    "ops.json",
    "banned-players.json",
    "banned-ips.json",
    // Before 1.7.6
    "white-list.txt",
    "ops.txt",
    "banned-players.txt",
    "banned-ips.txt",
];
/// The running server locks this file, and creates it again when it is missing.
const LOCK_FILE: &str = "session.lock";
/// From this size, an entry uses the format without the limit of 4 GB. It leaves room for data
/// that grows when it is compressed.
const LARGE_FILE: u64 = 2 << 30;
const BUFFER: usize = 256 * 1024;

/// The temporary folder of a restore, inside the folder of the server. These are its contents:
///
/// - `new`: the world from the backup.
/// - `plan`: the names that `Plan` holds.
/// - `old`: the replaced world. While it exists, the restore is not finished.
/// - `done`: the new name of `old` when the restore finishes. The app can delete it.
const RESTORE_FOLDER: &str = ".mcsm-restore";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    pub path: PathBuf,
    pub file_name: String,
    /// In bytes.
    pub size: u64,
    /// In seconds since 1970.
    pub modified: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub stage: Stage,
    pub done_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    Copying,
    /// The app reads the whole backup.
    Checking,
}

/// A backup that the app has read again in full, but that does not have its final name yet. It
/// disappears unless somebody keeps it.
#[derive(Debug)]
pub struct Draft {
    partial: PathBuf,
    target: PathBuf,
    file_name: String,
    is_kept: bool,
}

impl Draft {
    /// Gives the backup its final name. Call it only when nobody has written in the world during
    /// the copy.
    pub fn keep(mut self) -> io::Result<Backup> {
        refuse_existing(&self.target)?;
        rename(&self.partial, &self.target)?;
        self.is_kept = true;
        if let Some(backups) = self.target.parent() {
            sync_folder(backups)?;
        }
        let metadata = fs::metadata(&self.target).map_err(at(&self.target))?;
        describe(self.target.clone(), self.file_name.clone(), &metadata)
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        if !self.is_kept {
            let _ = fs::remove_file(&self.partial);
        }
    }
}

/// Writes a backup and reads it again in full.
///
/// `data` is the folder with `server.properties` and the world, and `world` is the value of
/// `level-name`. A running server must not save while this function works.
pub fn draft(
    data: &Path,
    world: &str,
    backups: &Path,
    file_name: &str,
    progress: &mut dyn FnMut(Progress),
) -> io::Result<Draft> {
    draft_of(data, world, backups, file_name, progress, Needs::Level)
}

/// The same for a world that is about to be replaced. It can be damaged, and the user may still want
/// to rescue something of it.
pub fn draft_of_any(
    data: &Path,
    world: &str,
    backups: &Path,
    file_name: &str,
    progress: &mut dyn FnMut(Progress),
) -> io::Result<Draft> {
    draft_of(data, world, backups, file_name, progress, Needs::Nothing)
}

/// What a backup must contain to count.
#[derive(Clone, Copy, PartialEq)]
enum Needs {
    /// `level.dat`, or the copy of it that the game keeps and also reads. Between the two, a power
    /// cut leaves only the second one.
    Level,
    Nothing,
}

const LEVELS: [&str; 2] = ["level.dat", "level.dat_old"];

fn draft_of(
    data: &Path,
    world: &str,
    backups: &Path,
    file_name: &str,
    progress: &mut dyn FnMut(Progress),
    needs: Needs,
) -> io::Result<Draft> {
    let world = world_name(world)?;
    if !is_safe(file_name) || file_name.contains('/') || !is_zip(Path::new(file_name)) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("\"{file_name}\" is not a valid name for a backup"),
        ));
    }
    let restore = data.join(RESTORE_FOLDER);
    if exists(&restore.join("old"))? {
        return Err(io::Error::other(format!(
            "{}: a restore did not finish, so the world is not complete",
            restore.display()
        )));
    }
    let [level, old_level] = LEVELS.map(|name| data.join(&world).join(name));
    if needs == Needs::Level && !exists(&old_level)? {
        fs::metadata(&level).map_err(at(&level))?;
    }
    let target = backups.join(file_name);
    refuse_existing(&target)?;
    let mut items = Vec::new();
    for name in world_folders(&world).iter().map(String::as_str) {
        collect(data, name.to_owned(), &mut items)?;
    }
    for name in SETTINGS {
        collect(data, name.to_owned(), &mut items)?;
    }

    fs::create_dir_all(backups).map_err(at(backups))?;
    let partial = backups.join(format!("{file_name}.partial"));
    // Fails if another backup with this name is in progress
    let file = File::options()
        .write(true)
        .create_new(true)
        .open(&partial)
        .map_err(at(&partial))?;
    // From here on, an error deletes the file
    let draft = Draft {
        partial,
        target,
        file_name: file_name.to_owned(),
        is_kept: false,
    };
    let partial = &draft.partial;
    write(file, partial, &items, progress)?;
    check(&mut open(partial)?, partial, &world, progress, needs)?;
    Ok(draft)
}

#[cfg(test)]
fn create(
    data: &Path,
    world: &str,
    backups: &Path,
    file_name: &str,
    progress: &mut dyn FnMut(Progress),
) -> io::Result<Backup> {
    draft(data, world, backups, file_name, progress)?.keep()
}

/// Reads every byte of a backup, and checks that it contains the world.
#[cfg(test)]
fn verify(file: &Path, world: &str) -> io::Result<()> {
    let world = world_name(world)?;
    check(&mut open(file)?, file, &world, &mut |_| {}, Needs::Level)
}

/// The size and the date of each file of a world. Two equal ones mean that nobody wrote in it.
#[derive(Debug, PartialEq, Eq)]
pub struct Snapshot(BTreeMap<PathBuf, (u64, SystemTime)>);

impl Snapshot {
    /// It also looks at `session.lock`, which the game writes when it opens the world.
    pub fn of(data: &Path, world: &str) -> io::Result<Self> {
        fn add(path: PathBuf, files: &mut BTreeMap<PathBuf, (u64, SystemTime)>) -> io::Result<()> {
            let Some(metadata) = if_exists(fs::symlink_metadata(&path)).map_err(at(&path))? else {
                return Ok(());
            };
            if metadata.is_dir() {
                for entry in fs::read_dir(&path).map_err(at(&path))? {
                    add(entry.map_err(at(&path))?.path(), files)?;
                }
            } else {
                let modified = metadata.modified().map_err(at(&path))?;
                files.insert(path, (metadata.len(), modified));
            }
            Ok(())
        }
        let mut files = BTreeMap::new();
        for name in world_folders(&world_name(world)?) {
            add(data.join(name), &mut files)?;
        }
        Ok(Self(files))
    }

    /// Only the files where the game keeps the blocks. A game that does not save still writes some
    /// of the other ones.
    pub fn of_regions(data: &Path, world: &str) -> io::Result<Self> {
        let mut all = Self::of(data, world)?;
        let is_region = |path: &Path| {
            let folder = path.parent().and_then(Path::file_name);
            folder.is_some_and(|name| name == "region")
        };
        all.0.retain(|path, _| is_region(path));
        Ok(all)
    }

    /// Whether there is no file, apart from the lock.
    pub fn is_empty(&self) -> bool {
        let mut names = self.0.keys().filter_map(|path| path.file_name());
        names.all(|name| name == LOCK_FILE)
    }

    /// Whether the world is still as it was.
    pub fn is_same(&self, data: &Path, world: &str) -> bool {
        Self::of(data, world).is_ok_and(|now| now == *self)
    }
}

/// The `.zip` files of a folder, with the newest one first. It does not check their contents.
pub fn list(backups: &Path) -> io::Result<Vec<Backup>> {
    let Some(entries) = if_exists(fs::read_dir(backups)).map_err(at(backups))? else {
        return Ok(Vec::new());
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(at(backups))?;
        let path = entry.path();
        let Ok(file_name) = entry.file_name().into_string() else {
            continue;
        };
        if !is_zip(&path) {
            continue;
        }
        if let Some(metadata) = if_exists(entry.metadata()).map_err(at(&path))?
            && metadata.is_file()
        {
            found.push(describe(path, file_name, &metadata)?);
        }
    }
    found.sort_by(|a, b| (b.modified, &b.file_name).cmp(&(a.modified, &a.file_name)));
    Ok(found)
}

/// Deletes the oldest backups whose name starts with `prefix`, and keeps `keep` of them. `newest` is
/// one of them, and it always stays: with a clock that was wrong, the other ones can have a later
/// date. If another program uses one, the rest go anyway.
pub fn prune(backups: &Path, prefix: &str, keep: usize, newest: &str) -> io::Result<()> {
    if prefix.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "without a prefix, the files of the user would be deleted",
        ));
    }
    let own = list(backups)?
        .into_iter()
        .filter(|backup| backup.file_name.starts_with(prefix) && backup.file_name != newest);
    let mut result = Ok(());
    for backup in own.skip(keep.max(1) - 1) {
        if let Err(error) = if_exists(fs::remove_file(&backup.path)) {
            result = Err(at(&backup.path)(error));
        }
    }
    result
}

/// Replaces the world with the one of a backup. The server must be stopped, and the caller has
/// already saved the current world. After an error, the current world is in its place.
///
/// The three world folders become the ones of the backup, so a folder that the backup does not
/// have is removed.
///
/// To extract a backup can take minutes. `is_quiet` tells, right before the change, whether nobody
/// has opened the world in the meantime. Without that, nothing changes and the answer is `false`.
pub fn restore_if(
    file: &Path,
    data: &Path,
    world: &str,
    progress: &mut dyn FnMut(Progress),
    is_quiet: impl FnOnce() -> bool,
) -> io::Result<bool> {
    let world = world_name(world)?;
    recover(data)?;
    let plan = prepare(file, data, world, progress)?;
    if !is_quiet() {
        // The current world has not left its place, so this only deletes the new one. Without `old`,
        // `recover` never puts it in place, even if a part of it stays.
        let restore = data.join(RESTORE_FOLDER);
        remove_empty(&restore.join("old"), &plan.world)?;
        fs::remove_dir_all(&restore).map_err(at(&restore))?;
        return Ok(false);
    }
    swap(data, &plan, &mut rename)?;
    Ok(true)
}

#[cfg(test)]
fn restore(
    file: &Path,
    data: &Path,
    world: &str,
    progress: &mut dyn FnMut(Progress),
) -> io::Result<()> {
    restore_if(file, data, world, progress, || true).map(drop)
}

/// Cleans up a restore that stopped because the app closed or the computer lost power. If the
/// previous world is still in its place, it stays there. If not, the restore continues to its end.
/// Returns whether the world of the backup is now in place.
///
/// Call it before the app starts a server, or creates a backup of a stopped one. The server must
/// be stopped.
pub fn recover(data: &Path) -> io::Result<bool> {
    let restore = data.join(RESTORE_FOLDER);
    if !exists(&restore)? {
        return Ok(false);
    }
    let old = restore.join("old");
    let mut finished = false;
    if exists(&old)? {
        let plan = Plan::load(&restore)?;
        // The main world is the first one to leave its place, and the last one to come back
        if plan.originals.contains(&plan.world) && !exists(&old.join(&plan.world))? {
            remove_empty(&old, &plan.world)?;
        } else {
            // Forward and not back: the server may have run with the new world since then
            finish(data, &plan, &mut rename)?;
            finished = true;
        }
    }
    discard(&restore)?;
    Ok(finished)
}

type Rename<'a> = &'a mut dyn FnMut(&Path, &Path) -> io::Result<()>;

/// What a restore needs to know if it has to continue after a crash.
#[derive(Debug)]
struct Plan {
    world: String,
    /// The world folders that existed before the restore.
    originals: Vec<String>,
}

impl Plan {
    fn save(&self, restore: &Path) -> io::Result<()> {
        let path = restore.join("plan");
        let text = format!("{}\n{}", self.world, self.originals.join("\n"));
        File::create_new(&path)
            .and_then(|mut file| {
                file.write_all(text.as_bytes())?;
                file.sync_all()
            })
            .map_err(at(&path))
    }

    fn load(restore: &Path) -> io::Result<Self> {
        let path = restore.join("plan");
        let text = files::read_text(&path, 64 << 10).map_err(at(&path))?;
        let mut lines = text.lines();
        let world = world_name(lines.next().unwrap_or_default()).map_err(at(&path))?;
        let known = world_folders(&world);
        let originals: Vec<_> = lines.map(str::to_owned).collect();
        if originals.iter().any(|name| !known.contains(name)) {
            return Err(at(&path)(invalid("it is damaged")));
        }
        Ok(Self { world, originals })
    }
}

/// Checks the backup and extracts its world to the temporary folder.
fn prepare(
    file: &Path,
    data: &Path,
    world: String,
    progress: &mut dyn FnMut(Progress),
) -> io::Result<Plan> {
    let mut archive = open(file)?;
    check(&mut archive, file, &world, progress, Needs::Level)?;
    let mut originals = Vec::new();
    for name in world_folders(&world) {
        let path = data.join(&name);
        if let Some(metadata) = if_exists(fs::symlink_metadata(&path)).map_err(at(&path))? {
            if !metadata.is_dir() {
                return Err(at(&path)(not_a_plain_file()));
            }
            originals.push(name);
        }
    }

    let plan = Plan { world, originals };
    let restore = data.join(RESTORE_FOLDER);
    fs::create_dir(&restore).map_err(at(&restore))?;
    let old = restore.join("old");
    let result = extract(&mut archive, file, &restore, &plan.world, progress)
        .and_then(|()| plan.save(&restore))
        .and_then(|()| sync_folder(&restore))
        .and_then(|()| fs::create_dir(&old).map_err(at(&old)));
    if let Err(error) = result {
        let _ = fs::remove_dir_all(&restore);
        return Err(error);
    }
    Ok(plan)
}

fn extract(
    archive: &mut Archive,
    file: &Path,
    restore: &Path,
    world: &str,
    progress: &mut dyn FnMut(Progress),
) -> io::Result<()> {
    let prefixes = world_folders(world).map(|name| name + "/");
    let mut wanted = Vec::new();
    let mut total = 0;
    let metadata = archive.metadata();
    for index in 0..metadata.len() {
        let entry = metadata.entry(index).map_err(at(file))?;
        let name = entry.name().map_err(at(file))?.into_owned();
        if prefixes.iter().any(|prefix| name.starts_with(prefix)) {
            total += entry.size();
            wanted.push((index, name));
        }
    }

    let new = restore.join("new");
    let mut folders = BTreeSet::new();
    let mut copier = Copier::new(Stage::Copying, total, progress);
    for (index, name) in wanted {
        let target = new.join(&name);
        let folder = if name.ends_with('/') {
            target.as_path()
        } else {
            target.parent().unwrap_or(&new)
        };
        fs::create_dir_all(folder).map_err(at(folder))?;
        for parent in folder.ancestors().take_while(|path| *path != restore) {
            if !folders.insert(parent.to_owned()) {
                break;
            }
        }
        if name.ends_with('/') {
            continue;
        }
        let mut entry = archive.by_index(index).map_err(at(file))?;
        // Two names of the backup can be the same file on this system
        let mut output = File::create_new(&target).map_err(at(&target))?;
        copier.copy(&mut entry, &file.join(&name), &mut output, &target)?;
        output.sync_all().map_err(at(&target))?;
    }
    folders.iter().try_for_each(|folder| sync_folder(folder))
}

/// Puts the new world in its place, or leaves the old one there if something fails.
fn swap(data: &Path, plan: &Plan, rename: Rename) -> io::Result<()> {
    let restore = data.join(RESTORE_FOLDER);
    if let Err(error) = finish(data, plan, rename) {
        if let Err(second) = roll_back(data, plan, rename) {
            return Err(io::Error::new(
                error.kind(),
                format!(
                    "{error}. The previous world is in \"{}\", because it was not possible to \
                     move it back: {second}",
                    restore.join("old").display()
                ),
            ));
        }
        let _ = fs::remove_dir_all(&restore);
        return Err(error);
    }
    // The world is in its place. If this fails, `recover` tries again
    let _ = discard(&restore);
    Ok(())
}

/// Moves the old world out and the new one in. It can continue from any point where the app
/// closed, because each step looks at what is on the disk.
fn finish(data: &Path, plan: &Plan, rename: Rename) -> io::Result<()> {
    let restore = data.join(RESTORE_FOLDER);
    let (new, old) = (restore.join("new"), restore.join("old"));
    let folders = world_folders(&plan.world);
    for name in &folders {
        let place = data.join(name);
        let is_original = plan.originals.contains(name) && !exists(&old.join(name))?;
        if !is_original && exists(&new.join(name))? && exists(&place)? {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!(
                    "a restore did not finish, and \"{}\" was created after it. Move that folder \
                     to another place and try again. The previous world is in \"{}\"",
                    place.display(),
                    old.display()
                ),
            ));
        }
    }
    for name in &plan.originals {
        if !exists(&old.join(name))? && exists(&data.join(name))? {
            move_folder(&data.join(name), &old.join(name), rename)?;
        }
    }
    for name in &folders {
        if exists(&new.join(name))? {
            move_folder(&new.join(name), &data.join(name), rename)?;
        }
    }
    sync_folder(data)?;
    // This is the point of no return, so it is the last step
    rename(&old, &restore.join("done"))
}

fn roll_back(data: &Path, plan: &Plan, rename: Rename) -> io::Result<()> {
    let restore = data.join(RESTORE_FOLDER);
    let (new, old) = (restore.join("new"), restore.join("old"));
    // The main world is the last one, because `recover` looks at it
    for name in world_folders(&plan.world).iter().rev() {
        let (place, original) = (data.join(name), old.join(name));
        let has_original = exists(&original)?;
        let is_new = has_original || !plan.originals.contains(name);
        if is_new && exists(&place)? && !exists(&new.join(name))? {
            move_folder(&place, &new.join(name), rename)?;
        }
        if has_original {
            move_folder(&original, &place, rename)?;
        }
    }
    sync_folder(data)?;
    remove_empty(&old, &plan.world)
}

/// Deletes `old` only if no world is left in it.
fn remove_empty(old: &Path, world: &str) -> io::Result<()> {
    // A world such as `saves/world` leaves its parent folder
    for parent in Path::new(world).ancestors().skip(1) {
        let folder = old.join(parent);
        if_exists(fs::remove_dir(&folder)).map_err(at(&folder))?;
    }
    Ok(())
}

/// Deletes the temporary folder of a restore that finished.
fn discard(restore: &Path) -> io::Result<()> {
    // The disk must know that the restore finished before the old world disappears
    sync_folder(restore)?;
    fs::remove_dir_all(restore).map_err(at(restore))
}

fn move_folder(from: &Path, to: &Path, rename: Rename) -> io::Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(at(parent))?;
    }
    rename(from, to)
}

fn rename(from: &Path, to: &Path) -> io::Result<()> {
    // On Windows, an antivirus can hold a new file for a moment
    let mut retries = if cfg!(windows) { 10 } else { 0 };
    loop {
        match fs::rename(from, to) {
            Err(_) if retries > 0 => {
                retries -= 1;
                thread::sleep(Duration::from_millis(100));
            }
            result => return result.map_err(at(from)),
        }
    }
}

/// One file or folder of a backup.
struct Item {
    /// Its path inside the backup, with `/`.
    name: String,
    path: PathBuf,
    /// A folder has no size.
    size: Option<u64>,
}

impl Item {
    /// The game changes the blocks inside these files. It replaces the other ones as a whole.
    fn changes_in_place(&self) -> bool {
        self.path.extension().is_some_and(|end| end == "mca")
    }
}

/// Whether a file has the size and the date of before.
fn is_same_file(path: &Path, before: &fs::Metadata) -> bool {
    fs::metadata(path)
        .is_ok_and(|now| now.len() == before.len() && now.modified().ok() == before.modified().ok())
}

/// Lists a file, or a folder with everything inside it. What does not exist is left out.
fn collect(data: &Path, name: String, items: &mut Vec<Item>) -> io::Result<()> {
    let path = data.join(&name);
    let Some(metadata) = if_exists(fs::symlink_metadata(&path)).map_err(at(&path))? else {
        return Ok(());
    };
    if metadata.is_dir() {
        let Some(entries) = if_exists(fs::read_dir(&path)).map_err(at(&path))? else {
            return Ok(());
        };
        for entry in entries {
            let entry = entry.map_err(at(&path))?;
            let file_name = entry.file_name();
            if file_name == LOCK_FILE {
                continue;
            }
            let Some(file_name) = file_name.to_str() else {
                return Err(at(&entry.path())(invalid("its name is not valid Unicode")));
            };
            collect(data, format!("{name}/{file_name}"), items)?;
        }
    } else if !metadata.is_file() {
        return Err(at(&path)(not_a_plain_file()));
    }
    items.push(Item {
        name,
        path,
        size: metadata.is_file().then_some(metadata.len()),
    });
    Ok(())
}

fn write(
    file: File,
    partial: &Path,
    items: &[Item],
    progress: &mut dyn FnMut(Progress),
) -> io::Result<()> {
    let total = items.iter().filter_map(|item| item.size).sum();
    let mut copier = Copier::new(Stage::Copying, total, progress);
    let mut zip = ZipWriter::new(BufWriter::new(file));
    // The files of a world are already compressed, so a higher level only takes longer
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(1));
    for item in items {
        if item.size.is_none() {
            zip.add_directory(item.name.as_str(), options)
                .map_err(at(partial))?;
            continue;
        }
        let Some(source) = if_exists(File::open(&item.path)).map_err(at(&item.path))? else {
            continue;
        };
        let mut source = source;
        let mut attempts = 1;
        loop {
            let before = source.metadata().map_err(at(&item.path))?;
            // The server can add data while the app reads, so the size is fixed here
            let size = before.len();
            zip.start_file(&item.name, options.large_file(size >= LARGE_FILE))
                .map_err(at(partial))?;
            copier.copy(&mut source.take(size), &item.path, &mut zip, partial)?;
            if !item.changes_in_place() || is_same_file(&item.path, &before) {
                break;
            }
            // Something has saved in the middle, and half of the old file with half of the new one
            // is a damaged file. The server can write it again soon, but not all the time.
            if attempts == 5 {
                let reason = "the server writes it all the time";
                return Err(at(&item.path)(io::Error::new(
                    io::ErrorKind::ResourceBusy,
                    reason,
                )));
            }
            attempts += 1;
            zip.abort_file().map_err(at(partial))?;
            thread::sleep(Duration::from_millis(if cfg!(test) { 10 } else { 1000 }));
            source = File::open(&item.path).map_err(at(&item.path))?;
        }
    }
    zip.finish()
        .map_err(io::Error::from)
        .and_then(|buffer| buffer.into_inner().map_err(|error| error.into_error()))
        .and_then(|file| file.sync_all())
        .map_err(at(partial))
}

type Archive = ZipArchive<BufReader<File>>;

fn open(file: &Path) -> io::Result<Archive> {
    let reader = BufReader::new(File::open(file).map_err(at(file))?);
    ZipArchive::new(reader).map_err(at(file))
}

fn check(
    archive: &mut Archive,
    file: &Path,
    world: &str,
    progress: &mut dyn FnMut(Progress),
    needs: Needs,
) -> io::Result<()> {
    if archive.has_duplicate_names() {
        return Err(at(file)(invalid("it contains two files with one name")));
    }
    let levels = LEVELS.map(|name| format!("{world}/{name}"));
    let has_level = levels
        .iter()
        .any(|level| archive.index_for_name(level).is_some());
    if needs == Needs::Level && !has_level {
        let reason = format!("it does not contain {}", levels[0]);
        return Err(at(file)(invalid(&reason)));
    }
    let total = archive.decompressed_size().unwrap_or_default();
    let total = u64::try_from(total).unwrap_or(u64::MAX);
    let mut copier = Copier::new(Stage::Checking, total, progress);
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(at(file))?;
        let name = entry.name().map_err(at(file))?.into_owned();
        if !is_safe(name.strip_suffix('/').unwrap_or(&name)) || entry.is_symlink() {
            return Err(at(file)(invalid(&format!(
                "it contains \"{name}\", which is not safe to extract"
            ))));
        }
        // The library compares the checksum at the end of each entry
        copier.copy(&mut entry, &file.join(&name), &mut io::sink(), file)?;
    }
    Ok(())
}

struct Copier<'a> {
    progress: Progress,
    report: &'a mut dyn FnMut(Progress),
    buffer: Vec<u8>,
}

impl<'a> Copier<'a> {
    fn new(stage: Stage, total_bytes: u64, report: &'a mut dyn FnMut(Progress)) -> Self {
        Self {
            progress: Progress {
                stage,
                done_bytes: 0,
                total_bytes,
            },
            report,
            buffer: vec![0; BUFFER],
        }
    }

    /// Unlike `io::copy`, an error says which of the two files failed.
    fn copy(
        &mut self,
        from: &mut dyn Read,
        from_path: &Path,
        to: &mut dyn Write,
        to_path: &Path,
    ) -> io::Result<()> {
        loop {
            let count = match from.read(&mut self.buffer) {
                Ok(0) => return Ok(()),
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(at(from_path)(error)),
            };
            to.write_all(&self.buffer[..count]).map_err(at(to_path))?;
            let done = self.progress.done_bytes.saturating_add(count as u64);
            // A file can grow after the app adds up the sizes
            self.progress.done_bytes = done.min(self.progress.total_bytes);
            (self.report)(self.progress);
        }
    }
}

fn world_folders(world: &str) -> [String; 3] {
    ["", "_nether", "_the_end"].map(|suffix| format!("{world}{suffix}"))
}

fn is_zip(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
}

fn describe(path: PathBuf, file_name: String, metadata: &fs::Metadata) -> io::Result<Backup> {
    let modified = metadata.modified().map_err(at(&path))?;
    Ok(Backup {
        file_name,
        size: metadata.len(),
        modified: modified
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        path,
    })
}

fn refuse_existing(target: &Path) -> io::Result<()> {
    if exists(target)? {
        let error = io::Error::new(io::ErrorKind::AlreadyExists, "this backup already exists");
        return Err(at(target)(error));
    }
    Ok(())
}

fn exists(path: &Path) -> io::Result<bool> {
    let found = if_exists(fs::symlink_metadata(path)).map_err(at(path))?;
    Ok(found.is_some())
}

fn if_exists<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Makes the new names in a folder survive a power cut. Windows has no equivalent in `std`.
fn sync_folder(folder: &Path) -> io::Result<()> {
    if cfg!(unix) {
        File::open(folder)
            .and_then(|folder| folder.sync_all())
            .map_err(at(folder))?;
    }
    Ok(())
}

/// Adds the path to an error, because the errors of the system do not say it.
fn at<E: Into<io::Error>>(path: &Path) -> impl FnOnce(E) -> io::Error {
    move |error| {
        let error = error.into();
        io::Error::new(error.kind(), format!("{}: {error}", path.display()))
    }
}

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn not_a_plain_file() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "links and special files are not supported",
    )
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, panic, panic::AssertUnwindSafe};

    use tempfile::TempDir;

    use super::*;

    type Tree = BTreeMap<String, Option<Vec<u8>>>;

    /// A server in a folder with spaces and accents.
    struct Server {
        root: TempDir,
        data: PathBuf,
        backups: PathBuf,
    }

    impl Server {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let data = root.path().join("Mi servidor ñ");
            let backups = root.path().join("Copias de día");
            put(&data, "server.properties", b"level-name=world");
            Self {
                root,
                data,
                backups,
            }
        }

        /// A server where the backup and the current world have different folders.
        fn with_backup(world: &str) -> (Self, PathBuf) {
            let server = Self::new();
            put(&server.data, &format!("{world}/level.dat"), b"backup");
            put(&server.data, &format!("{world}/region/r.mca"), b"region");
            put(&server.data, &format!("{world}_the_end/a"), b"end");
            let file = server.create(world, "a.zip").unwrap().path;
            fs::remove_dir_all(server.data.join(format!("{world}_the_end"))).unwrap();
            fs::remove_dir_all(server.data.join(world)).unwrap();
            put(&server.data, &format!("{world}/level.dat"), b"current");
            put(&server.data, &format!("{world}/only now"), b"now");
            put(&server.data, &format!("{world}_nether/b"), b"nether");
            (server, file)
        }

        fn create(&self, world: &str, file_name: &str) -> io::Result<Backup> {
            create(&self.data, world, &self.backups, file_name, &mut |_| {})
        }

        fn restore(&self, file: &Path, world: &str) -> io::Result<()> {
            restore(file, &self.data, world, &mut |_| {})
        }

        fn zip(&self, entries: &[(&str, &[u8])]) -> PathBuf {
            let path = self.root.path().join("other.zip");
            let mut zip = ZipWriter::new(File::create(&path).unwrap());
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            for (name, bytes) in entries {
                zip.start_file(*name, options).unwrap();
                zip.write_all(bytes).unwrap();
            }
            zip.finish().unwrap();
            path
        }
    }

    #[test]
    fn a_backup_has_its_name_only_when_somebody_keeps_it() {
        let server = Server::new();
        put(&server.data, "world/level.dat", b"level");
        let draft = || draft(&server.data, "world", &server.backups, "a.zip", &mut |_| {});
        let first = draft().unwrap();
        assert!(list(&server.backups).unwrap().is_empty());
        drop(first);
        assert!(tree(&server.backups).is_empty(), "nothing is left");
        let kept = draft().unwrap().keep().unwrap();
        assert_eq!(list(&server.backups).unwrap(), [kept]);
    }

    #[test]
    fn a_restore_that_is_refused_at_the_end_changes_nothing() {
        let (server, file) = Server::with_backup("world");
        let before = tree(&server.data);
        let mut is_extracted = false;
        let answer = restore_if(&file, &server.data, "world", &mut |_| {}, || {
            is_extracted = server.data.join(RESTORE_FOLDER).join("new/world").is_dir();
            false
        });
        assert!(!answer.unwrap());
        assert!(is_extracted, "it asks at the last moment");
        assert_eq!(tree(&server.data), before);
    }

    #[test]
    fn copies_again_the_blocks_that_change_in_the_middle() {
        let server = Server::new();
        put(&server.data, "world/level.dat", b"level");
        put(&server.data, "world/region/r.0.0.mca", &vec![1; BUFFER * 2]);
        let region = server.data.join("world/region/r.0.0.mca");
        let copy = |changes: usize| {
            let mut left = changes;
            draft(
                &server.data,
                "world",
                &server.backups,
                "a.zip",
                &mut |now| {
                    if now.stage == Stage::Copying && left > 0 {
                        left -= 1;
                        fs::write(&region, vec![2; BUFFER * 2 + left]).unwrap();
                    }
                },
            )
        };
        let backup = copy(1).unwrap().keep().unwrap();
        let mut archive = open(&backup.path).unwrap();
        let mut entry = archive.by_name("world/region/r.0.0.mca").unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        assert!(bytes == vec![2; BUFFER * 2], "all of it is the new one");
        fs::remove_file(&backup.path).unwrap();
        let error = copy(100).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::ResourceBusy);
    }

    #[test]
    fn a_world_with_only_the_old_level_is_a_world() {
        let server = Server::new();
        put(&server.data, "world/level.dat_old", b"level");
        put(&server.data, "world/region/r.0.0.mca", b"blocks");
        let backup = server.create("world", "a.zip").unwrap();
        put(&server.data, "world/region/r.0.0.mca", b"other");
        server.restore(&backup.path, "world").unwrap();
        let blocks = fs::read(server.data.join("world/region/r.0.0.mca")).unwrap();
        assert_eq!(blocks, b"blocks");
    }

    /// Nobody can delete the file while the answer exists.
    #[cfg(windows)]
    fn hold(file: &Path) -> File {
        use std::os::windows::fs::OpenOptionsExt;
        File::options().read(true).share_mode(0).open(file).unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn half_a_world_that_stays_after_a_refusal_is_never_used() {
        let (server, file) = Server::with_backup("world");
        for folder in ["world", "world_nether"] {
            fs::remove_dir_all(server.data.join(folder)).unwrap();
        }
        let mut held = None;
        let answer = restore_if(&file, &server.data, "world", &mut |_| {}, || {
            let new = server.data.join(RESTORE_FOLDER).join("new");
            held = Some(hold(&new.join("world/region/r.mca")));
            false
        });
        assert!(answer.is_err(), "a file is in use");
        drop(held);
        assert!(!recover(&server.data).unwrap());
        assert!(!server.data.join("world").exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_backup_in_use_does_not_save_the_other_old_ones() {
        let folder = tempfile::tempdir().unwrap();
        for name in ["auto-1.zip", "auto-2.zip", "auto-3.zip", "auto-4.zip"] {
            put(folder.path(), name, b"");
        }
        let _held = hold(&folder.path().join("auto-3.zip"));
        assert!(prune(folder.path(), "auto-", 1, "auto-4.zip").is_err());
        let left: Vec<_> = fs::read_dir(folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, ["auto-3.zip", "auto-4.zip"]);
    }

    fn put(folder: &Path, name: &str, bytes: &[u8]) {
        let path = folder.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn tree(root: &Path) -> Tree {
        fn add(root: &Path, folder: &Path, tree: &mut Tree) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let name = path.strip_prefix(root).unwrap().to_str().unwrap();
                let name = name.replace('\\', "/");
                if path.is_dir() {
                    tree.insert(name, None);
                    add(root, &path, tree);
                } else {
                    tree.insert(name, Some(fs::read(&path).unwrap()));
                }
            }
        }
        let mut found = Tree::new();
        add(root, root, &mut found);
        found
    }

    /// The names inside a backup, in order.
    fn names(file: &Path) -> Vec<String> {
        let archive = open(file).unwrap();
        let mut names: Vec<_> = archive
            .file_names()
            .map(|name| name.unwrap().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn restores_the_world_that_it_saved() {
        let server = Server::new();
        let big: Vec<u8> = (0..700_000_u32).flat_map(u32::to_le_bytes).collect();
        put(&server.data, "world/level.dat", b"level");
        put(&server.data, "world/region/r.0.0.mca", &big);
        put(&server.data, "world/datos de año/niño 1.dat", b"");
        put(&server.data, "world_nether/DIM-1/x", b"nether");
        put(&server.data, "config/mod.toml", b"old");
        put(&server.data, "mods/mod.jar", b"jar");
        put(&server.data, "world2/level.dat", b"another");
        fs::create_dir_all(server.data.join("world/vacía")).unwrap();
        let before = tree(&server.data);

        let mut stages = Vec::new();
        let mut last = None;
        let backup = create(
            &server.data,
            "world",
            &server.backups,
            "world-1.zip",
            &mut |now| {
                if stages.last() != Some(&now.stage) {
                    stages.push(now.stage);
                }
                last = Some(now);
            },
        )
        .unwrap();
        assert_eq!(stages, [Stage::Copying, Stage::Checking]);
        let last = last.unwrap();
        assert_eq!(last.done_bytes, last.total_bytes);
        assert_eq!(backup.size, fs::metadata(&backup.path).unwrap().len());
        assert_eq!(
            list(&server.backups).unwrap(),
            std::slice::from_ref(&backup)
        );
        assert_eq!(
            names(&backup.path),
            [
                "config/",
                "config/mod.toml",
                "server.properties",
                "world/",
                "world/datos de año/",
                "world/datos de año/niño 1.dat",
                "world/level.dat",
                "world/region/",
                "world/region/r.0.0.mca",
                "world/vacía/",
                "world_nether/",
                "world_nether/DIM-1/",
                "world_nether/DIM-1/x",
            ]
        );

        put(&server.data, "world/level.dat", b"changed");
        put(&server.data, "world/later", b"");
        fs::remove_dir_all(server.data.join("world_nether")).unwrap();
        put(&server.data, "config/mod.toml", b"new");
        server.restore(&backup.path, "world").unwrap();
        let mut expected = before;
        expected.insert("config/mod.toml".into(), Some(b"new".to_vec()));
        assert_eq!(tree(&server.data), expected);
    }

    #[test]
    fn restores_into_a_server_without_a_world() {
        let (server, file) = Server::with_backup("partidas/mi mundo");
        fs::remove_dir_all(server.data.join("partidas")).unwrap();
        server.restore(&file, "partidas/mi mundo").unwrap();
        let level = server.data.join("partidas/mi mundo/level.dat");
        assert_eq!(fs::read(level).unwrap(), b"backup");
        assert!(!server.data.join(RESTORE_FOLDER).exists());
    }

    #[test]
    fn skips_the_file_that_the_server_locks() {
        let server = Server::new();
        put(&server.data, "world/level.dat", b"level");
        put(&server.data, "world/session.lock", b"lock");
        let lock = File::options()
            .write(true)
            .open(server.data.join("world/session.lock"))
            .unwrap();
        lock.lock().unwrap();
        let backup = server.create("world", "a.zip").unwrap();
        assert_eq!(
            names(&backup.path),
            ["server.properties", "world/", "world/level.dat"]
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_file_stops_the_backup_and_the_error_names_it() {
        let server = Server::new();
        put(&server.data, "world/level.dat", b"level");
        put(&server.data, "world/region/r.mca", b"region");
        let region = File::options()
            .write(true)
            .open(server.data.join("world/region/r.mca"))
            .unwrap();
        region.lock().unwrap();
        let error = server.create("world", "a.zip").unwrap_err();
        assert!(error.to_string().contains("r.mca"), "{error}");
        assert_eq!(tree(&server.backups), Tree::new());
    }

    #[test]
    fn accepts_files_that_disappear_or_grow() {
        let server = Server::new();
        put(&server.data, "world/level.dat", &vec![1; 2 * BUFFER]);
        put(&server.data, "ops.json", b"[]");
        let mut changed = false;
        let backup = create(
            &server.data,
            "world",
            &server.backups,
            "a.zip",
            &mut |now| {
                assert!(now.done_bytes <= now.total_bytes);
                if !changed {
                    changed = true;
                    fs::remove_file(server.data.join("ops.json")).unwrap();
                    File::options()
                        .append(true)
                        .open(server.data.join("world/level.dat"))
                        .and_then(|mut file| file.write_all(&vec![2; 3 * BUFFER]))
                        .unwrap();
                }
            },
        )
        .unwrap();
        assert_eq!(
            names(&backup.path),
            ["server.properties", "world/", "world/level.dat"]
        );
        let mut archive = open(&backup.path).unwrap();
        let mut level = Vec::new();
        let mut entry = archive.by_name("world/level.dat").unwrap();
        entry.read_to_end(&mut level).unwrap();
        assert!(level == vec![1; 2 * BUFFER]);
    }

    #[test]
    fn refuses_links() {
        let server = Server::new();
        put(&server.data, "world/level.dat", b"level");
        put(server.root.path(), "outside/secret", b"secret");
        let link = server.data.join("world/enlace");
        #[cfg(unix)]
        std::os::unix::fs::symlink(server.root.path().join("outside"), &link).unwrap();
        #[cfg(windows)]
        {
            // A junction, because a symbolic link needs a special permission
            let status = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(&link)
                .arg(server.root.path().join("outside"))
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(status.success());
        }
        let error = server.create("world", "a.zip").unwrap_err();
        assert!(error.to_string().contains("enlace"), "{error}");
        assert!(!server.backups.exists());
    }

    #[test]
    fn never_overwrites_a_file() {
        let server = Server::new();
        put(&server.data, "world/level.dat", b"level");
        put(&server.backups, "a.zip", b"mine");
        put(&server.backups, "b.zip.partial", b"in progress");
        let before = tree(&server.backups);
        for name in ["a.zip", "b.zip"] {
            let error = server.create("world", name).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists, "{name}");
        }
        assert_eq!(tree(&server.backups), before);

        // The file appears while the app writes the backup
        let error = create(&server.data, "world", &server.backups, "c.zip", &mut |_| {
            put(&server.backups, "c.zip", b"other")
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(server.backups.join("c.zip")).unwrap(), b"other");
        assert!(!server.backups.join("c.zip.partial").exists());
    }

    #[test]
    fn rejects_bad_names() {
        let server = Server::new();
        put(&server.data, "world/level.dat", b"level");
        put(server.root.path(), "level.dat", b"outside");
        let root = server.root.path().to_str().unwrap();
        let mut worlds = vec![
            "", ".", "..", "../", "/", "/world", "world/..", "a/../..", root,
        ];
        if cfg!(windows) {
            worlds.extend(["..\\", "C:", "C:world", "\\world", "a\\..\\..", ".. "]);
        }
        for world in worlds {
            let kinds = [
                server.create(world, "a.zip").unwrap_err().kind(),
                server
                    .restore(Path::new("a.zip"), world)
                    .unwrap_err()
                    .kind(),
                verify(Path::new("a.zip"), world).unwrap_err().kind(),
            ];
            assert_eq!(kinds, [io::ErrorKind::InvalidInput; 3], "{world}");
        }
        for name in ["", "a", "../a.zip", "b/a.zip", "..\\a.zip", ".zip"] {
            let error = server.create("world", name).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{name}");
        }
        let error = server.create("other", "a.zip").unwrap_err();
        assert!(error.to_string().contains("level.dat"), "{error}");
        assert!(!server.backups.exists());
    }

    #[test]
    fn rejects_damaged_or_dangerous_backups_and_keeps_the_world() {
        let server = Server::new();
        put(&server.data, "world/level.dat", b"current");
        let before = tree(&server.data);
        let level: (&str, &[u8]) = ("world/level.dat", b"some bytes");
        let rejected = |file: &Path, reason: &str| {
            for result in [verify(file, "world"), server.restore(file, "world")] {
                let error = result.unwrap_err().to_string();
                assert!(error.contains(reason), "{reason}: {error}");
                assert!(error.contains("other.zip"), "{error}");
            }
            assert_eq!(tree(&server.data), before, "{reason}");
        };

        let file = server.zip(&[("world/region/r.mca", b"r"), ("world2/level.dat", b"l")]);
        rejected(&file, "world/level.dat");

        let good = fs::read(server.zip(&[level])).unwrap();
        let place = good.windows(10).position(|part| part == level.1).unwrap();
        let mut damaged = good.clone();
        damaged[place] ^= 1;
        fs::write(&file, damaged).unwrap();
        rejected(&file, "checksum");
        fs::write(&file, &good[..good.len() / 2]).unwrap();
        rejected(&file, "");
        fs::write(&file, b"").unwrap();
        rejected(&file, "");

        let mut names = vec![
            "../out",
            "world/../../out",
            "/out",
            "world/..\\..\\out",
            "world//out",
        ];
        if cfg!(windows) {
            names.extend(["C:/out", "world/level.dat:out", "world/.. /out"]);
        }
        for name in names {
            rejected(&server.zip(&[level, (name, b"out")]), "not safe");
        }
        let mut zip = ZipWriter::new(File::create(&file).unwrap());
        let options = SimpleFileOptions::default();
        zip.start_file(level.0, options).unwrap();
        zip.add_symlink("world/link", "../..", options).unwrap();
        zip.finish().unwrap();
        rejected(&file, "not safe");
        assert_eq!(fs::read_dir(server.root.path()).unwrap().count(), 2);
    }

    #[test]
    fn a_failure_during_the_copy_keeps_the_world() {
        let (server, file) = Server::with_backup("world");
        let before = tree(&server.data);
        let target = server.data.join(RESTORE_FOLDER).join("new/world/level.dat");
        // The path of the next file is in use when the copy arrives there
        let mut blocked = false;
        let result = restore(&file, &server.data, "world", &mut |now| {
            if now.stage == Stage::Copying && !blocked {
                blocked = true;
                for name in ["level.dat", "region/r.mca"] {
                    let _ = fs::create_dir_all(target.with_file_name(name));
                }
                let _ = fs::create_dir_all(server.data.join(".mcsm-restore/new/world_the_end/a"));
            }
        });
        assert!(result.is_err());
        assert_eq!(tree(&server.data), before);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_in_use_undoes_the_restore() {
        use std::os::windows::fs::OpenOptionsExt;

        let (server, file) = Server::with_backup("world");
        let before = tree(&server.data);
        let nether = File::options()
            .read(true)
            .share_mode(0)
            .open(server.data.join("world_nether/b"))
            .unwrap();
        let error = server.restore(&file, "world").unwrap_err();
        assert!(error.to_string().contains("world_nether"), "{error}");
        drop(nether);
        assert_eq!(tree(&server.data), before);
    }

    /// Where the app dies or a step fails, counted in renames.
    fn swap_until(data: &Path, plan: &Plan, fails: usize, dies: usize) -> Option<io::Result<()>> {
        let mut step = 0;
        let mut rename = |from: &Path, to: &Path| {
            step += 1;
            if step - 1 == dies {
                // Like the end of the process: no more code of the restore runs
                panic::resume_unwind(Box::new(()));
            }
            if step - 1 == fails {
                return Err(io::Error::other("injected"));
            }
            fs::rename(from, to)
        };
        panic::catch_unwind(AssertUnwindSafe(|| swap(data, plan, &mut rename))).ok()
    }

    const NEVER: usize = usize::MAX;

    /// The folder of the server before a restore, after it, and prepared for the swap.
    fn prepared(world: &str) -> (Server, Plan, Tree, Tree) {
        let (server, file) = Server::with_backup(world);
        let before = tree(&server.data);
        server.restore(&file, world).unwrap();
        let after = tree(&server.data);
        assert_ne!(before, after);
        let (server, file) = Server::with_backup(world);
        let plan = prepare(&file, &server.data, world.into(), &mut |_| {}).unwrap();
        (server, plan, before, after)
    }

    #[test]
    fn a_failure_in_any_step_of_the_swap_puts_the_world_back() {
        for world in ["world", "partidas/mi mundo"] {
            for step in 0.. {
                let (server, plan, before, after) = prepared(world);
                let result = swap_until(&server.data, &plan, step, NEVER).unwrap();
                if result.is_ok() {
                    // Two folders out, two folders in and the final step
                    assert_eq!(step, 5);
                    assert_eq!(tree(&server.data), after);
                    break;
                }
                assert_eq!(tree(&server.data), before, "step {step}");
            }
        }
    }

    #[test]
    fn a_crash_in_any_step_leaves_one_complete_world() {
        for world in ["world", "partidas/mi mundo"] {
            // Without a failure first, and then while a failure is undone
            for fails in [NEVER, 0, 1, 2, 3, 4] {
                for dies in 0.. {
                    let (server, plan, before, after) = prepared(world);
                    if swap_until(&server.data, &plan, fails, dies).is_some() {
                        assert!(dies > 0);
                        break;
                    }
                    let error = server.create(world, "b.zip").unwrap_err();
                    assert!(error.to_string().contains(RESTORE_FOLDER), "{error}");
                    let expected = if recover(&server.data).unwrap() {
                        after
                    } else {
                        before
                    };
                    assert_eq!(tree(&server.data), expected, "{fails} {dies}");
                    assert!(!recover(&server.data).unwrap());
                }
            }
        }
    }

    #[test]
    fn a_restore_that_cannot_go_back_says_where_the_world_is() {
        let (server, plan, _, after) = prepared("world");
        let mut step = 0;
        let error = swap(&server.data, &plan, &mut |from, to| {
            step += 1;
            if step > 2 {
                return Err(io::Error::other("injected"));
            }
            fs::rename(from, to)
        })
        .unwrap_err();
        let old = server.data.join(RESTORE_FOLDER).join("old");
        let place = old.display().to_string();
        assert!(error.to_string().contains(&place), "{error}");
        assert_eq!(fs::read(old.join("world/level.dat")).unwrap(), b"current");
        assert!(recover(&server.data).unwrap());
        assert_eq!(tree(&server.data), after);
    }

    #[test]
    fn a_world_that_was_played_after_a_crash_survives() {
        for dies in 0..5 {
            let (server, plan, ..) = prepared("world");
            assert!(swap_until(&server.data, &plan, NEVER, dies).is_none());
            put(&server.data, "world/level.dat", b"played");
            let before = tree(&server.data);
            match recover(&server.data) {
                Ok(_) => {
                    let level = server.data.join("world/level.dat");
                    assert_eq!(fs::read(level).unwrap(), b"played", "{dies}");
                }
                Err(error) => {
                    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
                    assert_eq!(tree(&server.data), before, "{dies}");
                    // The user moves it, as the message says
                    fs::remove_dir_all(server.data.join("world")).unwrap();
                    assert!(recover(&server.data).unwrap());
                }
            }
        }
    }

    #[test]
    fn cleans_up_a_restore_that_did_not_reach_the_swap_or_already_finished() {
        let (server, file) = Server::with_backup("world");
        let before = tree(&server.data);
        put(&server.data, ".mcsm-restore/new/world/level.dat", b"hal");
        assert!(!recover(&server.data).unwrap());
        assert_eq!(tree(&server.data), before);

        put(&server.data, ".mcsm-restore/done/world/region/r", b"rest");
        server.restore(&file, "world").unwrap();
        let level = server.data.join("world/level.dat");
        assert_eq!(fs::read(level).unwrap(), b"backup");
        assert!(!server.data.join(RESTORE_FOLDER).exists());
    }

    #[test]
    fn does_not_guess_when_the_plan_is_damaged() {
        let server = Server::new();
        put(
            &server.data,
            ".mcsm-restore/old/world/level.dat",
            b"current",
        );
        for plan in ["", "world\nmods", "../world\n"] {
            put(&server.data, ".mcsm-restore/plan", plan.as_bytes());
            let before = tree(&server.data);
            assert!(recover(&server.data).is_err(), "{plan}");
            assert_eq!(tree(&server.data), before);
        }
    }

    #[test]
    fn lists_and_deletes_only_its_own_backups() {
        let server = Server::new();
        assert_eq!(list(&server.backups).unwrap(), []);
        for (seconds, name) in [
            (50, "world-1.zip"),
            (40, "world-2.zip"),
            (30, "world-3.zip"),
            (20, "mine.zip"),
            (10, "world-notes.txt"),
            (10, "world-4.zip.partial"),
        ] {
            put(&server.backups, name, b"");
            File::options()
                .write(true)
                .open(server.backups.join(name))
                .and_then(|file| file.set_modified(UNIX_EPOCH + Duration::from_secs(seconds)))
                .unwrap();
        }
        fs::create_dir(server.backups.join("world-folder.zip")).unwrap();
        let found = || -> Vec<_> {
            let found = list(&server.backups).unwrap().into_iter();
            found.map(|it| (it.modified, it.file_name)).collect()
        };
        assert_eq!(
            found(),
            [
                (50, "world-1.zip".into()),
                (40, "world-2.zip".into()),
                (30, "world-3.zip".into()),
                (20, "mine.zip".into()),
            ]
        );
        assert!(prune(&server.backups, "", 1, "").is_err());
        prune(&server.backups, "world-", 2, "world-1.zip").unwrap();
        assert_eq!(found().len(), 3);
        // Its date says that it is the oldest one, but it is the one that has just been made
        let clock = tempfile::tempdir().unwrap();
        for name in ["auto-future-1.zip", "auto-future-2.zip", "auto-new.zip"] {
            put(clock.path(), name, b"");
        }
        let hour_ago = SystemTime::now() - Duration::from_secs(3600);
        let new = File::options()
            .write(true)
            .open(clock.path().join("auto-new.zip"))
            .unwrap();
        new.set_modified(hour_ago).unwrap();
        prune(clock.path(), "auto-", 2, "auto-new.zip").unwrap();
        let left = tree(clock.path());
        assert!(left.len() == 2 && left.contains_key("auto-new.zip"));
        prune(&server.backups, "world-", 0, "world-1.zip").unwrap();
        assert_eq!(
            found(),
            [(50, "world-1.zip".into()), (20, "mine.zip".into())]
        );
        assert_eq!(tree(&server.backups).len(), 5);
    }

    #[test]
    #[ignore = "it writes 9 GB and takes a while"]
    fn saves_and_restores_a_file_over_4_gb() {
        const SIZE: u64 = (4 << 30) + 12345;
        let server = Server::new();
        put(&server.data, "world/level.dat", b"level");
        let region = server.data.join("world/large");
        File::create(&region).unwrap().set_len(SIZE).unwrap();
        let backup = server.create("world", "a.zip").unwrap();
        fs::remove_file(&region).unwrap();
        server.restore(&backup.path, "world").unwrap();
        assert_eq!(fs::metadata(&region).unwrap().len(), SIZE);
    }
}
