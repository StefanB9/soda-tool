//! Where the store lives and who writes to it, from flags and environment.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use soda_store::Actor;

/// The database file: `--db`, else `SODA_DB`, else `%APPDATA%\soda\soda.db`.
/// `var` reads an environment variable, so tests pass their own.
pub(crate) fn database_path(
    flag: Option<PathBuf>,
    var: impl Fn(&str) -> Option<String>,
) -> Result<PathBuf> {
    if let Some(path) = flag {
        return Ok(path);
    }
    if let Some(path) = var("SODA_DB").filter(|path| !path.trim().is_empty()) {
        return Ok(PathBuf::from(path));
    }
    match var("APPDATA") {
        Some(dir) => Ok(PathBuf::from(dir).join("soda").join("soda.db")),
        None => bail!("no database: pass --db or set SODA_DB"),
    }
}

/// The user recorded on writes: `USERNAME` (Windows), else `USER`.
pub(crate) fn actor(var: impl Fn(&str) -> Option<String>) -> Result<Actor> {
    match var("USERNAME").or_else(|| var("USER")) {
        Some(name) => Ok(Actor::new(name)?),
        None => bail!("cannot tell who you are: set USERNAME"),
    }
}

/// The single-threaded runtime the store runs on.
pub(crate) fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        // sqlx's connection pool times its acquires.
        .enable_time()
        .build()
        .context("cannot start the async runtime")
}

#[cfg(test)]
mod tests {
    use anyhow::Result;

    use super::*;

    fn env(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        }
    }

    #[test]
    fn test_database_path_prefers_the_flag_then_soda_db_then_appdata() -> Result<()> {
        let all = env(&[("SODA_DB", "env.db"), ("APPDATA", "C:/AppData")]);
        assert_eq!(
            database_path(Some(PathBuf::from("flag.db")), &all)?,
            PathBuf::from("flag.db")
        );
        assert_eq!(database_path(None, &all)?, PathBuf::from("env.db"));
        assert_eq!(
            database_path(None, env(&[("APPDATA", "C:/AppData")]))?,
            PathBuf::from("C:/AppData").join("soda").join("soda.db")
        );
        assert!(database_path(None, env(&[])).is_err());
        Ok(())
    }

    #[test]
    fn test_actor_comes_from_username_or_user() -> Result<()> {
        assert_eq!(
            actor(env(&[("USERNAME", "jane"), ("USER", "x")]))?.as_str(),
            "jane"
        );
        assert_eq!(actor(env(&[("USER", "joe")]))?.as_str(), "joe");
        assert!(actor(env(&[])).is_err());
        Ok(())
    }
}

#[cfg(test)]
mod runtime_tests {
    use anyhow::Result;
    use soda_store::{Actor, SqliteStore, SystemClock};

    #[test]
    fn test_runtime_can_open_a_store() -> Result<()> {
        super::runtime()?.block_on(async {
            let store = SqliteStore::in_memory(SystemClock, Actor::new("tester")?).await?;
            store.close().await;
            Ok(())
        })
    }
}
