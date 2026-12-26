// SPDX-License-Identifier: GPL-3.0-or-later
//! Someone who writes while the history is kept, on a disk that does what a test wants.

use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use ecrit_core::{Paragraph, PartId, Project, Record, Refusal};
use ecrit_store::history::Fault;
use ecrit_store::history::folder::{Folder, Step};
use ecrit_store::history::format::Stored;
use ecrit_store::history::keeper::{Chore, Keeper, Keeping, Pace, Session, Standing};
use ecrit_store::history::open::History;

use super::core::{Random, Writer, small_script};
use super::{
    Scratch, Undoing, before_all, does_something, drafts_of, film, names, undo_all, without_own,
};

/// Long enough for the slowest machine. Only a test that fails waits for it.
pub const LONG: Duration = Duration::from_secs(60);

/// What the disk does when it is asked for something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Works,
    /// Nothing comes back until it does something else.
    Hangs,
    Refuses(ErrorKind),
    /// Only the next time.
    RefusesOnce(ErrorKind),
    /// About every second time that something is to get another name, as when some other program has files open. So it also
    /// refuses in the middle of something that is done in several steps.
    RefusesSomeNames(ErrorKind),
    PanicsOnce,
    /// Once, and after that it never answers.
    PanicsThenHangs,
    /// Every time.
    Panics,
    /// It answers once and then never again.
    WorksOnce,
}

#[derive(Debug)]
struct Now {
    writes: Does,
    flushes: Does,
    /// For the thread that flushes alone, if it is not the same as for the others.
    flusher: Option<Does>,
    /// What is written into a file that is in use, and not into a new one.
    in_use: Option<Does>,
    /// When a second copy is to take the place of the old one.
    second_copy: Option<Does>,
    /// When an old file is written once more, which can take much more room than a new one.
    once_more: Option<Does>,
    /// When an old file is removed because everything has come over.
    removes: Option<Does>,
    /// When some more comes over from an old file.
    takes_over: Does,
    /// When it is read for that.
    reads_deleted: Does,
    /// How many threads are waiting for an answer.
    stuck: usize,
    asked: usize,
}

/// Is done by the thread that writes, just before it asks for something. So it writes nothing meanwhile.
type Between = Box<dyn FnOnce() + Send>;

/// What is to be done between two writes, and before how many more of them it is not done yet.
#[derive(Default)]
struct Waiting {
    work: Option<(usize, Between)>,
    is_at_it: bool,
}

/// The same before everything that it asks for.
type Each = Box<dyn FnMut(&Step) + Send>;

/// A disk between the history and the real one.
pub struct Disk(Mutex<Now>, Condvar, Mutex<Waiting>, Mutex<Option<Each>>);

impl Disk {
    pub fn new() -> Arc<Self> {
        let now = Now {
            writes: Does::Works,
            flushes: Does::Works,
            flusher: None,
            in_use: None,
            second_copy: None,
            once_more: None,
            removes: None,
            takes_over: Does::Works,
            reads_deleted: Does::Works,
            stuck: 0,
            asked: 0,
        };
        let between = (Mutex::default(), Mutex::default());
        Arc::new(Self(Mutex::new(now), Condvar::new(), between.0, between.1))
    }

    /// What it does now, also after it has panicked because a test asked for that.
    fn now(&self) -> MutexGuard<'_, Now> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Does something once, between two writes. Then all files are as a crash at that moment leaves them.
    pub fn between_writes(&self, work: impl FnOnce() + Send + 'static) {
        self.before_write(0, work);
    }

    /// Nothing is done between two writes any more. If something is being done just now, that is over then.
    pub fn is_left_alone(&self) {
        self.2.lock().unwrap().work = None;
        let start = Instant::now();
        while self.2.lock().unwrap().is_at_it {
            assert!(start.elapsed() < LONG, "it is never done");
            std::thread::sleep(Duration::from_micros(50));
        }
    }

