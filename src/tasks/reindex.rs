//! Rebuild the Tantivy search index from the patient database.
//!
//! The search index is only kept in sync incrementally by REST/web write
//! handlers. If the index is wiped, rebuilt on a new host, or the DB has
//! patients that pre-date the search wiring, those rows are unfindable until
//! they are re-saved. This task walks every active patient in pages and
//! re-indexes them.
//!
//! Usage: `master-patient-index task reindex`
//!
//! Optional CLI vars:
//!   - `page_size` (default 500)

use std::sync::Arc;

use async_trait::async_trait;
use loco_rs::{
    Result as LocoResult,
    app::AppContext,
    errors::Error as LocoError,
    task::{Task, TaskInfo, Vars},
};

use crate::Result;
use crate::config::Config as MpiConfig;
use crate::db::{PatientRepository, SeaOrmPatientRepository};
use crate::search::SearchEngine;

/// Summary of a reindex run, returned by [`reindex_all`] for observability.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReindexStats {
    /// Number of patients re-indexed.
    pub indexed: usize,
    /// Number of pages fetched from the repository.
    pub pages: usize,
}

/// Walk every active patient and re-index them in `page_size` chunks.
///
/// For each patient we first delete the existing document by id then add the
/// fresh one — that keeps the index consistent if a patient was previously
/// indexed under stale data and avoids duplicates from Tantivy's append-only
/// document model.
pub async fn reindex_all(
    repository: &dyn PatientRepository,
    search_engine: &SearchEngine,
    page_size: u64,
) -> Result<ReindexStats> {
    assert!(page_size > 0, "page_size must be greater than zero");

    let mut stats = ReindexStats::default();
    let mut offset: u64 = 0;

    loop {
        let batch = repository.list_active(page_size, offset).await?;
        if batch.is_empty() {
            break;
        }
        stats.pages += 1;

        for patient in &batch {
            // Best-effort delete of stale doc; index_patient does not
            // overwrite by id, so without this we'd get duplicates.
            let _ = search_engine.delete_patient(&patient.id.to_string());
            search_engine.index_patient(patient)?;
            stats.indexed += 1;
        }

        if (batch.len() as u64) < page_size {
            break;
        }
        offset += page_size;
    }

    Ok(stats)
}

const DEFAULT_PAGE_SIZE: u64 = 500;

/// Loco task that rebuilds the search index against the live DB.
pub struct ReindexTask;

#[async_trait]
impl Task for ReindexTask {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "reindex".to_string(),
            detail: "Rebuild the Tantivy search index from every active patient in the DB."
                .to_string(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &Vars) -> LocoResult<()> {
        let page_size = vars
            .cli_arg("page_size")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|n| *n > 0)
            .unwrap_or(DEFAULT_PAGE_SIZE);

        let mpi_config = MpiConfig::from_env()
            .map_err(|e| LocoError::string(&format!("config load failed: {e}")))?;

        let repository: Arc<dyn PatientRepository> =
            Arc::new(SeaOrmPatientRepository::new(ctx.db.clone()));

        let search_engine = SearchEngine::new(&mpi_config.search.index_path)
            .map_err(|e| LocoError::string(&format!("search engine init failed: {e}")))?;

        tracing::info!(page_size, "reindex starting");
        let stats = reindex_all(repository.as_ref(), &search_engine, page_size)
            .await
            .map_err(|e| LocoError::string(&format!("reindex failed: {e}")))?;
        tracing::info!(
            indexed = stats.indexed,
            pages = stats.pages,
            "reindex complete"
        );

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Result;
    use crate::models::{Gender, HumanName, NameUse, Patient};
    use async_trait::async_trait;
    use std::sync::Mutex;
    use tempfile::TempDir;
    use uuid::Uuid;

    /// Stub repository that returns a fixed list of patients, paginated.
    struct StubRepo {
        patients: Vec<Patient>,
        pages_returned: Mutex<usize>,
    }

    impl StubRepo {
        fn new(patients: Vec<Patient>) -> Self {
            Self {
                patients,
                pages_returned: Mutex::new(0),
            }
        }
    }

