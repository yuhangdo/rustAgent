use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use chrono::Utc;
use rusqlite::Connection;

use crate::sqlite::{all_records, get_record, record_matches_query, search_fts};
use crate::{MemoryError, MemoryId, MemoryRecord, RecallBundle, RecallEvidence, RecallQuery};

const RRF_K: f32 = 60.0;

#[derive(Clone)]
struct RankedCandidate {
    record: MemoryRecord,
    reciprocal_rank: f32,
    lexical_strength: f32,
    vector_similarity: f32,
    score: f32,
}

pub(crate) fn recall(
    connection: &Connection,
    query: RecallQuery,
) -> Result<RecallBundle, MemoryError> {
    let mut candidates = HashMap::<MemoryId, RankedCandidate>::new();
    let mut lexical_queries = vec![query.text.clone()];
    lexical_queries.extend(
        query
            .subqueries
            .iter()
            .filter(|value| !value.trim().is_empty())
            .cloned(),
    );

    for text in &lexical_queries {
        for (rank, (_, id)) in search_fts(connection, "memory_fts", "content", text)?
            .into_iter()
            .enumerate()
        {
            let id = MemoryId::new(id);
            let Some(record) = get_record(connection, &id)? else {
                continue;
            };
            if !record_matches_query(&record, &query) {
                continue;
            }
            let candidate = candidates.entry(id).or_insert_with(|| RankedCandidate {
                record,
                reciprocal_rank: 0.0,
                lexical_strength: 0.0,
                vector_similarity: 0.0,
                score: 0.0,
            });
            candidate.reciprocal_rank += reciprocal_rank(rank);
            candidate.lexical_strength = candidate.lexical_strength.max(1.0 / (rank as f32 + 1.0));
        }
    }

    let vector_path = query
        .query_embedding
        .as_ref()
        .is_some_and(|value| !value.is_empty());
    if let Some(query_embedding) = query.query_embedding.as_ref() {
        let mut vector_records = all_records(connection)?
            .into_iter()
            .filter(|record| record_matches_query(record, &query))
            .filter_map(|record| {
                let similarity = record
                    .embedding
                    .as_deref()
                    .and_then(|embedding| cosine_similarity(query_embedding, embedding))?;
                (similarity > 0.05).then_some((record, similarity))
            })
            .collect::<Vec<_>>();
        vector_records.sort_by(|left, right| descending(left.1, right.1));
        for (rank, (record, similarity)) in vector_records.into_iter().enumerate() {
            let candidate =
                candidates
                    .entry(record.id.clone())
                    .or_insert_with(|| RankedCandidate {
                        record,
                        reciprocal_rank: 0.0,
                        lexical_strength: 0.0,
                        vector_similarity: 0.0,
                        score: 0.0,
                    });
            candidate.reciprocal_rank += reciprocal_rank(rank);
            candidate.vector_similarity = candidate.vector_similarity.max(similarity);
        }
    }

    let path_count = lexical_queries.len() + usize::from(vector_path);
    let max_reciprocal_rank = path_count.max(1) as f32 * reciprocal_rank(0);
    let now = Utc::now();
    let mut ranked = candidates
        .into_values()
        .map(|mut candidate| {
            let fused = (candidate.reciprocal_rank / max_reciprocal_rank).clamp(0.0, 1.0);
            let age_days = now
                .signed_duration_since(candidate.record.recorded_at)
                .num_days()
                .max(0) as f32;
            let recency = 2.0_f32.powf(-age_days / 30.0);
            candidate.score = (0.35 * fused
                + 0.25 * candidate.lexical_strength
                + 0.20 * candidate.vector_similarity
                + 0.12 * candidate.record.confidence
                + 0.06 * candidate.record.importance
                + 0.02 * recency)
                .clamp(0.0, 1.0);
            candidate
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|left, right| {
        descending(left.score, right.score)
            .then_with(|| right.record.recorded_at.cmp(&left.record.recorded_at))
            .then_with(|| left.record.id.as_str().cmp(right.record.id.as_str()))
    });

    let mut evidence = Vec::new();
    let mut estimated_tokens = 0;
    let mut rejected_candidates = 0;
    let mut seen_content = HashSet::new();
    for candidate in ranked {
        let fingerprint = content_fingerprint(&candidate.record.content);
        let tokens = estimate_tokens(&candidate.record.content);
        if candidate.score < query.min_score
            || !seen_content.insert(fingerprint)
            || estimated_tokens + tokens > query.token_budget
        {
            rejected_candidates += 1;
            continue;
        }
        estimated_tokens += tokens;
        evidence.push(RecallEvidence {
            record: candidate.record,
            score: candidate.score,
        });
        if evidence.len() >= query.limit {
            break;
        }
    }
    evidence.sort_by_key(|item| item.record.recorded_at);

    Ok(RecallBundle {
        evidence,
        estimated_tokens,
        rejected_candidates,
    })
}

fn reciprocal_rank(rank: usize) -> f32 {
    1.0 / (RRF_K + rank as f32 + 1.0)
}

fn cosine_similarity(left: &[f32], right: &[f32]) -> Option<f32> {
    if left.len() != right.len() || left.is_empty() {
        return None;
    }
    let dot = left
        .iter()
        .zip(right)
        .map(|(left, right)| left * right)
        .sum::<f32>();
    let left_norm = left.iter().map(|value| value * value).sum::<f32>().sqrt();
    let right_norm = right.iter().map(|value| value * value).sum::<f32>().sqrt();
    if left_norm == 0.0 || right_norm == 0.0 {
        return None;
    }
    Some((dot / (left_norm * right_norm)).clamp(-1.0, 1.0))
}

fn descending(left: f32, right: f32) -> Ordering {
    right.partial_cmp(&left).unwrap_or(Ordering::Equal)
}

fn content_fingerprint(content: &str) -> String {
    content
        .split(|character: char| !character.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

fn estimate_tokens(content: &str) -> usize {
    content.chars().count().div_ceil(4).max(1)
}