    /// Does something before every step, or nothing any more.
    pub fn before_each(&self, work: Option<Each>) {
        *self.3.lock().unwrap() = work;
    }

    /// As [`Disk::between_writes`], before the write with this number. The next one has the number 0.
    pub fn before_write(&self, number: usize, work: impl FnOnce() + Send + 'static) {
        self.2.lock().unwrap().work = Some((number, Box::new(work)));
    }

    /// Does what is to be done before this write.
    fn does_between(&self) {
        let mut waiting = self.2.lock().unwrap();
        match waiting.work.take() {
            Some((0, work)) => {
                waiting.is_at_it = true;
                drop(waiting);
                work();
                self.2.lock().unwrap().is_at_it = false;
            }
            Some((number, work)) => waiting.work = Some((number - 1, work)),
            None => {}
        }
    }

    pub fn folder(self: &Arc<Self>, path: &std::path::Path) -> Folder {
        let disk = Arc::clone(self);
        Folder::watched(path, Arc::new(move |step| disk.asked(step)))
    }

    fn asked(&self, step: &Step) -> io::Result<()> {
        let is_flush = matches!(step, Step::Flush(_) | Step::FlushNames);
        let is_taken_over = matches!(step, Step::TakeOver(_));
        let is_write = !is_flush && !is_taken_over && !matches!(step, Step::ReadDeleted(_));
        if is_write {
            self.does_between();
        }
        if let Some(work) = &mut *self.3.lock().unwrap() {
            work(step);
        }
        let mut now = self.now();
        now.asked += 1;
        let is_flusher = std::thread::current().name() == Some("history flusher");
        let is_in_use =
            matches!(step, Step::Commit(path) if path.extension().is_some_and(|end| end == "db"));
        let is_second_copy =
            matches!(step, Step::Rename(_, path) if path.ends_with("second-copy.db"));
        let is_aside = |path: &PathBuf| {
            let name = path.file_name().and_then(|name| name.to_str());
            name.is_some_and(|name| name.starts_with("set-aside-"))
        };
        let is_read = matches!(step, Step::ReadDeleted(_));
        let is_once_more = matches!(step, Step::Commit(path) if is_aside(path));
        let is_removed = matches!(step, Step::Remove(path) if is_aside(path));
        loop {
            let now_does = &mut *now;
            let does = match (&mut now_does.flusher, &mut now_does.in_use) {
                (Some(does), _) if is_flusher => does,
                (_, Some(does)) if is_in_use => does,
                _ if is_read => &mut now_does.reads_deleted,
                _ if is_taken_over => &mut now_does.takes_over,
                _ if is_once_more && now_does.once_more.is_some() => {
                    now_does.once_more.get_or_insert(Does::Works)
                }
                _ if is_second_copy && now_does.second_copy.is_some() => {
                    now_does.second_copy.get_or_insert(Does::Works)
                }
                _ if is_removed && now_does.removes.is_some() => {
                    now_does.removes.get_or_insert(Does::Works)
                }
                _ if is_flush => &mut now_does.flushes,
                _ => &mut now_does.writes,
            };
            let answer = match *does {
                Does::Works => Ok(()),
                Does::Refuses(kind) => Err(kind.into()),
                Does::RefusesSomeNames(kind) => {
                    let is_name = matches!(step, Step::Rename(..));
                    match is_name && Random(now.asked as u64).one_in(2) {
                        true => Err(kind.into()),
                        false => Ok(()),
                    }
                }
                Does::RefusesOnce(kind) => {
                    *does = Does::Works;
                    Err(kind.into())
                }
                Does::WorksOnce => {
                    *does = Does::Hangs;
                    Ok(())
                }
                Does::Panics => panic!("a test asked for this"),
                Does::PanicsOnce => {
                    *does = Does::Works;
                    panic!("a test asked for this");
                }
                Does::PanicsThenHangs => {
                    *does = Does::Hangs;
                    panic!("a test asked for this");
                }
                Does::Hangs => {
                    now.stuck += 1;
                    self.1.notify_all();
                    now = self.1.wait(now).unwrap_or_else(|e| e.into_inner());
                    now.stuck -= 1;
                    continue;
                }
            };
            self.1.notify_all();
            return answer;
        }
    }

