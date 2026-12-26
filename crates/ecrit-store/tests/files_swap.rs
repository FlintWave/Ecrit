// SPDX-License-Identifier: GPL-3.0-or-later
//! Saving a script: after every single step the old or the new one is there as a whole, whatever the disk refuses, whoever
//! else writes, and wherever it ends.
mod common;

use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::{Scratch, fill};
use ecrit_store::files::{NotSaved, Place, Saved, Step, Watch};

const NAME: &str = "Salt.fountain";

/// Text that is so many bytes long, and different from any other all the way.
fn text(word: &str, size: usize) -> Vec<u8> {
    let lines = (0..).map(|n| format!("{word} {n}\n"));
    let mut text: String = lines.take(size / word.len() + 1).collect();
    text.truncate(size);
    text.into_bytes()
}

/// What stands in the way of a swap, or nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Usual,
    /// The script has a second name.
    TwoNames,
    /// The system does not swap there.
    Refused,
    /// The new file cannot get everything that the script has.
    #[cfg(target_os = "linux")]
    Unlike,
    /// A program in a Flatpak that sees only this file.
    #[cfg(target_os = "linux")]
    OnlyFile,
}

const CASES: &[Case] = &[
    Case::Usual,
    Case::TwoNames,
    Case::Refused,
    #[cfg(target_os = "linux")]
    Case::Unlike,
    #[cfg(target_os = "linux")]
    Case::OnlyFile,
];

/// What happens before one of the steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Trouble {
    /// The disk refuses this step, and no other.
    Refuse,
    /// The program ends there. Nothing is done any more.
    End,
    /// Another program writes over the script.
    WrittenOver,
    /// Another program puts another file there.
    Replaced,
}

/// A script in a folder of its own, and what is done to it.
struct Desk {
    scratch: Scratch,
    case: Case,
    old: Vec<u8>,
    new: Vec<u8>,
    theirs: Vec<u8>,
}

/// How a save went in which there was trouble.
struct Went {
    place: Place,
    result: Result<Saved, NotSaved>,
    /// Before which step it was. Nothing if there were not so many.
    at: Option<Step>,
    /// Whether the other program could write. Windows keeps it out while the script is written in place.
    is_theirs_written: bool,
}

impl Desk {
    fn new(case: Case, old: usize, new: usize) -> Self {
        let desk = Self {
            scratch: Scratch::new("swap"),
            case,
            old: text("old", old),
            new: text("new", new),
            theirs: text("theirs", 100_000),
        };
        fs::write(desk.script(), &desk.old).unwrap();
        if case == Case::TwoNames {
            fs::hard_link(desk.script(), desk.second_name()).unwrap();
        }
        desk
    }

    fn script(&self) -> PathBuf {
        self.scratch.path().join(NAME)
    }

    fn second_name(&self) -> PathBuf {
        self.scratch.path().join("Second name.fountain")
    }

