//! The runtime half of the extended-attribute editor (alpha 6, lane XA):
//! the items read, and each change checked again on a fresh listing right
//! before its plan is built, on a worker, answered as
//! [`crate::extended_ui::ExtendedNote`]. Both can be cancelled: the
//! worker's token is kept in `Runtime::meta_runs` under the job, which is
//! the map Cancel reads.
//!
//! Nothing here writes: the plan goes back to the app, which runs it
//! through the engine as one job with one undo (ruling R28).

use std::sync::Arc;

use diroxide_core::{JobId, JobKind, Place};
use diroxide_ops::Plan;
use diroxide_vfs::{CancelToken, OpContext, Registry, VfsError};

use super::{Runtime, lock};
use crate::app::AppEvent;
use crate::extended_ui::{
    EXTENDED_MOST_BYTES, ExtendedAction, ExtendedAsk, ExtendedChange, ExtendedListing,
    ExtendedNote, ExtendedProblem, ExtendedRow, ExtendedValue, already_there_line,
    extended_name_problem, extended_text, extended_value, value_too_large_line,
};

impl Runtime {
    /// Carries out one ask of lane XA.
    pub(super) fn extended_request(&mut self, ask: ExtendedAsk) {
        let job = match &ask {
            ExtendedAsk::List { job, .. } | ExtendedAsk::Change { job, .. } => *job,
        };
        let registry = Arc::clone(&self.registry);
        let token = CancelToken::new();
        lock(&self.meta_runs).insert(job, token.clone());
        let runs = Arc::clone(&self.meta_runs);
        self.worker(move |shared| {
            let note = extended_answer(&registry, ask, &token);
            lock(&runs).remove(&job);
            shared.send(AppEvent::Extended(Box::new(note)));
        });
    }
}

/// The answer to one ask, on the worker.
pub(crate) fn extended_answer(
    registry: &Registry,
    ask: ExtendedAsk,
    token: &CancelToken,
) -> ExtendedNote {
    let ctx = OpContext::new().with_cancel(token.clone());
    match ask {
        ExtendedAsk::List { job, place } => ExtendedNote::Listed {
            job,
            result: extended_read(registry, &place, &ctx),
            place,
        },
        ExtendedAsk::Change { job, change } => ExtendedNote::Checked {
            job,
            result: extended_plan(registry, job, &change, &ctx).map(Box::new),
            change,
        },
    }
}

fn problem(error: VfsError) -> ExtendedProblem {
    match error {
        VfsError::Cancelled => ExtendedProblem::Cancelled,
        VfsError::Unsupported { .. } => ExtendedProblem::NotHere,
        other => ExtendedProblem::Refused(format!("Could not read: {other}")),
    }
}

/// The entry's items, each value read up to the cap; an item over it is
/// listed and not read. Cancel is checked between items.
pub(crate) fn extended_read(
    registry: &Registry,
    place: &Place,
    ctx: &OpContext,
) -> Result<ExtendedListing, ExtendedProblem> {
    let provider = registry.resolve(place).map_err(problem)?;
    let Some(extended) = provider.as_extended() else {
        return Err(ExtendedProblem::NotHere);
    };
    let items = extended.list_extended(place, ctx).map_err(problem)?;
    let mut rows = Vec::with_capacity(items.len());
    for item in items {
        ctx.check().map_err(problem)?;
        let value = if item.size > EXTENDED_MOST_BYTES as u64 {
            ExtendedValue::TooLarge
        } else {
            match extended.read_extended(place, &item.name, EXTENDED_MOST_BYTES, ctx) {
                Ok(bytes) => extended_value(bytes),
                Err(VfsError::Cancelled) => return Err(ExtendedProblem::Cancelled),
                Err(VfsError::LimitReached { .. }) => ExtendedValue::TooLarge,
                Err(error) => ExtendedValue::Unreadable(error.to_string()),
            }
        };
        rows.push(ExtendedRow { item, value });
    }
    Ok(ExtendedListing { rows })
}