    pub fn writes(&self, does: Does) {
        self.now().writes = does;
        self.1.notify_all();
    }

    pub fn takes_over(&self, does: Does) {
        self.now().takes_over = does;
        self.1.notify_all();
    }

    pub fn removes(&self, does: Does) {
        self.now().removes = Some(does);
        self.1.notify_all();
    }

    pub fn flushes(&self, does: Does) {
        self.now().flushes = does;
        self.1.notify_all();
    }

    pub fn flusher(&self, does: Does) {
        self.now().flusher = Some(does);
        self.1.notify_all();
    }

    /// Lets the thread that flushes have one answer, and waits until it asks for the next.
    pub fn answers_flusher_once(&self) {
        self.flusher(Does::WorksOnce);
        let mut now = self.now();
        while now.flusher != Some(Does::Hangs) || now.stuck == 0 {
            let waited = self.1.wait_timeout(now, LONG).unwrap();
            assert!(!waited.1.timed_out(), "nothing is flushed");
            now = waited.0;
        }
    }

    pub fn in_use(&self, does: Does) {
        self.now().in_use = Some(does);
        self.1.notify_all();
    }

    /// What happens when an old file is written once more, after somebody has deleted it.
    pub fn once_more(&self, does: Does) {
        self.now().once_more = Some(does);
        self.1.notify_all();
    }

    /// What happens when a file is read for that.
    pub fn reads_deleted(&self, does: Does) {
        self.now().reads_deleted = does;
        self.1.notify_all();
    }

    /// What happens when a second copy is to take the place of the old one.
    pub fn second_copy(&self, does: Does) {
        self.now().second_copy = Some(does);
        self.1.notify_all();
    }

    /// How often it was asked for something.
    pub fn asked_so_far(&self) -> usize {
        self.now().asked
    }

    /// Lets making the second copy fail once, and waits until it has.
    pub fn refuses_second_copy(&self, kind: ErrorKind) {
        self.second_copy(Does::RefusesOnce(kind));
        self.has_refused_second_copy();
    }

    /// Waits until making it has failed.
    pub fn has_refused_second_copy(&self) {
        let mut now = self.now();
        while now.second_copy != Some(Does::Works) {
            let waited = self.1.wait_timeout(now, LONG).unwrap();
            assert!(!waited.1.timed_out(), "no second copy is made");
            now = waited.0;
        }
    }

    pub fn does(&self, does: Does) {
        self.writes(does);
        self.flushes(does);
    }

    /// Waits until a thread is stuck in it.
    pub fn is_stuck(&self) {
        self.are_stuck(1);
    }

    /// Waits until so many threads are.
    pub fn are_stuck(&self, threads: usize) {
        let mut now = self.now();
        while now.stuck < threads {
            let waited = self.1.wait_timeout(now, LONG).unwrap();
            assert!(!waited.1.timed_out(), "nobody asks the disk for anything");
            now = waited.0;
        }
    }
}

/// Rings when the keeper says to look again.
#[derive(Default)]
pub struct Bell(Mutex<usize>, Condvar);

impl Bell {
    pub fn ring(&self) {
        *self.0.lock().unwrap() += 1;
        self.1.notify_all();
    }

    pub fn rang(&self) -> usize {
        *self.0.lock().unwrap()
    }

    /// Waits until something is so, and looks whenever it rings.
    #[track_caller]
    pub fn until(&self, what: &str, mut is_so: impl FnMut() -> bool) {
        let start = Instant::now();
        while !is_so() {
            assert!(start.elapsed() < LONG, "never: {what}");
            let rang = self.0.lock().unwrap();
            // Not everything rings.
            drop(self.1.wait_timeout(rang, Duration::from_millis(2)).unwrap());
        }
    }
}

