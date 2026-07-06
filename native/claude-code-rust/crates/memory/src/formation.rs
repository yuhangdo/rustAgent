use std::collections::HashSet;
use std::sync::Arc;

use crate::{
    MemoryEpisode, MemoryError, MemoryExtractor, MemoryProjection, MemoryRecord, MemoryScope,
    MemoryService,
};

#[derive(Debug, Clone, Default)]
pub struct FormationReport {
    pub stored: Vec<MemoryRecord>,
    pub rejected_candidates: usize,
}

pub struct MemoryFormationService {
    memory: Arc<dyn MemoryService>,
    extractor: Arc<dyn MemoryExtractor>,
    projection: Option<Arc<dyn MemoryProjection>>,
}

impl MemoryFormationService {
    pub fn new(
        memory: Arc<dyn MemoryService>,
        extractor: Arc<dyn MemoryExtractor>,
    ) -> Self {
        Self {
            memory,
            extractor,
            projection: None,
        }
    }

    pub fn with_projection(mut self, projection: Arc<dyn MemoryProjection>) -> Self {
        self.projection = Some(projection);
        self
    }

    pub async fn form(&self, episode: &MemoryEpisode) -> Result<FormationReport, MemoryError> {
        let candidates = self.extractor.extract(episode).await?;
        let mut records = Vec::new();
        let mut rejected_candidates = 0;
        for candidate in candidates {
            match candidate.into_record() {
                Ok(record) => records.push(record),
                Err(MemoryError::Invalid(_)) => rejected_candidates += 1,
                Err(error) => return Err(error),
            }
        }

        let stored = if records.is_empty() {
            Vec::new()
        } else {
            self.memory.remember_batch(records).await?
        };
        if let Some(projection) = &self.projection {
            let scopes = unique_scopes(&stored, &episode.scope);
            let active = self.memory.list_active(&scopes).await?;
            projection.refresh(&active).await?;
        }
        Ok(FormationReport {
            stored,
            rejected_candidates,
        })
    }
}

fn unique_scopes(records: &[MemoryRecord], fallback: &MemoryScope) -> Vec<MemoryScope> {
    let mut seen = HashSet::new();
    let mut scopes = records
        .iter()
        .map(|record| record.scope.clone())
        .filter(|scope| seen.insert(scope.clone()))
        .collect::<Vec<_>>();
    if scopes.is_empty() {
        scopes.push(fallback.clone());
    }
    scopes
}
