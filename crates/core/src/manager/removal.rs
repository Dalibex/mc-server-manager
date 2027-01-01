//! Takes a server away: its containers, and its folder to the trash of the system.

use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Instant,
};

use serde::Serialize;

use super::{Exit, Manager, Servers, busy, is_docker_closed, lock, world_is_locked};
use crate::{
    Runtime, Server, compose,
    compose_options::OVERRIDES,
    detect,
    docker::{self, Container},
    files,
    status::{Reason, Status, same_folder},
    talk::WorkError,
    trash,
};

/// What goes with a server, for the question before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Removal {
    pub bytes: u64,
    /// The backups are in the folder of the server.
    pub backups: usize,
    /// The trash can take the folder. The app does not delete one for good.
    pub fits: bool,
    /// Its world is in another place, such as a volume of Docker, and stays there.
    pub keeps_world: bool,
}

/// The interface explains it.
fn refused(code: &str) -> WorkError {
    WorkError::Other(format!("code:{code}"))
}

fn is_inside(path: &Path, root: &Path) -> bool {
    path.canonicalize().is_ok_and(|path| path.starts_with(root))
}

impl Manager {
    pub fn removal(&self, server: &Server) -> io::Result<Removal> {
        let root = server.path.canonicalize()?;
        let bytes = trash::size_of(&server.path)?;
        Ok(Removal {
            bytes,
            backups: self.backups(server)?.len(),
            fits: trash::takes(&server.path, bytes),
            keeps_world: !server
                .data
                .as_deref()
                .is_some_and(|data| is_inside(data, &root)),
        })
    }

    /// Takes a closed server away. `name` is what the user has written, which must be its name.
    pub fn remove(&self, server: &Server, name: &str) -> Result<(), WorkError> {
        if name != server.name {
            return Err(refused("otherName"));
        }
        // Until the app has noted that it goes, nobody can start it or begin a backup
        let mut monitor = lock(&self.monitor);
        self.cancel_start(server);
        // Somebody can have changed its Compose file since the app found it, and with it the world
        let server = &detect::detect(&server.path).ok_or_else(|| refused("notFound"))?;
        let (servers, states) = self.look(&mut monitor, server);
        match &states[0].status {
            status if is_docker_closed(status) => return Err(WorkError::DockerClosed),
            Status::Unknown(Reason::DockerMissing | Reason::DockerSilent) => {
                return Err(WorkError::DockerClosed);
            }
            Status::Stopped(_) => {}
            Status::Unknown(_) => return Err(refused("unknownState")),
            _ => return Err(refused("mustBeStopped")),
        }
        if server.runtime == Runtime::Docker {
            // Only its containers lead to a volume without a name, and the world would be lost with
            // them
            if server.data.is_none() {
                return Err(refused("worldInVolume"));
            }
            // The app shows only the first one, and the user has not said yes to the others
            if has_more_servers(&server.path) {
                return Err(refused("moreServers"));
            }
        }
        if server.data.as_deref().is_some_and(world_is_locked) {
            return Err(refused("mustBeStopped"));
        }
        let root = server.path.canonicalize()?;
        let holds_other = servers[1..].iter().any(|other| {
            is_inside(&other.path, &root)
                || other
                    .data
                    .as_deref()
                    .is_some_and(|data| is_inside(data, &root))
        });
        if holds_other {
            return Err(refused("holdsOther"));
        }
        let _removing = self.begin_removal(&server.path)?;
        // The other servers do not have to wait for Docker and the trash
        drop(monitor);
        if let Err(error) = self.take_away(server) {
            // The window can have closed since then, and it has to open again to say it
            lock(&self.servers).order_failed_at = Some(Instant::now());
            return Err(error);
        }
        // Another server can have this name later
        lock(&self.servers).forget(&server.path);
        // It also reads the file, if the app could not when it opened. Otherwise the hours come back.
        let _ = self.save_play_hours();
        lock(&self.history).forget(&server.path);
        lock(&self.play_hours).forget(&server.path);
        self.task_log.forget_server(&server.path);
        // The next saves are some minutes away. If these fail, those try again.
        let _ = self.save_usage();
        let _ = self.save_play_hours();
        Ok(())
    }