/// Everything happens soon, except that the disk may take its time.
pub fn quick() -> Pace {
    Pace {
        flush: Duration::from_millis(2),
        slow: LONG,
        retry: Duration::from_millis(5),
        look: Duration::from_millis(5),
        quiet: Duration::from_millis(5),
        ..Pace::default()
    }
}

/// As [`quick`], and the disk is soon called slow.
pub fn impatient() -> Pace {
    Pace {
        slow: Duration::from_millis(40),
        ..quick()
    }
}

pub struct Desk {
    pub scratch: Scratch,
    pub disk: Arc<Disk>,
    pub folder: Folder,
    pub bell: Arc<Bell>,
    pub keeper: Keeper,
    pub writer: Writer,
    pub kept: Option<Session>,
    pub random: Random,
    /// The project as it began.
    pub first: Project,
    /// Every edit that was handed over, with its number.
    pub handed: Vec<(u64, Arc<Record>)>,
    /// The test itself asks for something wrong.
    pub asks_wrong: bool,
}

pub fn opens(folder: &Folder, pace: Pace, bell: &Arc<Bell>) -> Result<Keeper, Fault> {
    let bell = Arc::clone(bell);
    Keeper::open(folder, "0.1.0", pace, move || bell.ring())
}

/// What the binding does before and after each undo. Says whether undo ended because of a fault.
pub fn older(session: &mut ecrit_core::Session, kept: &Session) -> Option<Fault> {
    let mut why = None;
    match kept.take_older() {
        Some(Ok(past)) => session.add_older(past).unwrap(),
        Some(Err(fault)) => {
            session.give_up_older();
            why = Some(fault);
        }
        None => {}
    }
    if session.wants_older() {
        kept.want_older();
    }
    why
}

fn writer_of_film(seed: u64) -> Writer {
    let film = film(seed, 3);
    let open = drafts_of(&film)[0];
    Writer::of(ecrit_core::Session::of_project(film, open).unwrap())
}

impl Desk {
    pub fn new(name: &str, seed: u64, pace: Pace) -> Self {
        Self::with(name, seed, pace, small_script())
    }

    /// One of both kinds, which goes by the number: a project of one draft, or of several parts.
    pub fn either(name: &str, seed: u64, pace: Pace) -> Self {
        match seed.is_multiple_of(2) {
            true => Self::new(name, seed, pace),
            false => Self::of_film(name, seed, pace),
        }
    }

    /// The last record of an edit that was handed over.
    pub fn end(&self, number: u64) -> u64 {
        number + u64::from(self.handed[number as usize - 1].1.rest)
    }

    /// With a project of several drafts, a plan and fields, in which some edits change more than one part.
    pub fn of_film(name: &str, seed: u64, pace: Pace) -> Self {
        Self::of(name, seed, pace, writer_of_film(seed))
    }

    pub fn of_project(name: &str, pace: Pace, project: Project, open: PartId) -> Self {
        let session = ecrit_core::Session::of_project(project, open).unwrap();
        Self::of(name, 1, pace, Writer::of(session))
    }

    pub fn with(name: &str, seed: u64, pace: Pace, first: Vec<Paragraph>) -> Self {
        Self::of(name, seed, pace, Writer::new(first))
    }

    fn of(name: &str, seed: u64, pace: Pace, writer: Writer) -> Self {
        Self::on(|folder| folder, name, seed, pace, writer)
    }

    /// As [`Desk::either`], with a history that holds no files, on whatever system this is.
    pub fn either_as_on_windows(name: &str, seed: u64, pace: Pace) -> Self {
        let writer = match seed.is_multiple_of(2) {
            true => Writer::new(small_script()),
            false => writer_of_film(seed),
        };
        Self::on(Folder::as_on_windows, name, seed, pace, writer)
    }

