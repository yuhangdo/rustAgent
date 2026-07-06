use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use async_trait::async_trait;

use crate::{MemoryError, MemoryKind, MemoryProjection, MemoryRecord, MemoryStatus};

const INDEX_MAX_LINES: usize = 200;
const INDEX_MAX_BYTES: usize = 25 * 1024;
const INDEX_LINE_MAX_CHARS: usize = 150;
const TOPIC_FILES: &[(MemoryKind, &str, &str)] = &[
    (MemoryKind::Fact, "facts.md", "Facts"),
    (MemoryKind::Preference, "preferences.md", "Preferences"),
    (MemoryKind::Procedure, "procedures.md", "Procedures"),
    (MemoryKind::Gotcha, "gotchas.md", "Gotchas"),
    (MemoryKind::Core, "core.md", "Core Memory"),
];

pub struct MarkdownMemoryProjection {
    root: PathBuf,
}

impl MarkdownMemoryProjection {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
}

#[async_trait]
impl MemoryProjection for MarkdownMemoryProjection {
    async fn refresh(&self, records: &[MemoryRecord]) -> Result<(), MemoryError> {
        let rendered = render_projection(records);
        std::fs::create_dir_all(&self.root).map_err(projection_error)?;
        for (name, content) in rendered {
            atomic_write(&self.root.join(name), content.as_bytes())?;
        }
        Ok(())
    }
}

fn render_projection(records: &[MemoryRecord]) -> BTreeMap<&'static str, String> {
    let active = records
        .iter()
        .filter(|record| record.status == MemoryStatus::Active)
        .collect::<Vec<_>>();
    let mut files = BTreeMap::new();
    for (kind, file_name, heading) in TOPIC_FILES {
        let mut body = format!("# {heading}\n\n");
        for record in active.iter().filter(|record| record.kind == *kind) {
            body.push_str(&render_record(record));
            body.push('\n');
        }
        files.insert(*file_name, body);
    }
    files.insert("MEMORY.md", render_index(&active));
    files
}

fn render_index(records: &[&MemoryRecord]) -> String {
    let mut lines = vec!["# Project Memory Index".to_string()];
    for record in records {
        let source = record.sources.first().map_or("no-source", String::as_str);
        let line = truncate_chars(
            &format!(
                "- {} [{}] {} (source: {})",
                topic_file(record.kind),
                record.id,
                one_line(&record.content),
                source
            ),
            INDEX_LINE_MAX_CHARS,
        );
        if lines.len() >= INDEX_MAX_LINES {
            break;
        }
        let next_bytes = lines.iter().map(String::len).sum::<usize>() + lines.len() + line.len();
        if next_bytes > INDEX_MAX_BYTES {
            break;
        }
        lines.push(line);
    }
    let mut output = lines.join("\n");
    output.push('\n');
    output
}

fn render_record(record: &MemoryRecord) -> String {
    let sources = if record.sources.is_empty() {
        "no-source".to_string()
    } else {
        record.sources.join(", ")
    };
    format!(
        "## {}\n\n{}\n\n- Scope: `{}`\n- Confidence: {:.2}\n- Importance: {:.2}\n- Recorded: {}\n- Sources: {}\n",
        record.id,
        record.content.trim(),
        record.scope.label(),
        record.confidence,
        record.importance,
        record.recorded_at.to_rfc3339(),
        sources
    )
}

fn topic_file(kind: MemoryKind) -> &'static str {
    TOPIC_FILES
        .iter()
        .find_map(|(candidate, file, _)| (*candidate == kind).then_some(*file))
        .unwrap_or("facts.md")
}

fn one_line(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        value.to_string()
    } else {
        value.chars().take(limit).collect()
    }
}

fn atomic_write(path: &Path, content: &[u8]) -> Result<(), MemoryError> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| MemoryError::Projection("projection path has no file name".into()))?;
    let nonce = uuid::Uuid::new_v4();
    let temporary = path.with_file_name(format!(".{file_name}.{nonce}.tmp"));
    let backup = path.with_file_name(format!(".{file_name}.{nonce}.bak"));
    std::fs::write(&temporary, content).map_err(projection_error)?;

    let had_previous = path.exists();
    if had_previous {
        std::fs::rename(path, &backup).map_err(projection_error)?;
    }
    if let Err(error) = std::fs::rename(&temporary, path) {
        if had_previous {
            let _ = std::fs::rename(&backup, path);
        }
        let _ = std::fs::remove_file(&temporary);
        return Err(projection_error(error));
    }
    if had_previous {
        std::fs::remove_file(backup).map_err(projection_error)?;
    }
    Ok(())
}

fn projection_error(error: impl std::fmt::Display) -> MemoryError {
    MemoryError::Projection(error.to_string())
}