/// The change checked again on a fresh listing, then its plan: Add is
/// refused when the name is there by then (Add never replaces); Edit and
/// Remove are refused when the item is gone, is the system's by then, is
/// over the cap, or holds something other than what the owner read. A
/// new value must be text by ruling R31 and within the cap.
pub(crate) fn extended_plan(
    registry: &Registry,
    job: JobId,
    change: &ExtendedChange,
    ctx: &OpContext,
) -> Result<Plan, ExtendedProblem> {
    let refused = |line: String| Err(ExtendedProblem::Refused(line));
    if let Some(value) = &change.value {
        if value.len() > EXTENDED_MOST_BYTES {
            return refused(value_too_large_line());
        }
        if extended_text(value).is_none() {
            return refused("Not text; only text values are written.".to_owned());
        }
    }
    let fresh = extended_read(registry, &change.place, ctx)?;
    let row = fresh.row(&change.name);
    match change.action {
        ExtendedAction::Add => {
            if let Some(line) = extended_name_problem(&change.name) {
                return refused(line);
            }
            if row.is_some() {
                return refused(already_there_line(&change.name));
            }
            if change.value.is_none() {
                return refused("No value; nothing was added.".to_owned());
            }
        }
        ExtendedAction::Edit | ExtendedAction::Remove => {
            let Some(row) = row else {
                return refused(format!(
                    "Gone: {}. Nothing was changed.",
                    diroxide_core::names::display_name(&change.name)
                ));
            };
            let refusal = match change.action {
                ExtendedAction::Edit => row.edit_refusal(),
                _ => row.change_refusal(),
            };
            if let Some(line) = refusal {
                return refused(line);
            }
            if row.bytes() != change.was {
                return refused(format!(
                    "Changed since read; not done: {}",
                    diroxide_core::names::display_name(&change.name)
                ));
            }
            if change.action == ExtendedAction::Edit && change.value.is_none() {
                return refused("No value; nothing was changed.".to_owned());
            }
        }
    }
    ctx.check().map_err(problem)?;
    Ok(Plan::extended(
        job,
        JobKind::EditExtended,
        [(
            change.place.clone(),
            change.name.clone(),
            change.value.clone(),
        )],
    ))
}

#[cfg(test)]
mod tests {
    use diroxide_ops::{FakeProvider, Step};

    use super::*;

    fn local(path: &str) -> Place {
        if cfg!(windows) {
            Place::parse(&format!("D:{}", path.replace('/', "\\"))).unwrap()
        } else {
            Place::parse(path).unwrap()
        }
    }

    fn setup() -> (FakeProvider, Registry, Place) {
        let fake = FakeProvider::new();
        fake.add_folder(&local("/docs"));
        let file = local("/docs/f1.txt");
        fake.add_file(&file, b"contents");
        fake.set_extended_now(&file, "user.note", b"hello there!");
        fake.set_extended_now(&file, "user.icon", &[0, 159, 146, 150]);
        let mut registry = Registry::new();
        registry.set_local(Arc::new(fake.clone()));
        (fake, registry, file)
    }

    fn change(
        action: ExtendedAction,
        file: &Place,
        name: &str,
        value: Option<&[u8]>,
        was: Option<&[u8]>,
    ) -> ExtendedChange {
        ExtendedChange {
            action,
            place: file.clone(),
            name: name.to_owned(),
            value: value.map(<[u8]>::to_vec),
            was: was.map(<[u8]>::to_vec),
        }
    }

    fn refusal(result: Result<Plan, ExtendedProblem>) -> String {
        match result {
            Err(problem) => problem.line(),
            Ok(plan) => panic!("not refused: {plan:?}"),
        }
    }

    #[test]
    fn the_listing_reads_each_value_and_says_text_or_bytes() {
        let (_fake, registry, file) = setup();
        let listing = extended_read(&registry, &file, &OpContext::new()).unwrap();
        let lines: Vec<String> = listing.rows.iter().map(ExtendedRow::line).collect();
        assert_eq!(
            lines,
            [
                "user.icon, bytes, 4 bytes, read only",
                "user.note, text, 12 bytes"
            ]
        );
    }

    #[test]
    fn a_cancelled_read_says_so_and_reads_nothing_more() {
        let (_fake, registry, file) = setup();
        let token = CancelToken::new();
        token.cancel();
        let ctx = OpContext::new().with_cancel(token);
        assert_eq!(
            extended_read(&registry, &file, &ctx),
            Err(ExtendedProblem::Cancelled)
        );
    }

    #[test]
    fn a_place_with_no_provider_of_items_is_not_available_here() {
        let registry = Registry::new();
        let result = extended_read(&registry, &local("/docs/f1.txt"), &OpContext::new());
        assert!(result.is_err());
    }

    #[test]
    fn an_edit_becomes_one_step_of_one_job() {
        let (_fake, registry, file) = setup();
        let plan = extended_plan(
            &registry,
            JobId::new(7),
            &change(
                ExtendedAction::Edit,
                &file,
                "user.note",
                Some(b"new"),
                Some(b"hello there!"),
            ),
            &OpContext::new(),
        )
        .unwrap();
        assert_eq!(plan.job, JobId::new(7));
        assert_eq!(plan.kind, JobKind::EditExtended);
        assert_eq!(
            plan.steps,
            [Step::SetExtended {
                place: file,
                name: "user.note".to_owned(),
                value: Some(b"new".to_vec()),
            }]
        );
    }