    #[async_trait]
    impl PatientRepository for StubRepo {
        async fn create(&self, _patient: &Patient) -> Result<Patient> {
            unimplemented!()
        }
        async fn get_by_id(&self, _id: &Uuid) -> Result<Option<Patient>> {
            unimplemented!()
        }
        async fn update(&self, _patient: &Patient) -> Result<Patient> {
            unimplemented!()
        }
        async fn delete(&self, _id: &Uuid) -> Result<()> {
            unimplemented!()
        }
        async fn search(&self, _query: &str) -> Result<Vec<Patient>> {
            unimplemented!()
        }
        async fn list_active(&self, limit: u64, offset: u64) -> Result<Vec<Patient>> {
            *self.pages_returned.lock().unwrap() += 1;
            let start = offset as usize;
            if start >= self.patients.len() {
                return Ok(vec![]);
            }
            let end = (start + limit as usize).min(self.patients.len());
            Ok(self.patients[start..end].to_vec())
        }
    }

    fn sample_patient(family: &str) -> Patient {
        Patient::new(
            HumanName {
                use_type: Some(NameUse::Official),
                family: family.to_string(),
                given: vec!["Test".to_string()],
                prefix: vec![],
                suffix: vec![],
            },
            Gender::Unknown,
        )
    }

    fn temp_engine() -> (TempDir, SearchEngine) {
        let dir = TempDir::new().unwrap();
        let engine = SearchEngine::new(dir.path()).unwrap();
        (dir, engine)
    }

    #[tokio::test]
    async fn reindex_empty_db_yields_zero() {
        let repo = StubRepo::new(vec![]);
        let (_dir, engine) = temp_engine();
        let stats = reindex_all(&repo, &engine, 100).await.unwrap();
        assert_eq!(
            stats,
            ReindexStats {
                indexed: 0,
                pages: 0
            }
        );
    }

    #[tokio::test]
    async fn reindex_single_page() {
        let patients: Vec<Patient> = (0..10)
            .map(|i| sample_patient(&format!("Smith{i}")))
            .collect();
        let repo = StubRepo::new(patients);
        let (_dir, engine) = temp_engine();
        let stats = reindex_all(&repo, &engine, 100).await.unwrap();
        assert_eq!(stats.indexed, 10);
        assert_eq!(stats.pages, 1);
    }

    #[tokio::test]
    async fn reindex_pages_through_results() {
        let patients: Vec<Patient> = (0..25)
            .map(|i| sample_patient(&format!("Doe{i}")))
            .collect();
        let repo = StubRepo::new(patients);
        let (_dir, engine) = temp_engine();
        let stats = reindex_all(&repo, &engine, 10).await.unwrap();
        assert_eq!(stats.indexed, 25);
        // 10 + 10 + 5 → 3 pages of repository fetches.
        assert_eq!(stats.pages, 3);
    }

    #[tokio::test]
    async fn reindex_exact_page_boundary() {
        // 20 patients with page_size 10: hits the boundary where the second
        // page is full and we'd otherwise loop forever without the
        // short-circuit on `batch.len() < page_size`. A third empty page
        // breaks the loop.
        let patients: Vec<Patient> = (0..20)
            .map(|i| sample_patient(&format!("Lee{i}")))
            .collect();
        let repo = StubRepo::new(patients);
        let (_dir, engine) = temp_engine();
        let stats = reindex_all(&repo, &engine, 10).await.unwrap();
        assert_eq!(stats.indexed, 20);
        assert_eq!(stats.pages, 2);
        // Verify we then asked for a third (empty) page to confirm completion.
        assert_eq!(*repo.pages_returned.lock().unwrap(), 3);
    }

    #[tokio::test]
    async fn reindexed_patient_is_searchable() {
        let patients = vec![sample_patient("Findme")];
        let id = patients[0].id;
        let repo = StubRepo::new(patients);
        let (_dir, engine) = temp_engine();
        reindex_all(&repo, &engine, 100).await.unwrap();
        engine.reload().unwrap();

        let hits = engine.search("Findme", 10).unwrap();
        assert!(
            hits.iter().any(|h| h == &id.to_string()),
            "expected {id} in search hits, got {hits:?}"
        );
    }

    #[tokio::test]
    async fn reindex_twice_does_not_duplicate() {
        let patients = vec![sample_patient("Dup")];
        let id = patients[0].id;
        let repo = StubRepo::new(patients);
        let (_dir, engine) = temp_engine();
        reindex_all(&repo, &engine, 100).await.unwrap();
        reindex_all(&repo, &engine, 100).await.unwrap();
        engine.reload().unwrap();

        let hits = engine.search("Dup", 10).unwrap();
        let matches: Vec<_> = hits
            .iter()
            .filter(|h| h.as_str() == id.to_string())
            .collect();
        assert_eq!(
            matches.len(),
            1,
            "expected exactly one search hit after two reindex runs, got {matches:?}"
        );
    }
}
