// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a script is, whatever somebody does to the path that leads there, and what belongs to a file besides its content.
mod common;

use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;

use common::Scratch;
use ecrit_store::files::{NotSaved, Place, Saved, Step};

const NAME: &str = "Salt.fountain";

/// Saves over what is there, and looks whether it is there then.
fn save(script: &Path, new: &str) {
    let place = Place::find(script).unwrap();
    let old = place.read().unwrap();
    let saved = place.save(new.as_bytes(), &old).unwrap();
    assert_eq!(saved, Saved { other: None });
    assert_eq!(fs::read_to_string(script).unwrap(), new);
}

fn names_in(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).unwrap();
    let mut names: Vec<_> = entries
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort_unstable();
    names
}

/// The place of a script beside which a save has left a whole file, because the last step was refused.
fn with_something_left(script: &Path) -> Place {
    let place = Place::find(script).unwrap();
    let old = place.read().unwrap();
    let place = place.watched(Arc::new(|step| match step {
        Step::Remove(_) => Err(io::Error::other("trouble")),
        _ => Ok(()),
    }));
    place.save(b"with something left", &old).unwrap();
    place
}

#[test]
fn every_name_that_the_disk_takes_is_fine() {
    let scratch = Scratch::new("place");
    let long = "ü".repeat(122) + ".fountain";
    let mut names = vec![
        "Salt.fountain",
        " two  spaces",
        "-rf",
        ".hidden",
        "Ü 🌊 é.fountain",
        &long,
    ];
    if cfg!(unix) {
        names.extend([
            "line\nbreak",
            "\u{202e}back",
            "what?*:|\"<>",
            "ends with a dot.",
            "\u{1}",
        ]);
    }
    for name in names {
        let script = scratch.path().join(name);
        fs::write(&script, "old").unwrap();
        save(&script, "new");
        let place = with_something_left(&script);
        let [left] = &place.left().unwrap()[..] else {
            panic!("{name:?}: nothing is left");
        };
        assert_eq!(place.read_left(left).unwrap(), b"new");
        Place::find(&script).unwrap().remove_left(left).unwrap();
        fs::remove_file(&script).unwrap();
        assert_eq!(names_in(scratch.path()), [""; 0], "{name:?}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_name_that_is_no_text_is_fine_too() {
    use std::os::unix::ffi::OsStrExt;
    let scratch = Scratch::new("place");
    let script = scratch
        .path()
        .join(std::ffi::OsStr::from_bytes(b"\xff\xfe.fountain"));
    fs::write(&script, "old").unwrap();
    save(&script, "new");
    assert_eq!(with_something_left(&script).left().unwrap().len(), 1);
}

#[test]
fn a_script_of_any_length_is_read_and_saved() {
    let scratch = Scratch::new("place");
    let script = scratch.path().join(NAME);
    let line = "She waits for the ferry that has not come for years.\n";
    fs::write(&script, "").unwrap();
    save(&script, &line.repeat(1_500_000));
    save(&script, "");
}

#[test]
fn files_of_other_scripts_are_left_alone() {
    let scratch = Scratch::new("place");
    let ours = scratch.path().join(NAME);
    let other = scratch.path().join("Salt.fountain.fountain");
    for script in [&ours, &other] {
        fs::write(script, "old").unwrap();
    }
    with_something_left(&other);
    let foreign = [
        ".~Salt.fountain.tmp",
        ".~lock.Salt.fountain#",
        "~$Salt.fountain",
        ".~.tmp",
    ];
    for name in foreign {
        fs::write(scratch.path().join(name), "theirs").unwrap();
    }
    assert_eq!(Place::find(&ours).unwrap().left().unwrap(), []);
    assert_eq!(Place::find(&other).unwrap().left().unwrap().len(), 1);
}

/// Nobody is told that a file is not needed because the disk would not give it.
#[test]
fn what_is_left_and_cannot_be_read_may_be_whole() {
    let scratch = Scratch::new("place");
    let script = scratch.path().join(NAME);
    fs::write(&script, "old").unwrap();
    // It ends with nothing in the new file.
    let place = Place::find(&script).unwrap();
    let place = place.watched(Arc::new(|step| match step {
        Step::Write(_) | Step::Remove(_) => Err(io::Error::other("trouble")),
        _ => Ok(()),
    }));
    place.save(b"new", b"old").unwrap_err();
    let is_whole = |place: &Place| {
        place
            .left()
            .unwrap()
            .iter()
            .map(|left| left.is_whole)
            .collect()
    };
    let known: Vec<_> = is_whole(&place);
    assert_eq!(known, [false]);
    let place = Place::find(&script).unwrap();
    let place = place.watched(Arc::new(|step| match step {
        Step::Read(_) => Err(io::Error::other("trouble")),
        _ => Ok(()),
    }));
    let unknown: Vec<_> = is_whole(&place);
    assert_eq!(unknown, [true]);
}

#[test]
fn what_is_no_file_is_refused() {
    let scratch = Scratch::new("place");
    let script = scratch.path().join(NAME);
    fs::create_dir(&script).unwrap();
    let place = Place::find(&script).unwrap();
    assert!(place.read().is_err());
    assert!(matches!(place.save(b"new", b""), Err(NotSaved::Disk(_))));
    assert_eq!(names_in(scratch.path()), [NAME]);
    // The folder itself, and nothing at all.
    for nothing in [scratch.path().join(".."), "/".into(), "".into()] {
        let found = Place::find(&nothing).and_then(|place| place.read());
        assert!(found.is_err(), "{nothing:?}");
    }
    let nowhere = scratch.path().join("gone").join(NAME);
    assert_eq!(
        Place::find(&nowhere).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
}

/// Opening a pipe would wait for somebody to write into it.
#[cfg(unix)]
#[test]
fn a_pipe_does_not_hold_anything_up() {
    let scratch = Scratch::new("place");
    let script = scratch.path().join(NAME);
    let made = std::process::Command::new("mkfifo").arg(&script).status();
    assert!(made.unwrap().success());
    let place = Place::find(&script).unwrap();
    assert_eq!(
        place.read().unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    assert!(matches!(place.save(b"new", b""), Err(NotSaved::Disk(_))));
}

#[test]
fn a_folder_that_is_put_in_the_place_of_ours_gets_nothing() {
    let scratch = Scratch::new("place");
    let [ours, moved, other] = ["ours", "moved", "other"].map(|name| scratch.path().join(name));
    for folder in [&ours, &other] {
        fs::create_dir(folder).unwrap();
        fs::write(folder.join(NAME), "old").unwrap();
    }
    let place = Place::find(&ours.join(NAME)).unwrap();
    // Windows does not let anybody do that while the script is open.
    let is_moved = fs::rename(&ours, &moved).is_ok();
    assert_eq!(is_moved, !cfg!(windows));
    if is_moved {
        fs::rename(&other, &ours).unwrap();
    }
    place.save(b"new", b"old").unwrap();
    let (written, spared) = match is_moved {
        true => (&moved, &ours),
        false => (&ours, &other),
    };
    assert_eq!(fs::read(written.join(NAME)).unwrap(), b"new");
    assert_eq!(fs::read(spared.join(NAME)).unwrap(), b"old");
    assert_eq!(names_in(written), [NAME]);
    assert_eq!(names_in(spared), [NAME]);
}

#[cfg(windows)]
#[test]
fn a_folder_that_ours_is_in_cannot_be_moved_either() {
    let scratch = Scratch::new("place");
    let outer = scratch.path().join("outer");
    fs::create_dir_all(outer.join("inner")).unwrap();
    let script = outer.join("inner").join(NAME);
    fs::write(&script, "old").unwrap();
    let place = Place::find(&script).unwrap();
    assert!(fs::rename(&outer, scratch.path().join("moved")).is_err());
    drop(place);
    fs::rename(&outer, scratch.path().join("moved")).unwrap();
}

#[cfg(unix)]
mod links {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn a_link_that_the_writer_has_picked_is_followed_once() {
        let scratch = Scratch::new("place");
        let [here, there] = ["here", "there"].map(|name| scratch.path().join(name));
        fs::create_dir(&here).unwrap();
        fs::create_dir(&there).unwrap();
        let (link, script) = (here.join("Link.fountain"), there.join(NAME));
        fs::write(&script, "old").unwrap();
        // By way of another link, as in a folder of links.
        symlink("../there/Salt.fountain", here.join("second")).unwrap();
        symlink("second", &link).unwrap();
        let place = Place::find(&link).unwrap();
        assert_eq!(place.path(), fs::canonicalize(&script).unwrap());
        place.save(b"new", b"old").unwrap();
        assert_eq!(fs::read(&script).unwrap(), b"new");
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(names_in(&here), ["Link.fountain", "second"]);
        assert_eq!(names_in(&there), [NAME]);
        // Somebody turns it round.
        let victim = scratch.path().join("victim");
        fs::write(&victim, "new").unwrap();
        fs::remove_file(&link).unwrap();
        symlink(&victim, &link).unwrap();
        place.save(b"newer", b"new").unwrap();
        assert_eq!(fs::read(&script).unwrap(), b"newer");
        assert_eq!(fs::read(&victim).unwrap(), b"new");
        fs::remove_file(&victim).unwrap();
        assert!(Place::find(&link).is_err());
    }

    /// The script itself, before every step. Whatever the link leads to has the same content, so that nothing but the link
    /// gives it away.
    #[test]
    fn a_link_in_the_place_of_the_script_leads_nowhere() {
        for with_second_name in [false, true] {
            for number in 0..12 {
                let scratch = Scratch::new("place");
                let folder = scratch.path().join("ours");
                fs::create_dir(&folder).unwrap();
                let (script, victim) = (folder.join(NAME), scratch.path().join("victim"));
                fs::write(&script, "old").unwrap();
                fs::write(&victim, "old").unwrap();
                if with_second_name {
                    fs::hard_link(&script, scratch.path().join("second")).unwrap();
                }
                let count = std::sync::atomic::AtomicUsize::new(0);
                let (from, to) = (victim.clone(), script.clone());
                let place = Place::find(&script).unwrap().watched(Arc::new(move |_| {
                    if count.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == number {
                        fs::remove_file(&to)?;
                        symlink(&from, &to)?;
                    }
                    Ok(())
                }));
                let saved = place.save(b"new", b"old");
                assert_eq!(
                    fs::read(&victim).unwrap(),
                    b"old",
                    "step {number}: {saved:?}"
                );
                // The next look at it does not follow the link either.
                if fs::symlink_metadata(&script).unwrap().is_symlink() {
                    assert!(place.read().is_err());
                    assert!(place.save(b"new", b"old").is_err());
                } else {
                    let now = place.read().unwrap();
                    place.save(b"newer", &now).unwrap();
                }
                assert_eq!(fs::read(&victim).unwrap(), b"old", "step {number}");
            }
        }
    }

    #[test]
    fn a_link_with_the_name_of_something_left_is_not_touched() {
        let scratch = Scratch::new("place");
        let folder = scratch.path().join("ours");
        fs::create_dir(&folder).unwrap();
        let (script, victim) = (folder.join(NAME), scratch.path().join("victim"));
        fs::write(&script, "old").unwrap();
        fs::write(&victim, "a letter").unwrap();
        let place = with_something_left(&script);
        let left = place.left().unwrap().remove(0);
        let name = names_in(&folder).remove(0);
        fs::remove_file(folder.join(&name)).unwrap();
        symlink(&victim, folder.join(&name)).unwrap();
        assert!(place.read_left(&left).is_err() && place.remove_left(&left).is_err());
        assert_eq!(place.left().unwrap(), []);
        assert_eq!(fs::read(&victim).unwrap(), b"a letter");
    }
}

#[cfg(unix)]
mod what_belongs_to_a_file {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    use super::*;

    #[test]
    fn permissions_stay_and_nobody_else_can_read_the_new_file_before() {
        let scratch = Scratch::new("place");
        let script = scratch.path().join(NAME);
        for mode in [0o600, 0o644, 0o664, 0o666, 0o640, 0o755, 0o200] {
            fs::write(&script, "old").unwrap();
            fs::set_permissions(&script, fs::Permissions::from_mode(mode)).unwrap();
            // With 200 it can be written and not read, so nothing is known of it. Only the administrator can read it then.
            let can_read = fs::read(&script).is_ok();
            assert!(can_read || mode == 0o200);
            let place = Place::find(&script).unwrap().watched(Arc::new(|step| {
                if let Step::MakeAlike(new) = step {
                    let mode = fs::metadata(new)?.permissions().mode();
                    assert!(cfg!(target_os = "macos") || mode & 0o077 == 0, "{mode:o}");
                }
                Ok(())
            }));
            let saved = place.save(b"new", b"old");
            assert_eq!(saved.is_ok(), can_read, "{mode:o}: {saved:?}");
            let now = fs::metadata(&script).unwrap().permissions().mode();
            assert_eq!(now & 0o7777, mode);
            fs::remove_file(&script).unwrap();
        }
    }

    /// The groups of whoever runs this, as far as there are several.
    #[test]
    fn the_group_stays() {
        let scratch = Scratch::new("place");
        let script = scratch.path().join(NAME);
        let groups = std::process::Command::new("id").arg("-G").output().unwrap();
        let groups = String::from_utf8(groups.stdout).unwrap();
        for group in groups
            .split_whitespace()
            .map(|group| group.parse().unwrap())
        {
            fs::write(&script, "old").unwrap();
            if std::os::unix::fs::chown(&script, None, Some(group)).is_err() {
                // Not every group of this list can be given in a container.
                continue;
            }
            let before = fs::metadata(&script).unwrap().ino();
            save(&script, "new");
            let now = fs::metadata(&script).unwrap();
            assert_eq!(now.gid(), group);
            // The new file got it, so nothing was written in place.
            assert_ne!(now.ino(), before);
        }
    }

    /// A swap gives a new file. Writing in place keeps the old one, which its other names need.
    #[test]
    fn other_names_of_a_file_stay_its_names() {
        let scratch = Scratch::new("place");
        let (script, second) = (scratch.path().join(NAME), scratch.path().join("second"));
        fs::write(&script, "old").unwrap();
        let number = || fs::metadata(&script).unwrap().ino();
        let before = number();
        save(&script, "new");
        assert_ne!(number(), before);
        fs::hard_link(&script, &second).unwrap();
        let before = number();
        save(&script, "with two names");
        assert_eq!(number(), before);
        assert_eq!(fs::read(&second).unwrap(), b"with two names");
    }

    /// The administrator may do that all the same, so there is nothing to see then.
    #[test]
    fn a_folder_that_takes_no_new_files_gives_an_error() {
        let scratch = Scratch::new("place");
        let folder = scratch.path().join("closed");
        fs::create_dir(&folder).unwrap();
        let script = folder.join(NAME);
        fs::write(&script, "old").unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        let saved = Place::find(&script).unwrap().save(b"new", b"old");
        let is_open = fs::write(folder.join("more"), "").is_ok();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        match saved {
            Err(NotSaved::Disk(error)) => {
                assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
                assert_eq!(fs::read(&script).unwrap(), b"old");
                assert_eq!(names_in(&folder), [NAME]);
            }
            saved => assert!(is_open, "{saved:?}"),
        }
    }
}

#[cfg(target_os = "linux")]
mod attributes {
    use std::ffi::CStr;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    use rustix::fs::{XattrFlags, getxattr, setxattr};

    use super::*;

    const ACCESS_LIST: &CStr = c"system.posix_acl_access";

    fn get(file: &Path, name: &CStr) -> Option<Vec<u8>> {
        let mut value = [0; 1_000];
        let size = getxattr(file, name, &mut value).ok()?;
        Some(value[..size].to_vec())
    }

    fn set(file: &Path, name: &CStr, value: &[u8]) {
        setxattr(file, name, value, XattrFlags::empty()).unwrap();
    }

    /// The owner may do everything, user 4711 may read, the group nothing.
    fn list() -> Vec<u8> {
        let nobody = u32::MAX;
        let entries = [
            (1, 6, nobody),
            (2, 4, 4711),
            (4, 0, nobody),
            (16, 4, nobody),
            (32, 0, nobody),
        ];
        let mut list = 2_u32.to_le_bytes().to_vec();
        for (kind, may, who) in entries {
            list.extend(u16::to_le_bytes(kind));
            list.extend(u16::to_le_bytes(may));
            list.extend(u32::to_le_bytes(who));
        }
        list
    }

    #[test]
    fn attributes_and_access_lists_go_over_to_the_new_file() {
        let scratch = Scratch::new("place");
        let script = scratch.path().join(NAME);
        fs::write(&script, "old").unwrap();
        let before = fs::metadata(&script).unwrap().ino();
        set(&script, c"user.xdg.tags", "draft,ü".as_bytes());
        set(&script, c"user.empty", b"");
        set(&script, ACCESS_LIST, &list());
        save(&script, "new");
        assert_ne!(
            fs::metadata(&script).unwrap().ino(),
            before,
            "it was not swapped"
        );
        assert_eq!(
            get(&script, c"user.xdg.tags").unwrap(),
            "draft,ü".as_bytes()
        );
        assert_eq!(get(&script, c"user.empty").unwrap(), b"");
        assert_eq!(get(&script, ACCESS_LIST).unwrap(), list());
        assert_eq!(
            fs::metadata(&script).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }

    /// What the folder gives to every new file is not what the script had.
    #[test]
    fn a_script_without_an_access_list_gets_none() {
        let scratch = Scratch::new("place");
        let script = scratch.path().join(NAME);
        fs::write(&script, "old").unwrap();
        set(scratch.path(), c"system.posix_acl_default", &list());
        let before = fs::metadata(&script).unwrap();
        save(&script, "new");
        let after = fs::metadata(&script).unwrap();
        assert_ne!(after.ino(), before.ino(), "it was not swapped");
        assert_eq!(after.mode(), before.mode());
        assert_eq!(get(&script, ACCESS_LIST), None);
    }
}

#[cfg(target_os = "macos")]
mod attributes {
    use std::os::unix::fs::MetadataExt;
    use std::process::Command;

    use super::*;

    fn said_by(program: &str, more: &[&str], file: &Path) -> String {
        let done = Command::new(program).args(more).arg(file).output().unwrap();
        assert!(done.status.success(), "{program} {more:?}: {done:?}");
        String::from_utf8(done.stdout).unwrap()
    }

    /// Without the first line, which has the size and the time.
    fn access_list(file: &Path) -> Vec<String> {
        let said = said_by("ls", &["-le"], file);
        said.lines().skip(1).map(str::to_owned).collect()
    }

    #[test]
    fn everything_goes_over_to_the_new_file_and_nothing_doubles() {
        let scratch = Scratch::new("place");
        let script = scratch.path().join(NAME);
        said_by(
            "chmod",
            &["+a", "everyone allow read,file_inherit"],
            scratch.path(),
        );
        fs::write(&script, "old").unwrap();
        said_by("chmod", &["+a", "guest deny write"], &script);
        said_by(
            "xattr",
            &["-w", "com.apple.metadata:kMDItemComment", "draft"],
            &script,
        );
        let list = access_list(&script);
        assert_eq!(list.len(), 2, "{list:?}");
        let before = fs::metadata(&script).unwrap();
        for round in 0..3 {
            save(&script, &format!("round {round}"));
        }
        let after = fs::metadata(&script).unwrap();
        assert_ne!(after.ino(), before.ino(), "it was not swapped");
        assert_eq!(after.created().unwrap(), before.created().unwrap());
        assert_eq!(access_list(&script), list);
        let comment = said_by(
            "xattr",
            &["-p", "com.apple.metadata:kMDItemComment"],
            &script,
        );
        assert_eq!(comment.trim(), "draft");
    }
}

#[cfg(windows)]
mod on_windows {
    use std::fs::OpenOptions;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::time::Duration;

    use super::*;

    /// As a virus scanner does it, that lets others read at most.
    fn held(script: &Path) -> io::Result<fs::File> {
        OpenOptions::new().read(true).share_mode(1).open(script)
    }

    #[test]
    fn a_script_that_is_held_for_a_moment_is_saved_all_the_same() {
        let scratch = Scratch::new("place");
        let script = scratch.path().join(NAME);
        for with_second_name in [false, true] {
            fs::write(&script, "old").unwrap();
            if with_second_name {
                fs::hard_link(&script, scratch.path().join("second")).unwrap();
            }
            let scanner = held(&script).unwrap();
            let place = Place::find(&script).unwrap();
            let end = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(700));
                drop(scanner);
            });
            assert_eq!(place.save(b"new", b"old").unwrap(), Saved { other: None });
            end.join().unwrap();
            assert_eq!(place.read().unwrap(), b"new");
        }
    }

    #[test]
    fn what_is_left_is_found_while_somebody_holds_it() {
        let scratch = Scratch::new("place");
        let script = scratch.path().join(NAME);
        fs::write(&script, "old").unwrap();
        let place = Place::find(&script).unwrap();
        let place = place.watched(Arc::new(|step| match step {
            Step::Remove(_) => Err(io::Error::other("trouble")),
            _ => Ok(()),
        }));
        place.save(b"new", b"old").unwrap();
        let names = names_in(scratch.path());
        let left = names.iter().find(|name| *name != NAME).unwrap();
        let hold = || {
            let mut how = OpenOptions::new();
            how.read(true).share_mode(0);
            how.open(scratch.path().join(left)).unwrap()
        };
        let scanner = hold();
        let end = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(700));
            drop(scanner);
        });
        assert_eq!(place.left().unwrap().len(), 1);
        end.join().unwrap();
        let _scanner = hold();
        place.left().unwrap_err();
    }

    /// From before every step on, if it gets it then, so that also the swap itself is refused.
    #[test]
    fn a_script_that_stays_held_is_not_harmed() {
        for number in 0..8 {
            let scratch = Scratch::new("place");
            let script = scratch.path().join(NAME);
            fs::write(&script, "old").unwrap();
            let scanner = Arc::new(std::sync::Mutex::new(None));
            let (hand, at, count) = (
                Arc::clone(&scanner),
                script.clone(),
                std::sync::Mutex::new(0),
            );
            let place = Place::find(&script).unwrap().watched(Arc::new(move |_| {
                let mut count = count.lock().unwrap();
                if *count == number {
                    *hand.lock().unwrap() = held(&at).ok();
                }
                *count += 1;
                Ok(())
            }));
            let saved = place.save(b"new", b"old");
            let now = fs::read(&script).unwrap();
            match saved {
                Ok(_) => assert_eq!(now, b"new", "step {number}"),
                Err(NotSaved::InUse) => assert!(now == b"old" || now == b"new", "step {number}"),
                Err(error) => panic!("step {number}: {error:?}"),
            }
            if now == b"old" {
                assert_eq!(names_in(scratch.path()), [NAME], "step {number}");
            }
            *scanner.lock().unwrap() = None;
            place.save(b"newer", &now).unwrap();
        }
    }

    #[test]
    fn what_belongs_to_a_file_goes_over_to_the_new_one() {
        let scratch = Scratch::new("place");
        let script = scratch.path().join(NAME);
        fs::write(&script, "old").unwrap();
        let stream = scratch.path().join(format!("{NAME}:tags"));
        fs::write(&stream, "draft").unwrap();
        let before = fs::metadata(&script).unwrap().creation_time();
        std::thread::sleep(Duration::from_millis(50));
        save(&script, "new");
        assert_eq!(fs::metadata(&script).unwrap().creation_time(), before);
        assert_eq!(fs::read(&stream).unwrap(), b"draft");
    }
}