    /// What this case does by itself at a step.
    fn act(&self) -> impl Fn(&Step) -> io::Result<()> + Send + Sync + use<> {
        let case = self.case;
        move |step| match (case, step) {
            (Case::Refused, Step::Swap(_)) => Err(io::ErrorKind::InvalidInput.into()),
            #[cfg(target_os = "linux")]
            (Case::Unlike, Step::MakeAlike(new)) => {
                attach(new, c"user.more", b"x");
                Ok(())
            }
            #[cfg(target_os = "linux")]
            (Case::OnlyFile, Step::MakeAlike(new)) => {
                let real = b"/home/somebody/.xdp-Salt.fountain-Ab12Cd";
                attach(new, c"user.document-portal.host-path", real);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn place(&self, watch: Watch) -> Place {
        Place::find(&self.script()).unwrap().watched(watch)
    }

    /// Saves with trouble before the step of this number.
    fn save(&self, trouble: Trouble, number: usize) -> Went {
        let act = self.act();
        let (script, theirs) = (self.script(), self.theirs.clone());
        let count = AtomicUsize::new(0);
        let found = Arc::new((Mutex::new(None), AtomicBool::new(false)));
        let seen = Arc::clone(&found);
        let place = self.place(Arc::new(move |step| {
            let now = count.fetch_add(1, Ordering::Relaxed);
            if now == number {
                *seen.0.lock().unwrap() = Some(step.clone());
                let is_written = match trouble {
                    Trouble::Refuse | Trouble::End => return Err(io::Error::other("trouble")),
                    Trouble::WrittenOver => fs::write(&script, &theirs),
                    Trouble::Replaced => {
                        let new = script.with_extension("theirs");
                        fs::write(&new, &theirs).and_then(|()| fs::rename(&new, &script))
                    }
                };
                seen.1.store(is_written.is_ok(), Ordering::Relaxed);
            }
            if now > number && trouble == Trouble::End {
                return Err(io::Error::other("nobody is there any more"));
            }
            act(step)
        }));
        let result = place.save(&self.new, &self.old);
        let at = found.0.lock().unwrap().clone();
        Went {
            place,
            result,
            at,
            is_theirs_written: found.1.load(Ordering::Relaxed),
        }
    }

    /// The names in the folder, apart from those that were there before.
    fn beside(&self) -> Vec<String> {
        let entries = fs::read_dir(self.scratch.path()).unwrap();
        let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let known = [NAME, "Second name.fountain", "Salt.theirs"];
        names.filter(|name| !known.contains(&&**name)).collect()
    }
}

#[cfg(target_os = "linux")]
fn attach(path: &std::path::Path, name: &std::ffi::CStr, value: &[u8]) {
    rustix::fs::setxattr(path, name, value, rustix::fs::XattrFlags::empty()).unwrap();
}

/// Every case with a script that gets longer and with one that gets shorter, in several pieces each.
fn desks() -> impl Iterator<Item = Desk> {
    let sizes = [(100_000, 150_000), (150_000, 70_000), (0, 10), (10, 0)];
    let cases = CASES.iter();
    cases.flat_map(move |case| sizes.map(|(old, new)| Desk::new(*case, old, new)))
}

/// Takes the names of this one run out of a step.
fn short(step: &Step) -> String {
    let name = |path: &PathBuf| match path.to_str().unwrap() {
        path if path.ends_with(NAME) => "script",
        path if path.ends_with(".new.tmp") => "new",
        path if path.ends_with(".whole.tmp") => "whole",
        path => panic!("{path}"),
    };
    match step {
        Step::Read(path) => format!("read {}", name(path)),
        Step::Create(path) => format!("create {}", name(path)),
        Step::Write(path) => format!("write {}", name(path)),
        Step::MakeAlike(path) => format!("make alike {}", name(path)),
        Step::Cut(path) => format!("cut {}", name(path)),
        Step::Flush(path) => format!("flush {}", name(path)),
        Step::FlushNames => "flush names".to_owned(),
        Step::Rename(from, to) => format!("rename {} {}", name(from), name(to)),
        Step::Swap(out) => format!("swap {}", name(out)),
        Step::Remove(path) => format!("remove {}", name(path)),
    }
}

#[test]
fn a_save_takes_these_steps_in_this_order() {
    let beside = "read script, create new, write new, write new, make alike new, flush new";
    // Longer first, then what was there, then the check by the name that counts.
    let over = "flush names, read script, write script, write script, write script, flush script, \
                read script";
    let settled = "read script, flush script, flush names";
    let swap = match cfg!(windows) {
        true => "swap whole",
        false => "rename new whole, swap whole",
    };
    let trades = match cfg!(windows) {
        true => "remove new",
        false => "remove whole",
    };
    for &case in CASES {
        let expected = match case {
            Case::Usual => format!("{beside}, {swap}, {settled}, read whole, remove whole"),
            Case::Refused => format!("{beside}, {swap}, {over}, {trades}"),
            #[cfg(target_os = "linux")]
            Case::OnlyFile => {
                format!("{beside}, read script, rename new script, {settled}")
            }
            _ => format!("{beside}, {over}, remove new, flush names"),
        };
        let desk = Desk::new(case, 70_000, 100_000);
        let steps = Arc::new(Mutex::new(vec![]));
        let seen = Arc::clone(&steps);
        let act = desk.act();
        let place = desk.place(Arc::new(move |step| {
            seen.lock().unwrap().push(short(step));
            act(step)
        }));
        let saved = place.save(&desk.new, &desk.old).unwrap();
        assert_eq!(saved, Saved { other: None });
        assert_eq!(steps.lock().unwrap().join(", "), expected, "{case:?}");
        assert_eq!(fs::read(desk.script()).unwrap(), desk.new);
        assert_eq!(desk.beside(), [""; 0]);
        if case == Case::TwoNames {
            assert_eq!(fs::read(desk.second_name()).unwrap(), desk.new);
        }
    }
}

/// Opens the folder again, as after a crash, and looks at everything in it. The script has to be whole, or what is left
/// beside it. Then the script is put right and the rest removed. Returns the script, and what whole files were left.
fn opens_again(desk: &Desk, about: &str) -> (Vec<u8>, Vec<Vec<u8>>) {
    let place = Place::find(&desk.script()).unwrap();
    let script = place.read().unwrap();
    let is_known = |content: &Vec<u8>| [&desk.old, &desk.new, &desk.theirs].contains(&content);
    let left = place.left().unwrap();
    assert_eq!(
        left.len(),
        desk.beside().len(),
        "{about}: something unknown is left"
    );
    let mut whole = vec![];
    for left in &left {
        let content = place.read_left(left).unwrap();
        if left.is_whole {
            assert!(is_known(&content), "{about}: called whole, and is not");
            whole.push(content);
        } else {
            assert!(
                is_known(&script),
                "{about}: the script was touched too early"
            );
        }
    }
    if !is_known(&script) {
        // It was being written over. Then the spare has all of the new one.
        assert!(whole.contains(&desk.new), "{about}: nothing is whole");
        place.save(&desk.new, &script).unwrap();
        assert_eq!(place.read().unwrap(), desk.new);
    }
    for left in &left {
        place.remove_left(left).unwrap();
    }
    assert_eq!(desk.beside(), [""; 0], "{about}");
    (script, whole)
}

#[test]
fn after_an_end_at_any_step_a_whole_script_is_there() {
    for (case, old, new) in desks().map(|desk| (desk.case, desk.old.len(), desk.new.len())) {
        let mut number = 0;
        loop {
            let desk = Desk::new(case, old, new);
            let went = desk.save(Trouble::End, number);
            let Some(step) = went.at else {
                assert_eq!(went.result.unwrap(), Saved { other: None });
                break;
            };
            let about = format!("{case:?} {old} {new}, before {}", short(&step));
            let (script, whole) = opens_again(&desk, &about);
            if went.result.is_ok() {
                assert_eq!(script, desk.new, "{about}: it was not saved");
            }
            assert!(script == desk.new || script == desk.old || whole == [desk.new.clone()]);
            number += 1;
        }
        assert!(number > 8, "{case:?}: only {number} steps");
    }
}

#[test]
fn a_step_that_the_disk_refuses_costs_nothing_and_the_next_save_works() {
    for (case, old, new) in desks().map(|desk| (desk.case, desk.old.len(), desk.new.len())) {
        for number in 0.. {
            let desk = Desk::new(case, old, new);
            let went = desk.save(Trouble::Refuse, number);
            let Some(step) = went.at else {
                break;
            };
            let about = format!("{case:?} {old} {new}, before {}", short(&step));
            let script = fs::read(desk.script()).unwrap();
            match went.result {
                Ok(saved) => {
                    assert_eq!(script, desk.new, "{about}: it was not saved");
                    // What was swapped out could not be read, so nobody knows whether it is needed.
                    let is_kept = short(&step) == "read whole";
                    assert_eq!(saved.other.is_some(), is_kept, "{about}");
                    let is_left = is_kept || short(&step).starts_with("remove");
                    assert_eq!(desk.beside().len(), usize::from(is_left), "{about}");
                }
                Err(NotSaved::Disk(_)) if script == desk.old => {
                    assert_eq!(desk.beside(), [""; 0], "{about}");
                }
                Err(NotSaved::Disk(_)) => assert_eq!(script, desk.new, "{about}"),
                Err(error) => panic!("{about}: {error:?}"),
            }
            let newer = text("newer", new + 1);
            let saved = went.place.save(&newer, &script).unwrap();
            assert_eq!(saved, Saved { other: None });
            assert_eq!(fs::read(desk.script()).unwrap(), newer, "{about}");
            for left in went.place.left().unwrap() {
                went.place.remove_left(&left).unwrap();
            }
            assert_eq!(desk.beside(), [""; 0], "{about}");
        }
    }
}

/// As a full disk does where also what is written over needs new room. Everything else still works.
#[test]
fn a_script_that_can_be_written_only_in_part_is_put_back_or_whole_beside_it() {
    let mut kept_beside = 0;
    for (case, old, new) in desks().map(|desk| (desk.case, desk.old.len(), desk.new.len())) {
        for number in 0.. {
            let desk = Desk::new(case, old, new);
            let (script, act) = (desk.script(), desk.act());
            let count = Arc::new(AtomicUsize::new(0));
            let writes = Arc::clone(&count);
            let place = desk.place(Arc::new(move |step| {
                let is_it = matches!(step, Step::Write(path) if *path == script);
                match is_it && writes.fetch_add(1, Ordering::Relaxed) >= number {
                    true => Err(io::ErrorKind::StorageFull.into()),
                    false => act(step),
                }
            }));
            let result = place.save(&desk.new, &desk.old);
            if count.load(Ordering::Relaxed) <= number {
                assert_eq!(result.unwrap(), Saved { other: None });
                break;
            }
            let about = format!("{case:?} {old} {new}, after {number} pieces");
            assert!(matches!(result, Err(NotSaved::Disk(_))), "{about}");
            let (script, whole) = opens_again(&desk, &about);
            let longer = new.saturating_sub(old).div_ceil(1 << 16);
            if number <= longer {
                // Only what is behind the old end was written.
                assert_eq!(script, desk.old, "{about}");
            }
            if script == desk.old {
                assert!(whole.is_empty(), "{about}");
            } else {
                assert!(
                    matches!(&whole[..], [spare] if *spare == desk.new),
                    "{about}"
                );
                kept_beside += 1;
            }
        }
    }
    assert!(kept_beside > 0);
}

#[test]
fn what_another_program_saves_meanwhile_is_kept() {
    for (case, old, new) in desks().map(|desk| (desk.case, desk.old.len(), desk.new.len())) {
        for trouble in [Trouble::WrittenOver, Trouble::Replaced] {
            for number in 0.. {
                let desk = Desk::new(case, old, new);
                let went = desk.save(trouble, number);
                let Some(step) = went.at else {
                    break;
                };
                let step = short(&step);
                let about = format!("{case:?} {old} {new}, {trouble:?} before {step}");
                let other = went
                    .result
                    .as_ref()
                    .ok()
                    .and_then(|saved| saved.other.clone());
                let other = other.map(|left| went.place.read_left(&left).unwrap());
                let (script, whole) = opens_again(&desk, &about);
                if cfg!(windows) && !went.is_theirs_written {
                    continue;
                }
                assert!(went.is_theirs_written, "{about}");
                if other.is_some() {
                    assert_eq!(other.as_ref(), Some(&desk.theirs), "{about}");
                }
                let is_kept = script == desk.theirs || whole.contains(&desk.theirs);
                // The gaps that are left, as the design says. The new script is whole in all of them.
                let is_gap = match step.as_str() {
                    "write script" | "cut script" => trouble == Trouble::WrittenOver,
                    "rename new script" => true,
                    #[cfg(target_os = "linux")]
                    "read script" => case == Case::OnlyFile && trouble == Trouble::Replaced,
                    _ => false,
                };
                assert!(is_kept || is_gap, "{about}: it is gone");
                // Nobody is told that all is well when something else is there, unless that came after the last look. The
                // script is open already when it is read, so another file with its name shows only at the next one.
                if went.result.is_ok_and(|saved| saved.other.is_none()) && script != desk.new {
                    let is_late = match step.as_str() {
                        "read script" => trouble == Trouble::Replaced,
                        "flush script" | "flush names" | "read whole" => true,
                        step => step.starts_with("remove"),
                    };
                    assert!(is_late, "{about}");
                }
            }
        }
    }
}

#[test]
fn nothing_is_written_when_the_script_is_not_what_it_was() {
    for &case in CASES {
        let desk = Desk::new(case, 100, 200);
        let steps = Arc::new(Mutex::new(vec![]));
        let seen = Arc::clone(&steps);
        let place = desk.place(Arc::new(move |step| {
            seen.lock().unwrap().push(short(step));
            Ok(())
        }));
        let saved = place.save(&desk.new, b"something else");
        assert!(matches!(saved, Err(NotSaved::Changed)), "{saved:?}");
        fs::remove_file(desk.script()).unwrap();
        let saved = place.save(&desk.new, &desk.old);
        assert!(matches!(saved, Err(NotSaved::Gone)), "{saved:?}");
        assert_eq!(*steps.lock().unwrap(), ["read script"]);
        assert_eq!(desk.beside(), [""; 0]);
    }
}

#[test]
fn a_script_that_may_not_be_written_is_not() {
    let desk = Desk::new(Case::Usual, 100, 200);
    let mut permissions = fs::metadata(desk.script()).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(desk.script(), permissions.clone()).unwrap();
    let place = Place::find(&desk.script()).unwrap();
    let saved = place.save(&desk.new, &desk.old);
    assert!(matches!(saved, Err(NotSaved::ReadOnly)), "{saved:?}");
    assert_eq!(place.read().unwrap(), desk.old);
    assert_eq!(desk.beside(), [""; 0]);
    #[allow(clippy::permissions_set_readonly_false)] // Otherwise Windows cannot remove it.
    permissions.set_readonly(false);
    fs::set_permissions(desk.script(), permissions).unwrap();
    place.save(&desk.new, &desk.old).unwrap();
}

/// Several threads at once, all from what was there first.
#[test]
fn of_two_saves_at_the_same_time_one_wins() {
    for &case in CASES {
        let desk = Desk::new(case, 100_000, 100_000);
        let act = desk.act();
        let place = desk.place(Arc::new(act));
        let texts = [
            text("one", 90_000),
            text("two", 110_000),
            text("three", 80_000),
        ];
        let saved: Vec<_> = std::thread::scope(|scope| {
            let mut threads = vec![];
            for text in &texts {
                threads.push(scope.spawn(|| place.save(text, &desk.old)));
            }
            let threads = threads.into_iter();
            threads.map(|thread| thread.join().unwrap()).collect()
        });
        let won: Vec<_> = saved.iter().map(Result::is_ok).collect();
        assert_eq!(
            won.iter().filter(|won| **won).count(),
            1,
            "{case:?}: {saved:?}"
        );
        let refused = saved.iter().filter_map(|saved| saved.as_ref().err());
        assert_eq!(
            refused
                .filter(|error| matches!(error, NotSaved::Changed))
                .count(),
            2
        );
        let first = won.iter().position(|won| *won).unwrap();
        assert_eq!(place.read().unwrap(), texts[first]);
        assert_eq!(desk.beside(), [""; 0]);
    }
}

/// The disk is really full, with room for a part of what a save needs. This needs a small one of its own, and
/// `tests/full-disk.sh` makes that.
#[test]
fn a_full_disk_costs_nothing_of_the_script() {
    let Some(disk) = std::env::var_os("ECRIT_SMALL_DISK") else {
        return;
    };
    let disk = PathBuf::from(disk);
    let filler = disk.join("filler");
    // The file beside it needs 200,000 bytes, and what is written in place 100,000 more.
    for case in [Case::Usual, Case::TwoNames] {
        let mut refused = [0, 0];
        for room in (0..400_000).step_by(8_192) {
            let desk = Desk::new(case, 100_000, 200_000);
            assert!(desk.script().starts_with(&disk));
            fill(&filler, room);
            let was_written = Arc::new(AtomicBool::new(false));
            let (script, is_written) = (desk.script(), Arc::clone(&was_written));
            let place = desk.place(Arc::new(move |step| {
                let is_now = matches!(step, Step::Write(path) if *path == script);
                is_written.fetch_or(is_now, Ordering::Relaxed);
                Ok(())
            }));
            let about = format!("{case:?} with room for {room}");
            match place.save(&desk.new, &desk.old) {
                Ok(saved) => {
                    assert_eq!(saved, Saved { other: None }, "{about}");
                    assert_eq!(place.read().unwrap(), desk.new, "{about}");
                }
                Err(NotSaved::Disk(error)) => {
                    assert_eq!(error.kind(), io::ErrorKind::StorageFull, "{about}");
                    assert_eq!(place.read().unwrap(), desk.old, "{about}");
                    refused[usize::from(was_written.load(Ordering::Relaxed))] += 1;
                }
                Err(error) => panic!("{about}: {error:?}"),
            }
            assert_eq!(desk.beside(), [""; 0], "{about}");
            fs::remove_file(&filler).unwrap();
            let now = place.read().unwrap();
            place.save(b"newer", &now).unwrap();
        }
        assert!(refused[0] > 20, "{case:?}: {refused:?}");
        // Only what is written in place can be refused after the file beside it is there.
        assert_eq!(
            refused[1] > 5,
            case == Case::TwoNames,
            "{case:?}: {refused:?}"
        );
    }
}

/// Windows can stop half way through a swap.
#[test]
fn a_script_that_is_only_there_under_another_name_gets_its_own_back() {
    let desk = Desk::new(Case::Usual, 100, 200);
    let went = desk.save(Trouble::End, usize::MAX);
    went.result.unwrap();
    // A save that ended just before its last step, and then the name of the script is gone.
    let desk = Desk::new(Case::Usual, 100, 200);
    let place = desk.place(Arc::new(|step| match step {
        Step::Remove(_) => Err(io::Error::other("trouble")),
        _ => Ok(()),
    }));
    place.save(&desk.new, &desk.old).unwrap();
    let [left] = &place.left().unwrap()[..] else {
        panic!("nothing is left");
    };
    // It never takes the place of a script that is there.
    assert!(place.put_back(left).is_err());
    assert_eq!(place.read().unwrap(), desk.new);
    fs::remove_file(desk.script()).unwrap();
    let place = Place::find(&desk.script()).unwrap();
    assert_eq!(place.read().unwrap_err().kind(), io::ErrorKind::NotFound);
    let [left] = &place.left().unwrap()[..] else {
        panic!("nothing is left");
    };
    assert!(left.is_whole);
    place.put_back(left).unwrap();
    assert_eq!(place.read().unwrap(), desk.old);
    assert_eq!(desk.beside(), [""; 0]);
}
