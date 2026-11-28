//! Saved tasks and Save as script, their types in the app (alpha 6, lane
//! KA): the Tasks list, Save as task, the task form, a dry run and a run,
//! the run ledger, the schedule line, and Save as script, over the engine
//! halves in `diroxide_ops::tasks` (lane TK) and `diroxide_ops::script_out`
//! (lane SW), and the task-file writer
//! `diroxide_config::task_files::save_task`.
//!
//! Reserved by the contract step (lane P6): [`TasksAsk`] travels as
//! [`Request::Tasks`](crate::Request::Tasks) to the runtime, which answers
//! in `runtime/tasks.rs`, and [`TasksNote`] comes back as
//! [`AppEvent::Tasks`](crate::AppEvent::Tasks), handled in `app/tasks.rs`.
//! Both are empty until lane KA adds its variants here; no shared file
//! changes for them. A task's run is one job whose origin is
//! `JobOrigin::Task`; its finish calls the hook slot `after_task`
//! (`runtime/tasks.rs`).

/// What the app asks the runtime for a task or a script. Lane KA adds the
/// variants.
#[derive(Clone, Debug, PartialEq)]
pub enum TasksAsk {}

/// What the runtime answers a [`TasksAsk`]. Lane KA adds the variants.
#[derive(Debug)]
pub enum TasksNote {}