    fn on(system: fn(Folder) -> Folder, name: &str, seed: u64, pace: Pace, writer: Writer) -> Self {
        let scratch = Scratch::new(name);
        let disk = Disk::new();
        let folder = system(disk.folder(&scratch.path().join("projects/salt")));
        let bell = Arc::new(Bell::default());
        let keeper = opens(&folder, pace, &bell).unwrap();
        let first = writer.session.project().clone();
        let kept = Some(keeper.begin(&writer.session).unwrap());
        Self {
            scratch,
            disk,
            folder,
            bell,
            keeper,
            writer,
            kept,
            random: Random(seed),
            first,
            handed: vec![],
            asks_wrong: false,
        }
    }

    /// Hands over what was written since the last time.
    pub fn hand_over(&mut self) {
        let kept = self.kept.as_ref().unwrap();
        let session = self.writer.session.id();
        let own = |(_, record): &&(u64, Arc<Record>)| record.session == session;
        let last = self.handed.iter().rev().find(own);
        let next = last.map_or(0, |(_, record)| record.seq + 1);
        let records = self.writer.session.records().iter();
        for record in records.filter(|record| record.seq >= next) {
            let number = kept.hand_over(record).unwrap();
            self.handed.push((number, Arc::clone(record)));
        }
    }

    /// Writes about so many edits, undo and redo among them.
    pub fn writes(&mut self, edits: usize) {
        let wanted = self.handed.len() + edits;
        while self.handed.len() < wanted {
            does_something(&mut self.writer, &mut self.random);
            self.hand_over();
        }
    }

    /// Undoes everything there is in any draft, and waits only where the core says that older steps are not there yet.
    /// Returns how often that was, and why undo ended, if there was a fault.
    pub fn undoes_all(&mut self) -> (usize, Option<Fault>) {
        let (mut waited, mut why) = (0, None);
        let mut undoing = Undoing::of(&self.writer.session);
        loop {
            let kept = self.kept.take().unwrap();
            why = older(&mut self.writer.session, &kept).or(why);
            let undone = self.writer.session.undo(1);
            if undone == Err(Refusal::NotYet) {
                waited += 1;
                let session = &mut self.writer.session;
                self.bell.until("the older steps arrive", || {
                    why = older(session, &kept).or(why.clone());
                    session.undo(1) != Err(Refusal::NotYet)
                });
            }
            self.kept = Some(kept);
            self.hand_over();
            if let Err(refusal @ (Refusal::Nothing | Refusal::OtherDraft(_))) = undone
                && !undoing.goes_on(&mut self.writer.session, refusal)
            {
                return (waited, why);
            }
        }
    }

    /// The project as it was before an edit.
    pub fn before(&self, number: u64) -> Project {
        let mut project = self.first.clone();
        for (_, record) in self.handed.iter().take_while(|(own, _)| *own < number) {
            project.apply_all(&record.commands).unwrap();
        }
        project
    }

    /// Whether every part of a project is as it was before the first edit.
    pub fn is_undone(&self, project: &Project) -> bool {
        let commands = self.handed.iter().flat_map(|(_, record)| &record.commands);
        without_own(project) == without_own(&before_all(&self.first, commands))
    }

    /// Closes the history and opens it again, with as many edits to undo as there are in one part. Returns how
    /// long it took until the script was there.
    pub fn reopens(&mut self, pace: Pace) -> Duration {
        self.kept = None;
        self.closes();
        let begun = Instant::now();
        self.keeper = opens(&self.folder, pace, &self.bell).unwrap();
        self.resumes();
        begun.elapsed()
    }

    pub fn resumes(&mut self) {
        let draft = self.writer.session.draft();
        let resumed = self.keeper.resume(Some(draft), LONG).unwrap().unwrap();
        self.writer.session = resumed.session;
        self.kept = Some(resumed.kept);
    }

