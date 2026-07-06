use agent_memory::{
    MarkdownMemoryProjection, MemoryKind, MemoryProjection, MemoryRecord, MemoryScope, MemoryStatus,
};

#[tokio::test]
async fn projection_is_bounded_and_separates_active_topic_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("memory");
    let projection = MarkdownMemoryProjection::new(&root);
    let mut records = Vec::new();
    for index in 0..240 {
        records.push(
            MemoryRecord::builder(
                MemoryScope::project("rust-agent"),
                MemoryKind::Fact,
                format!("fact {index}: stable project knowledge"),
            )
            .source(format!("episode:{index}"))
            .build()
            .unwrap(),
        );
    }
    records.push(
        MemoryRecord::builder(
            MemoryScope::project("rust-agent"),
            MemoryKind::Procedure,
            "Run cargo test before merge",
        )
        .build()
        .unwrap(),
    );
    let mut superseded = MemoryRecord::builder(
        MemoryScope::project("rust-agent"),
        MemoryKind::Fact,
        "obsolete fact must not be projected",
    )
    .build()
    .unwrap();
    superseded.status = MemoryStatus::Superseded;
    records.push(superseded);

    projection.refresh(&records).await.unwrap();

    let index = std::fs::read_to_string(root.join("MEMORY.md")).unwrap();
    let facts = std::fs::read_to_string(root.join("facts.md")).unwrap();
    let procedures = std::fs::read_to_string(root.join("procedures.md")).unwrap();
    assert!(index.lines().count() <= 200);
    assert!(index.len() <= 25 * 1024);
    assert!(facts.contains("stable project knowledge"));
    assert!(!facts.contains("obsolete fact"));
    assert!(procedures.contains("cargo test"));
}

#[tokio::test]
async fn a_projection_error_does_not_overwrite_existing_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("memory");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("MEMORY.md"), "previous index").unwrap();
    let blocking_path = temp.path().join("not-a-directory");
    std::fs::write(&blocking_path, "file").unwrap();
    let projection = MarkdownMemoryProjection::new(blocking_path.join("memory"));

    let result = projection.refresh(&[]).await;
    assert!(result.is_err());
    assert_eq!(
        std::fs::read_to_string(root.join("MEMORY.md")).unwrap(),
        "previous index"
    );
}
