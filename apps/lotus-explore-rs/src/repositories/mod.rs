// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Repository layer: a thin boundary between search orchestration and transport.
//!
//! The port itself — the trait the domain asks, and the error it is told about
//! — lives in `lotus-explore-core`, because the domain is what defines it.
//! What is here is the implementation: the hybrid repository that talks to the
//! REST API and to SPARQL, and the mock the tests use.

pub mod hybrid;
#[cfg(test)]
pub mod mock;

/// App-local extension of [`LotusRepository`] providing native temporary-file
/// spooling without introducing filesystem dependencies into `lotus-explore-core`.
#[cfg(not(target_arch = "wasm32"))]
pub trait AppRepository: lotus_explore_core::ports::LotusRepository {
    /// Execute a result query and spool the whole answer to a temporary file.
    async fn sparql_tempfile(
        &self,
        query: &str,
    ) -> Result<tempfile::NamedTempFile, lotus_explore_core::ports::RepositoryError> {
        use std::io::{Seek, Write};
        let body = self.sparql_body(query).await?;
        let mut file = tempfile::NamedTempFile::new().map_err(|e| {
            lotus_explore_core::ports::RepositoryError::parse(format!(
                "tempfile create failed: {e}"
            ))
        })?;
        file.write_all(&body).map_err(|e| {
            lotus_explore_core::ports::RepositoryError::parse(format!("tempfile write failed: {e}"))
        })?;
        file.as_file_mut().rewind().map_err(|e| {
            lotus_explore_core::ports::RepositoryError::parse(format!(
                "tempfile rewind failed: {e}"
            ))
        })?;
        Ok(file)
    }
}

/// On `wasm32`, no temporary-file spool exists; all [`LotusRepository`]
/// implementations satisfy [`AppRepository`].
#[cfg(target_arch = "wasm32")]
pub trait AppRepository: lotus_explore_core::ports::LotusRepository {}

#[cfg(target_arch = "wasm32")]
impl<T: lotus_explore_core::ports::LotusRepository> AppRepository for T {}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    #![allow(clippy::expect_used)]

    use super::AppRepository;
    use crate::repositories::mock::MockRepository;
    use lotus_explore_core::ports::RepositoryError;
    use std::io::Read;

    #[test]
    fn default_sparql_tempfile_spools_body_and_rewinds() {
        let repo = MockRepository::sparql_only(b"compound,taxon\nQ1,Q2\n".to_vec());
        let mut file = futures::executor::block_on(repo.sparql_tempfile("SELECT * WHERE {}"))
            .expect("tempfile spool succeeds");
        let mut contents = String::new();
        file.as_file_mut()
            .read_to_string(&mut contents)
            .expect("rewound tempfile is readable from start");
        assert_eq!(contents, "compound,taxon\nQ1,Q2\n");
    }

    #[test]
    fn default_sparql_tempfile_propagates_transport_error() {
        let repo = MockRepository::sparql_error("endpoint down");
        let err = futures::executor::block_on(repo.sparql_tempfile("SELECT * WHERE {}"))
            .expect_err("transport failure must propagate");
        assert_eq!(err, RepositoryError::network("endpoint down"));
    }
}