    #[test]
    fn add_never_replaces_checked_on_a_fresh_listing() {
        let (fake, registry, file) = setup();
        // Made by another program after the owner's list was read.
        fake.set_extended_now(&file, "user.late", b"theirs");
        let line = refusal(extended_plan(
            &registry,
            JobId::new(1),
            &change(ExtendedAction::Add, &file, "user.late", Some(b"mine"), None),
            &OpContext::new(),
        ));
        assert_eq!(line, "Already there: user.late. Use Edit value");
        assert_eq!(fake.extended_now(&file, "user.late").unwrap(), b"theirs");
    }

    #[test]
    fn add_refuses_a_bad_or_system_name_even_on_the_worker() {
        let (_fake, registry, file) = setup();
        for name in ["", "user.a:b", "user.a/b"] {
            assert!(
                extended_plan(
                    &registry,
                    JobId::new(1),
                    &change(ExtendedAction::Add, &file, name, Some(b"x"), None),
                    &OpContext::new(),
                )
                .is_err()
            );
        }
        // The platform's own system name; on a Mac the system's names
        // start with `com.apple.`, and `security.selinux` is ordinary.
        let system = if cfg!(windows) {
            "x\u{1}"
        } else if cfg!(target_vendor = "apple") {
            "com.apple.system"
        } else {
            "security.selinux"
        };
        assert!(
            extended_plan(
                &registry,
                JobId::new(1),
                &change(ExtendedAction::Add, &file, system, Some(b"x"), None),
                &OpContext::new(),
            )
            .is_err()
        );
    }

    #[test]
    fn edit_and_remove_refuse_what_changed_since_it_was_read() {
        let (fake, registry, file) = setup();
        fake.set_extended_now(&file, "user.note", b"someone else");
        for action in [ExtendedAction::Edit, ExtendedAction::Remove] {
            let value = (action == ExtendedAction::Edit).then_some(&b"new"[..]);
            let line = refusal(extended_plan(
                &registry,
                JobId::new(1),
                &change(action, &file, "user.note", value, Some(b"hello there!")),
                &OpContext::new(),
            ));
            assert_eq!(line, "Changed since read; not done: user.note");
            assert_eq!(line.chars().count(), 39);
        }
        let line = refusal(extended_plan(
            &registry,
            JobId::new(1),
            &change(ExtendedAction::Remove, &file, "user.gone", None, Some(b"x")),
            &OpContext::new(),
        ));
        assert_eq!(line, "Gone: user.gone. Nothing was changed.");
        assert_eq!(line.chars().count(), 37);
    }

    #[test]
    fn edit_refuses_bytes_and_a_value_that_is_not_text() {
        let (_fake, registry, file) = setup();
        let bytes = [0u8, 159, 146, 150];
        let line = refusal(extended_plan(
            &registry,
            JobId::new(1),
            &change(
                ExtendedAction::Edit,
                &file,
                "user.icon",
                Some(b"text"),
                Some(&bytes),
            ),
            &OpContext::new(),
        ));
        assert_eq!(line, "Bytes, read only: user.icon");
        let line = refusal(extended_plan(
            &registry,
            JobId::new(1),
            &change(
                ExtendedAction::Edit,
                &file,
                "user.note",
                Some(b"a\nb"),
                Some(b"hello there!"),
            ),
            &OpContext::new(),
        ));
        assert_eq!(line, "Not text; only text values are written.");
        assert_eq!(line.chars().count(), 39);
        let big = vec![b'a'; EXTENDED_MOST_BYTES + 1];
        let line = refusal(extended_plan(
            &registry,
            JobId::new(1),
            &change(
                ExtendedAction::Edit,
                &file,
                "user.note",
                Some(&big),
                Some(b"hello there!"),
            ),
            &OpContext::new(),
        ));
        assert_eq!(line, "Value too large: over 1,048,576 bytes");
    }

    #[test]
    fn an_item_over_the_cap_is_never_changed() {
        let (fake, registry, file) = setup();
        let big = vec![b'a'; EXTENDED_MOST_BYTES + 1];
        fake.set_extended_now(&file, "user.big", &big);
        let line = refusal(extended_plan(
            &registry,
            JobId::new(1),
            &change(ExtendedAction::Remove, &file, "user.big", None, None),
            &OpContext::new(),
        ));
        assert_eq!(line, "Too large to change with Undo: 1.0 MB");
        assert!(fake.extended_now(&file, "user.big").is_some());
    }
}
