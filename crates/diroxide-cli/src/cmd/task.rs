//! `diro task`: saved tasks from a shell (alpha 6, lane CL): `diro task
//! list`, `show NAME`, `run NAME` with `--dry-run` and `--unattended`,
//! and `schedule NAME`, which prints the schedule line and "Nothing is
//! scheduled by diroxide.". The watch family's exit codes
//! (`diroxide_ops::hot::EXIT_*`).
//!
//! Reserved by the contract step (lane P6): the route in `lib.rs`
//! (`Invocation::Task`, its parse arm and its run arm) and this stub,
//! which keeps the words after `task` as they were typed, says "Not built
//! yet: diro task." and exits with the family's "could not run" code.
//! Lane CL owns this file and replaces [`TaskArgs`], [`parse`] and
//! [`run`]; it never needs to edit `lib.rs`.

use std::io::Write;

use diroxide_ops::hot::EXIT_COULD_NOT_RUN;

use crate::CliError;

/// The line the stub says.
pub const NOT_BUILT: &str = "Not built yet: diro task.";

/// What `diro task` was asked. Lane CL replaces it with the parsed form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskArgs {
    /// The words after `task`, as typed.
    pub words: Vec<String>,
}

/// Reads the words after `task`.
pub fn parse(args: &[String]) -> Result<TaskArgs, CliError> {
    Ok(TaskArgs {
        words: args.to_vec(),
    })
}

/// Runs `diro task`; the exit code.
pub fn run(args: &TaskArgs, out: &mut dyn Write) -> Result<i32, CliError> {
    let _ = args;
    writeln!(out, "{NOT_BUILT}").map_err(|e| CliError::Failed(e.to_string()))?;
    Ok(EXIT_COULD_NOT_RUN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stub_says_it_is_not_built_and_could_not_run() {
        let args = parse(&["list".to_owned()]).unwrap();
        assert_eq!(args.words, ["list"]);
        let mut out = Vec::new();
        assert_eq!(run(&args, &mut out).unwrap(), EXIT_COULD_NOT_RUN);
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "Not built yet: diro task.\n"
        );
        assert_eq!(NOT_BUILT.chars().count(), 25);
    }
}