    pub fn standing(&self) -> Standing {
        self.keeper.standing()
    }

    #[track_caller]
    pub fn until(&self, what: &str, mut is_so: impl FnMut(&Standing) -> bool) {
        let mut last = None;
        let start = Instant::now();
        self.bell.until(what, || {
            let standing = self.keeper.standing();
            let done = is_so(&standing);
            if start.elapsed() > LONG / 2 && last.as_ref() != Some(&standing) {
                eprintln!("{what}: {standing:?}");
                last = Some(standing);
            }
            done
        });
    }

    #[track_caller]
    pub fn until_kept(&self) {
        self.until("it is kept again", |now| {
            now.keeping == Keeping::Kept && now.flushed == now.handed_over
        });
    }

    #[track_caller]
    pub fn until_not_kept(&self, why: &Fault) {
        self.until("trouble is told", |now| {
            now.keeping == Keeping::NotKept(why.clone())
        });
    }

    pub fn flush(&self) -> Result<u64, Fault> {
        self.keeper.flush(LONG)
    }

    /// A mistake of Écrit itself is put right in a new file like trouble with the disk, so it has to be asked for.
    ///
    /// Returns what was left to do.
    #[track_caller]
    fn closes(&self) -> Vec<Chore> {
        let undone = self.keeper.close(LONG).unwrap();
        let mistake = self.standing().mistake;
        let is_misuse = matches!(mistake, Some(Fault::Misuse(_)));
        assert_eq!(is_misuse, self.asks_wrong, "{mistake:?}");
        undone
    }

    /// Closes everything, and looks whether every edit is there.
    #[track_caller]
    pub fn close_and_check(self) {
        let undone = self.closes();
        // Only what is printed says later what went wrong on another computer.
        let path = self.scratch.path().join("projects/salt");
        let there = names(&path);
        let (problems, now) = (self.problems(path.clone()), names(&path));
        let said = format!("closing left {undone:?} and {there:#?}, and opening made it {now:#?}");
        assert_eq!(problems, Vec::<String>::new(), "{said}");
    }

    /// What is wrong with the history in a folder, compared with what was handed over.
    pub fn problems(&self, folder: PathBuf) -> Vec<String> {
        let opened = History::open(&Folder::new(&folder)).unwrap();
        let Some((history, findings)) = opened else {
            return vec!["There is no history.".to_owned()];
        };
        let mut problems = vec![];
        if findings != Default::default() {
            problems.push(format!("Found on opening: {findings:?}"));
        }
        let rows = history.database().all_rows().unwrap();
        for (number, record) in &self.handed {
            let row = rows.iter().find(|row| row.id == *number);
            let is_same = row.is_some_and(|row| {
                let stored = Stored::from_row(row).unwrap();
                let read = stored.record;
                let (now_ms, record) = (read.now_ms, Record::clone(record));
                *read == Record { now_ms, ..record }
            });
            if !is_same {
                problems.push(format!("Edit {number} is missing or not the same."));
            }
        }
        if rows.len() != self.handed.len() {
            problems.push(format!(
                "{} edits in place of {}.",
                rows.len(),
                self.handed.len()
            ));
        }
        match history.recall(None, 10) {
            Ok(Some(recalled)) => {
                if recalled.is_older() || recalled.is_damaged {
                    problems.push(format!("It is damaged: {:?}", recalled.bad));
                }
                let (project, own) = (recalled.past.project(), self.writer.session.project());
                if project != own || project.versions() != own.versions() {
                    problems.push("The project is another one.".to_owned());
                }
                if problems.is_empty() {
                    let undone = undo_all(&history);
                    if !self.is_undone(undone.project()) {
                        problems.push("Undo does not reach the start.".to_owned());
                    }
                }
            }
            other => problems.push(format!("No script: {other:?}")),
        }
        problems
    }
}
