//! Processes and files behind a trait, so tasks are tested with mocks.

use std::{fs, io::ErrorKind, path::Path, process::Command};

use anyhow::{Context, Result};

/// A program to run in the workspace root.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Invocation<'a> {
    /// The program.
    pub(crate) program: &'a str,
    /// Its arguments.
    pub(crate) args: &'a [&'a str],
    /// Environment variables set for it, on top of the inherited ones.
    pub(crate) env: &'a [(&'a str, &'a str)],
}

impl<'a> Invocation<'a> {
    /// `program args`.
    pub(crate) fn new(program: &'a str, args: &'a [&'a str]) -> Self {
        Self {
            program,
            args,
            env: &[],
        }
    }

    /// The same invocation with `env` set.
    pub(crate) fn with_env(self, env: &'a [(&'a str, &'a str)]) -> Self {
        Self { env, ..self }
    }
}

/// Runs programs, deletes and copies files.
pub(crate) trait Host {
    /// Runs an invocation to completion; true if it succeeded.
    fn run(&mut self, invocation: &Invocation<'_>) -> Result<bool>;

    /// Deletes a file; false if there is none.
    fn remove_file(&mut self, path: &Path) -> Result<bool>;

    /// Copies a file; one with the new name is replaced.
    fn copy_file(&mut self, from: &Path, to: &Path) -> Result<()>;
}

/// The real system.
pub(crate) struct SystemHost;

impl Host for SystemHost {
    fn run(&mut self, invocation: &Invocation<'_>) -> Result<bool> {
        let status = Command::new(invocation.program)
            .args(invocation.args)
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

    fn remove_file(&mut self, path: &Path) -> Result<bool> {
        match fs::remove_file(path) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    fn copy_file(&mut self, from: &Path, to: &Path) -> Result<()> {
        fs::copy(from, to)?;
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::path::{Path, PathBuf};

    use anyhow::{Result, ensure};

    use super::{Host, Invocation};

    /// Records each invocation as `program args`; fails the one at `fail_at`,
    /// if any.
    #[derive(Debug, Default)]
    pub(crate) struct MockHost {
        pub(crate) calls: Vec<String>,
        /// The environment of each call, as `NAME=value`.
        pub(crate) env: Vec<Vec<String>>,
        pub(crate) fail_at: Option<usize>,
        /// The files that exist.
        pub(crate) files: Vec<PathBuf>,
        /// A file that cannot be deleted.
        pub(crate) in_use: Option<PathBuf>,
        /// The files that were copied, with their new names.
        pub(crate) copies: Vec<(PathBuf, PathBuf)>,
    }

    impl Host for MockHost {
        fn run(&mut self, invocation: &Invocation<'_>) -> Result<bool> {
            let ok = self.fail_at != Some(self.calls.len());
            self.env.push(
                invocation
                    .env
                    .iter()
                    .map(|(name, value)| format!("{name}={value}"))
                    .collect(),
            );
            self.calls.push(format!(
                "{} {}",
                invocation.program,
                invocation.args.join(" ")
            ));
            Ok(ok)
        }

        fn remove_file(&mut self, path: &Path) -> Result<bool> {
            ensure!(self.in_use.as_deref() != Some(path), "in use");
            let before = self.files.len();
            self.files.retain(|file| file != path);
            Ok(self.files.len() < before)
        }

        fn copy_file(&mut self, from: &Path, to: &Path) -> Result<()> {
            self.copies.push((from.to_owned(), to.to_owned()));
            Ok(())
        }
    }
}
