//! Runs user scripts as child processes.
//!
//! Scripts are **not** sandboxed, they have the user's full rights. This crate makes sure that exactly the
//! approved command runs, with a minimal environment, and that the whole process tree is gone at the end.

mod look;
mod run;

use osint_engine::{Pending, ScriptEnd, ScriptFacts, ScriptHost, ScriptJob, ScriptTrouble};
use osint_model::ScriptRules;

#[derive(Debug, Clone, Copy, Default)]
pub struct Scripts;

impl ScriptHost for Scripts {
    fn look(&self, rules: &ScriptRules) -> Result<ScriptFacts, ScriptTrouble> {
        look::look(rules)
    }

    fn run(&self, job: ScriptJob) -> Pending<'_, ScriptEnd> {
        Box::pin(run::run(job))
    }
}