    fn begin_removal(&self, folder: &Path) -> Result<Removing<'_>, WorkError> {
        let mut known = lock(&self.servers);
        let is_busy = known.removing.is_some()
            || known.work.contains_key(folder)
            || known.jobs.contains_key(folder)
            || known.children.contains_key(folder)
            || known.stopping.contains_key(folder)
            || known.is_saving(folder);
        if is_busy || known.exit != Exit::No || known.is_shutting_down {
            return Err(busy());
        }
        // A log that the app reads would hold the folder
        known.docker_logs.remove(folder);
        known.log_files.remove(folder);
        known.removing = Some(folder.to_owned());
        Ok(Removing(&self.servers))
    }

    fn take_away(&self, server: &Server) -> Result<(), WorkError> {
        // Before the containers, so that nothing goes if the folder cannot
        if !(self.trash.takes)(&server.path, trash::size_of(&server.path)?) {
            return Err(refused("noTrash"));
        }
        if server.runtime == Runtime::Docker {
            self.take_containers(server)?;
        }
        Ok((self.trash.put)(&server.path)?)
    }

    fn take_containers(&self, server: &Server) -> Result<(), WorkError> {
        let mut all = self
            .docker
            .containers()
            .map_err(|_| WorkError::DockerClosed)?;
        for one in &mut all {
            one.folder = seen_from_here(&one.folder);
        }
        let own = docker::find(&all, server).filter(|own| !is_of_other_system(&own.folder));
        let is_together = |one: &&Container| {
            same_folder(&one.folder, &server.path)
                || own.is_some_and(|own| {
                    own.name == one.name || (!own.project.is_empty() && own.project == one.project)
                })
        };
        let together: Vec<_> = all.iter().filter(is_together).collect();
        for one in &together {
            // The file can have more containers, and all of them would go
            if !["exited", "created", "dead"].contains(&one.state.as_str()) {
                return Err(refused("composeInUse"));
            }
            let is_there = one.folder.is_dir() || is_of_other_system(&one.folder);
            if is_there && !same_folder(&one.folder, &server.path) {
                return Err(refused("sameProject"));
            }
        }
        // The other ones of the file stay, because Compose removes by the name of the project, and a
        // container of another folder can have the same one
        let Some(own) = own else {
            return Ok(());
        };
        // They can be older than the file, and have the world in another place
        let is_nameless = self.docker.has_nameless_volume(&together);
        if is_nameless.map_err(WorkError::Other)? {
            return Err(refused("namelessVolume"));
        }
        let removed = self.docker.remove(&server.path, own);
        removed.map_err(WorkError::Other)
    }
}

/// While it lives, a server is on its way to the trash.
struct Removing<'a>(&'a Mutex<Servers>);

impl Drop for Removing<'_> {
    fn drop(&mut self) {
        lock(self.0).removing = None;
    }
}

fn has_more_servers(folder: &Path) -> bool {
    let others = OVERRIDES.iter().map(|name| folder.join(name));
    let servers: HashSet<_> = detect::compose_file(folder)
        .into_iter()
        .chain(others)
        .filter_map(|file| files::read_text(&file, compose::LARGEST).ok())
        .filter_map(|text| compose::names_of_servers(&text).ok())
        .flatten()
        .collect();
    servers.len() > 1
}

/// WSL gives other names to the folders of Windows, such as `/mnt/c/servers`.
fn seen_from_here(folder: &Path) -> PathBuf {
    let text = folder.to_string_lossy();
    let windows = text.strip_prefix("/mnt/").and_then(|rest| {
        let (disk, rest) = rest.split_once('/')?;
        let is_disk = disk.len() == 1 && disk.starts_with(|one: char| one.is_ascii_alphabetic());
        is_disk.then(|| PathBuf::from(format!("{disk}:/{rest}")))
    });
    windows
        .filter(|_| cfg!(windows))
        .unwrap_or_else(|| folder.to_owned())
}

