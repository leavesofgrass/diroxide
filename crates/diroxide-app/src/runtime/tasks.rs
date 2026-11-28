//! The runtime half of saved tasks and Save as script (alpha 6, lane KA):
//! a task's plan and run as a job on a worker, the task file written,
//! the run ledger and the script saved, answered as
//! [`crate::tasks_ui::TasksNote`].
//!
//! Reserved by the contract step (lane P6): `Request::Tasks` reaches
//! [`Runtime::tasks_request`]; lane KA fills it as
//! [`TasksAsk`] gains variants. [`Runtime::task_ran`] is the call site of
//! the `after_task` hook (question 160), placed here so lane KA calls it
//! at every run's end and lane HK fills the hook runner's slot behind it.

use diroxide_ops::tasks::TaskRun;

use super::Runtime;
use crate::tasks_ui::TasksAsk;

impl Runtime {
    /// Carries out one ask of lane KA.
    pub(super) fn tasks_request(&mut self, ask: TasksAsk) {
        match ask {}
    }

    /// A task's run ended: tells the plugins' `after_task` hooks, through
    /// the hook runner's slot (lane HK sends it).
    #[allow(
        dead_code,
        reason = "the call site lane KA uses at a run's end (lane P6)"
    )]
    pub(super) fn task_ran(&self, run: &TaskRun) {
        self.hooks.task_ran(run);
    }
}
