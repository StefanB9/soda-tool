//! Processes behind a trait, so tasks are tested with mocks.

use std::process::Command;

use anyhow::{Context, Result};

/// A program to run, where, and with which extra environment variables.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Invocation<'a> {
    /// The program.
    pub(crate) program: &'a str,
    /// Its arguments.
    pub(crate) args: &'a [&'a str],
    /// The directory to run in, relative to the workspace root.
    pub(crate) dir: &'a str,
    /// Variables set on top of the inherited environment.
    pub(crate) env: &'a [(&'a str, &'a str)],
}

impl<'a> Invocation<'a> {
    /// `program args` in the workspace root with the inherited environment.
    pub(crate) fn new(program: &'a str, args: &'a [&'a str]) -> Self {
        Self {
            program,
            args,
            dir: ".",
            env: &[],
        }
    }
}

/// Runs programs.
pub(crate) trait Host {
    /// Runs an invocation to completion; true if it succeeded.
    fn run(&mut self, invocation: &Invocation<'_>) -> Result<bool>;
}

/// The real system.
pub(crate) struct SystemHost;

impl Host for SystemHost {
    fn run(&mut self, invocation: &Invocation<'_>) -> Result<bool> {
        let status = Command::new(invocation.program)
            .args(invocation.args)
            .current_dir(invocation.dir)
            .envs(invocation.env.iter().copied())
            .status()
            .with_context(|| {
                format!(
                    "cannot run {} {}",
                    invocation.program,
                    invocation.args.join(" ")
                )
            })?;
        Ok(status.success())
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use anyhow::Result;

    use super::{Host, Invocation};

    /// Records each invocation as `[dir] VAR=value program args`; fails the
    /// one at `fail_at`, if any.
    #[derive(Debug, Default)]
    pub(crate) struct MockHost {
        pub(crate) calls: Vec<String>,
        pub(crate) fail_at: Option<usize>,
    }

    impl Host for MockHost {
        fn run(&mut self, invocation: &Invocation<'_>) -> Result<bool> {
            let ok = self.fail_at != Some(self.calls.len());
            let mut env = String::new();
            for (name, value) in invocation.env {
                env.push_str(name);
                env.push('=');
                env.push_str(value);
                env.push(' ');
            }
            self.calls.push(format!(
                "[{}] {env}{} {}",
                invocation.dir,
                invocation.program,
                invocation.args.join(" ")
            ));
            Ok(ok)
        }
    }
}