/// Docker Desktop has the containers of Windows and of WSL together. The folder of one from the other
/// system would seem one that moved, but it is there.
fn is_of_other_system(folder: &Path) -> bool {
    !folder.as_os_str().is_empty() && !folder.is_absolute()
}

impl Servers {
    fn forget(&mut self, folder: &Path) {
        self.list.retain(|one| one.path != folder);
        self.failures.remove(folder);
        self.recoveries.remove(folder);
        self.errors.remove(folder);
        self.results.remove(folder);
        self.open.remove(folder);
        self.places.remove(folder);
        self.containers.remove(folder);
        self.old_logs.remove(folder);
        self.docker_logs.remove(folder);
        self.log_files.remove(folder);
        self.visits.remove(folder);
        self.late_tries.remove(folder);
        self.warned.retain(|(one, _)| one != folder);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{super::tests::FakeDocker, *};
    use crate::{docker::Docker, trash::Trash};

    /// A trash next to the servers, which the tests can look at.
    fn manager(docker: Docker) -> Manager {
        Manager {
            docker,
            trash: Trash {
                takes: |_, _| true,
                put: |folder| {
                    let trash = folder.parent().unwrap().join(".trash");
                    fs::create_dir_all(&trash)?;
                    fs::rename(folder, trash.join(folder.file_name().unwrap()))
                },
            },
            ..Manager::default()
        }
    }

    fn native(root: &Path, name: &str) -> Server {
        let folder = root.join(name);
        fs::create_dir_all(folder.join("world")).unwrap();
        fs::write(folder.join("server.properties"), "server-port=1\n").unwrap();
        fs::write(folder.join("world/level.dat"), "world").unwrap();
        detect::detect(&folder).unwrap()
    }

    fn code(result: Result<(), WorkError>) -> String {
        match result.unwrap_err() {
            WorkError::Other(text) => text,
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn goes_whole_to_the_trash_with_its_exact_name() {
        let root = tempfile::tempdir().unwrap();
        let server = native(root.path(), "Mundo ñ");
        let other = native(root.path(), "Other");
        let manager = manager(Docker::default());
        manager.check(&[server.clone(), other.clone()]);
        for wrong in ["", "mundo ñ", "Mundo ñ ", "Other"] {
            assert_eq!(code(manager.remove(&server, wrong)), "code:otherName");
        }
        assert!(server.path.join("world/level.dat").is_file());

        let removal = manager.removal(&server).unwrap();
        assert_eq!((removal.bytes, removal.backups), (19, 0));
        assert!(!removal.keeps_world);
        manager.remove(&server, "Mundo ñ").unwrap();
        assert!(!server.path.exists());
        let kept = root.path().join(".trash/Mundo ñ/world/level.dat");
        assert_eq!(fs::read_to_string(kept).unwrap(), "world");
        assert!(other.path.join("world/level.dat").is_file());
    }

    #[test]
    fn stays_if_another_server_has_its_world_inside() {
        let root = tempfile::tempdir().unwrap();
        let server = native(root.path(), "One");
        let inside = native(&server.path, "Inside");
        let manager = manager(Docker::default());
        manager.check(&[server.clone(), inside]);
        assert_eq!(code(manager.remove(&server, "One")), "code:holdsOther");
        assert!(server.path.is_dir());
    }

    #[test]
    fn a_trash_that_fails_leaves_the_server() {
        let root = tempfile::tempdir().unwrap();
        let server = native(root.path(), "One");
        let manager = Manager {
            trash: Trash {
                takes: |_, _| true,
                put: |_| Err(io::Error::other("code:trashFailed")),
            },
            ..Manager::default()
        };
        let before = Instant::now();
        lock(&manager.servers)
            .errors
            .insert(server.path.clone(), "kept".into());
        assert_eq!(code(manager.remove(&server, "One")), "code:trashFailed");
        assert!(server.path.join("world/level.dat").is_file());
        // The server goes on, and a closed window opens again to say it
        assert!(lock(&manager.servers).errors.contains_key(&server.path));
        assert!(manager.has_failed_order_since(before) && !manager.has_work());
    }

    const COMPOSE: &str = "services:\n  mc:\n    image: itzg/minecraft-server\n    container_name: mc\n    volumes:\n      - ./data:/data\n";

    fn with_docker(root: &Path) -> (Server, FakeDocker, Manager) {
        let folder: PathBuf = root.join("mc");
        fs::create_dir_all(folder.join("data/world")).unwrap();
        fs::write(folder.join("docker-compose.yml"), COMPOSE).unwrap();
        let fake = FakeDocker::new(&folder);
        let manager = manager(Docker::at(&fake.program()));
        (detect::detect(&folder).unwrap(), fake, manager)
    }

    #[test]
    fn its_container_goes_first_and_its_volumes_stay() {
        let root = tempfile::tempdir().unwrap();
        let (server, fake, manager) = with_docker(root.path());
        fake.answer("running\tUp 1 minute (healthy)");
        assert_eq!(code(manager.remove(&server, "mc")), "code:mustBeStopped");
        fake.answer("exited\tExited (0) 1 minute ago");
        manager.remove(&server, "mc").unwrap();
        let calls = fake.calls();
        assert!(calls.contains("--project-name mc down"), "{calls}");
        assert!(
            !calls.contains("-v") && !calls.contains("volume"),
            "{calls}"
        );
        assert!(!server.path.exists());
    }

    #[test]
    fn another_open_server_of_the_same_file_keeps_all_of_them() {
        let root = tempfile::tempdir().unwrap();
        let (server, fake, manager) = with_docker(root.path());
        let line = |name: &str, state: &str| {
            format!("{name}\t{state}\t\t{name}\tmc\t{}\n", server.path.display())
        };
        let both = line("mc", "exited") + &line("creative", "running");
        for open in [both, line("creative", "running")] {
            fake.write("ps.txt", &open);
            assert_eq!(code(manager.remove(&server, "mc")), "code:composeInUse");
        }
        assert!(server.path.is_dir() && !fake.calls().contains("down"));
    }

    #[test]
    fn nothing_goes_if_the_trash_cannot_take_it_or_the_world_is_in_a_volume() {
        let root = tempfile::tempdir().unwrap();
        let (server, fake, mut manager) = with_docker(root.path());
        fake.answer("exited\tExited (0) 1 minute ago");
        manager.trash.takes = |_, _| false;
        assert_eq!(code(manager.remove(&server, "mc")), "code:noTrash");
        // The app found the server before this change
        manager.trash.takes = |_, _| true;
        let hidden = COMPOSE.replace("./data:", "world:");
        fs::write(server.path.join("docker-compose.yml"), hidden).unwrap();
        assert_eq!(code(manager.remove(&server, "mc")), "code:worldInVolume");
        assert!(server.path.is_dir() && !fake.calls().contains("down"));
    }

    #[test]
    fn a_file_with_two_servers_keeps_both() {
        let root = tempfile::tempdir().unwrap();
        let (server, fake, manager) = with_docker(root.path());
        fake.answer("exited\tExited (0) 1 minute ago");
        let two = COMPOSE.to_owned() + "  creative:\n    image: itzg/minecraft-server\n";
        fs::write(server.path.join("docker-compose.yml"), two).unwrap();
        assert_eq!(code(manager.remove(&server, "mc")), "code:moreServers");
        assert!(server.path.is_dir() && !fake.calls().contains("down"));
    }

    #[test]
    fn a_volume_without_a_name_stops_it() {
        let root = tempfile::tempdir().unwrap();
        let (server, fake, manager) = with_docker(root.path());
        fake.answer("exited\tExited (0) 1 minute ago");
        let nameless = format!("bind \nvolume {}\n", "0a".repeat(32));
        fake.write("started.txt", &nameless);
        assert_eq!(code(manager.remove(&server, "mc")), "code:namelessVolume");
        assert!(server.path.is_dir() && !fake.calls().contains("down"));
        // This one stays in Docker, and its name says what it is
        fake.write("started.txt", "bind \nvolume mc_mods\n");
        manager.remove(&server, "mc").unwrap();
        assert!(!server.path.exists());
    }

    #[test]
    fn the_container_of_another_folder_with_the_same_project_stays() {
        let root = tempfile::tempdir().unwrap();
        let (server, fake, manager) = with_docker(root.path());
        let other = tempfile::tempdir().unwrap();
        // Somebody started the other folder, and Compose took the container of this one
        let line = |name: &str, state: &str, folder: &Path| {
            format!("{name}\t{state}\t\t{name}\tmc\t{}\n", folder.display())
        };
        let left = line("copies", "exited", &server.path);
        for state in ["running", "exited"] {
            fake.write("ps.txt", &(left.clone() + &line("mc", state, other.path())));
            let again = with_docker(root.path()).0;
            manager.remove(&again, "mc").unwrap();
            assert!(!again.path.exists());
            fs::remove_dir_all(root.path().join(".trash")).unwrap();
        }
        let calls = fake.calls();
        assert!(!calls.contains("down") && !calls.contains("rm "), "{calls}");

        // With a container of its own, all the ones of the project would go
        let again = with_docker(root.path()).0;
        let own = left.replace("copies", "mc");
        fake.write("ps.txt", &(own + &line("creative", "exited", other.path())));
        assert_eq!(code(manager.remove(&again, "mc")), "code:sameProject");
        assert!(again.path.is_dir() && !fake.calls().contains("down"));
    }

    #[test]
    fn a_file_that_compose_adds_alone_can_have_another_server() {
        let root = tempfile::tempdir().unwrap();
        let (server, fake, manager) = with_docker(root.path());
        fake.answer("exited\tExited (0) 1 minute ago");
        let other = server.path.join("compose.override.yml");
        fs::write(&other, COMPOSE.replace("  mc:", "  creative:")).unwrap();
        assert_eq!(code(manager.remove(&server, "mc")), "code:moreServers");
        // Only more options for the same one
        fs::write(&other, COMPOSE).unwrap();
        manager.remove(&server, "mc").unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_container_from_wsl_with_the_same_name_stays() {
        let root = tempfile::tempdir().unwrap();
        let (server, fake, manager) = with_docker(root.path());
        let other = "mc\texited\t\tmc\tmc\t/home/user/mc\n";
        fake.write("ps.txt", other);
        manager.remove(&server, "mc").unwrap();
        assert!(!server.path.exists());
        assert!(!fake.calls().contains("down") && !fake.calls().contains("rm mc"));

        fs::remove_dir_all(root.path().join(".trash")).unwrap();
        let (server, fake, manager) = with_docker(root.path());
        let own = format!("mc\texited\t\tmc\tmc\t{}\n", server.path.display());
        fake.write(
            "ps.txt",
            &(own + &other.replace("mc\texited", "creative\texited")),
        );
        assert_eq!(code(manager.remove(&server, "mc")), "code:sameProject");
    }

    #[cfg(windows)]
    #[test]
    fn a_container_that_wsl_created_in_this_folder_goes() {
        let root = tempfile::tempdir().unwrap();
        let (server, fake, manager) = with_docker(root.path());
        let path = server.path.canonicalize().unwrap();
        let path = path
            .to_string_lossy()
            .replace(r"\\?\", "")
            .replace('\\', "/");
        let (disk, rest) = path.split_once(":/").unwrap();
        let wsl = format!("/mnt/{}/{rest}", disk.to_lowercase());
        fake.write("ps.txt", &format!("mc\texited\t\tmc\tmc\t{wsl}\n"));
        manager.remove(&server, "mc").unwrap();
        assert!(fake.calls().contains("--project-name mc down"));
        assert!(!server.path.exists());
    }

    #[test]
    fn nothing_goes_while_something_else_uses_the_server() {
        let root = tempfile::tempdir().unwrap();
        let server = native(root.path(), "One");
        let manager = manager(Docker::default());
        let turn = lock(&manager.servers).begin_save(&server.path);
        assert!(turn.is_some());
        assert_eq!(code(manager.remove(&server, "One")), code(Err(busy())));
        drop(turn);
        lock(&manager.servers).is_shutting_down = true;
        assert_eq!(code(manager.remove(&server, "One")), code(Err(busy())));
        assert!(!manager.has_work() && server.path.is_dir());
        manager.cancel_shutdown();
        manager.remove(&server, "One").unwrap();
    }

    #[test]
    fn the_other_servers_do_not_wait_for_a_slow_trash() {
        let root = tempfile::tempdir().unwrap();
        let server = native(root.path(), "One");
        let other = native(root.path(), "Other");
        let manager = Manager {
            trash: Trash {
                takes: |_, _| true,
                put: |folder| {
                    // Not for ever, or a failure of the test would never end
                    let start = Instant::now();
                    while !folder.with_extension("go").exists() && start.elapsed().as_secs() < 10 {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    fs::remove_dir_all(folder)
                },
            },
            ..Manager::default()
        };
        let both = [server.clone(), other.clone()];
        manager.check(&both);
        std::thread::scope(|scope| {
            let removal = scope.spawn(|| manager.remove(&server, "One"));
            while !manager.has_work() {
                std::thread::yield_now();
            }
            let states = manager.check(&both);
            assert_eq!(states.len(), 2);
            assert_eq!(states[0].status, Status::Stopped(None));
            // Nothing begins on the one that goes
            assert_eq!(code(manager.back_up(&server, false)), code(Err(busy())));
            assert!(manager.delete_backup(&server, "a.zip").is_err());
            assert!(lock(&manager.servers).begin_save(&server.path).is_none());
            assert_eq!(code(manager.remove(&other, "Other")), code(Err(busy())));
            assert!(lock(&manager.servers).begin_save(&other.path).is_some());
            fs::write(root.path().join("One.go"), "").unwrap();
            removal.join().unwrap().unwrap();
        });
        assert!(!server.path.exists() && !manager.has_work());
        fs::write(root.path().join("Other.go"), "").unwrap();
        manager.remove(&other, "Other").unwrap();
    }

    #[test]
    fn a_new_server_with_the_same_name_has_nothing_of_the_old_one() {
        let root = tempfile::tempdir().unwrap();
        let server = native(root.path(), "One");
        let manager = manager(Docker::default());
        let file = root.path().join("hours.json");
        manager.set_play_hours_file(file.clone());
        manager.check(std::slice::from_ref(&server));
        let now = crate::manager::seconds_since_1970();
        lock(&manager.play_hours).add(&server.path, now, 3);
        manager.save_play_hours().unwrap();
        assert!(!manager.play_hours(&server).is_empty());
        lock(&manager.servers)
            .errors
            .insert(server.path.clone(), "old".into());
        manager.remove(&server, "One").unwrap();
        assert!(lock(&manager.servers).list.is_empty());

        // Also in the file, if the app ends now
        let after = Manager::default();
        after.set_play_hours_file(file);
        assert!(after.play_hours(&server).is_empty());
        let again = native(root.path(), "One");
        assert_eq!(manager.check(&[again])[0].error, None);
    }

    #[test]
    fn without_docker_or_with_an_error_of_it_nothing_goes() {
        let root = tempfile::tempdir().unwrap();
        let (server, fake, manager) = with_docker(root.path());
        fake.answer("exited\tExited (0) 1 minute ago");
        fake.write("error.txt", "no permission");
        assert_eq!(code(manager.remove(&server, "mc")), "no permission");
        fake.close(false);
        assert_eq!(code(manager.remove(&server, "mc")), "DockerClosed");
        assert!(server.path.join("docker-compose.yml").is_file());
    }
}
