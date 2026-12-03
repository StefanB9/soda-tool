//! Helpers shared by the unit tests.

use proptest::test_runner::TestCaseError;

/// Runs an `anyhow` property body, reporting its failure as a proptest failure:
/// `?` inside `proptest!` cannot convert an `anyhow::Error`, which is not a
/// `std::error::Error`.
pub(crate) fn property(body: anyhow::Result<()>) -> Result<(), TestCaseError> {
    body.map_err(|error| TestCaseError::fail(format!("{error:#}")))
}
