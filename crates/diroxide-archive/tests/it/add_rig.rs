//! What the tests of an add share: the course, sources on the fake disk,
//! and one call each to plan, to be asked, to be refused and to run.

use std::sync::Arc;

use diroxide_archive::{
    AddAnswers, AddClash, AddOutcome, AddPlan, AddPlanned, AddRequest, ArchiveError, plan_add,
    run_add,
};
use diroxide_core::{ConflictAction, JobId, Place};
use diroxide_ops::JobControl;
use diroxide_vfs::{OpContext, SecretSource};

use crate::build::zip_of;
use crate::jobs::{Answers, Sink, engine, env};
use crate::pack_zip::read_zip;
use crate::world::World;

/// The zip added to: a folder with two files, a deep one, and a file at
/// the top.
pub fn course() -> Vec<u8> {
    zip_of(&[
        ("Week1/", b""),
        ("Week1/Notes.txt", b"the old notes"),
        ("Week1/plan.txt", b"the plan"),
        ("Week1/deep/c.txt", b"deep down"),
        ("readme.txt", b"read me"),
    ])
}

/// A file on the fake disk, in the folder `src` beside the archives;
/// `path` has `/` between names.
pub fn source(world: &World, path: &str, data: &[u8]) -> Place {
    let place = source_place(world, path);
    world.fake.add_file(&place, data);
    place
}

/// The place [`source`] puts a file at.
pub fn source_place(world: &World, path: &str) -> Place {
    let mut place = world.root.parent().unwrap().join("src").unwrap();
    for part in path.split('/') {
        place = place.join(part).unwrap();
    }
    place
}

/// A Copy of these sources to the top of the zip, no answers given.
pub fn copy(archive: &Place, sources: &[&Place]) -> AddRequest {
    AddRequest {
        sources: sources.iter().map(|&place| place.clone()).collect(),
        archive: archive.clone(),
        folder: String::new(),
        moving: false,
        answers: AddAnswers::default(),
    }
}

/// The same into a folder of the zip.
pub fn copy_into(archive: &Place, folder: &str, sources: &[&Place]) -> AddRequest {
    AddRequest {
        folder: folder.to_owned(),
        ..copy(archive, sources)
    }
}

/// The request with one answer for all.
pub fn all(request: AddRequest, answer: ConflictAction) -> AddRequest {
    AddRequest {
        answers: AddAnswers {
            rest: Some(answer),
            ..request.answers
        },
        ..request
    }
}

/// The plan's answer, whatever it is.
pub fn planned(world: &World, request: &AddRequest) -> Result<AddPlanned, ArchiveError> {
    plan_add(&world.provider, request, JobId::new(41), &OpContext::new())
}

/// The plan, with nothing left to ask.
pub fn ready(world: &World, request: &AddRequest) -> AddPlan {
    match planned(world, request).unwrap() {
        AddPlanned::Ready(plan) => *plan,
        AddPlanned::Clashes(clashes) => panic!("still to answer: {clashes:?}"),
    }
}

/// The clashes still to answer.
pub fn clashes(world: &World, request: &AddRequest) -> Vec<AddClash> {
    match planned(world, request).unwrap() {
        AddPlanned::Clashes(clashes) => clashes,
        AddPlanned::Ready(plan) => panic!("nothing asked: {}", plan.summary()),
    }
}

/// The refusal, in words.
pub fn refusal(world: &World, request: &AddRequest) -> String {
    match planned(world, request) {
        Ok(planned) => panic!("not refused: {planned:?}"),
        Err(error) => error.to_string(),
    }
}

/// Runs a plan.
pub fn go(world: &World, plan: &AddPlan, secrets: Option<Arc<dyn SecretSource>>) -> AddOutcome {
    let engine = engine(world);
    let control = JobControl::new();
    let sink = Sink::skipping();
    let answers = Answers::no();
    let env = env(world, &engine, &control, &sink, &answers, secrets);
    let outcome = run_add(plan, None, &env);
    assert!(
        sink.conflicts.lock().unwrap().is_empty(),
        "a run asks no name"
    );
    assert!(world.fake.unfinished().is_empty());
    outcome
}

/// The zip on the fake disk: each member's name and bytes, in order.
pub fn members(world: &World, archive: &Place) -> Vec<(String, String)> {
    read_zip(&world.fake.contents(archive).unwrap())
        .into_iter()
        .map(|m| (m.0, String::from_utf8_lossy(&m.1).into_owned()))
        .collect()
}

/// The names of [`members`].
pub fn member_names(world: &World, archive: &Place) -> Vec<String> {
    members(world, archive).into_iter().map(|m| m.0).collect()
}

/// The names of places, for a report's lists.
pub fn leaves(places: &[Place]) -> Vec<&str> {
    places.iter().map(|p| p.name().unwrap()).collect()
}
