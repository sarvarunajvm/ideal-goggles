//! Live bundled-SQLite integration tests for the `rusqlite` migration runner.

use ideal_goggles_migrations::{
    apply_connection_pragmas, has_fts5, read_applied_migrations, run_migrations,
    run_migrations_with, Migration, MigrationError, AUTHORITATIVE_CORE_INDEXES,
    LATEST_SCHEMA_VERSION, V2_EXTENSION_INDEXES,
};
use rusqlite::Connection;

#[test]
fn bundled_runner_applies_authoritative_migrations_idempotently_with_fts5() {
    let mut conn = Connection::open_in_memory().expect("open in-memory SQLite");
    apply_connection_pragmas(&conn).expect("apply pragmas");
    assert!(
        has_fts5(&conn).expect("check compile options"),
        "bundled rusqlite build must enable FTS5"
    );

    let first = run_migrations(&mut conn, 1_735_689_600.0).expect("first migration run");
    assert_eq!(first.applied_versions, vec![1, 2]);
    assert_eq!(first.current_version, LATEST_SCHEMA_VERSION);

    let second = run_migrations(&mut conn, 1_735_689_610.0).expect("second run is idempotent");
    assert!(second.applied_versions.is_empty());
    assert_eq!(second.current_version, LATEST_SCHEMA_VERSION);

    let applied = read_applied_migrations(&conn).expect("read schema_migrations");
    assert_eq!(applied.len(), 2);

    let integrity: String = conn
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .expect("integrity_check");
    assert_eq!(integrity, "ok");

    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'index'")
        .expect("prepare index scan");
    let indexes: Vec<String> = stmt
        .query_map([], |row| row.get(0))
        .expect("query indexes")
        .collect::<Result<_, _>>()
        .expect("collect indexes");
    for expected in AUTHORITATIVE_CORE_INDEXES
        .iter()
        .chain(V2_EXTENSION_INDEXES.iter())
    {
        assert!(
            indexes.iter().any(|name| name == expected),
            "missing index {expected}"
        );
    }
}

#[test]
fn bundled_runner_rejects_checksum_drift_newer_version_and_invalid_timestamp() {
    let mut conn = Connection::open_in_memory().expect("open in-memory SQLite");
    apply_connection_pragmas(&conn).expect("apply pragmas");

    assert!(matches!(
        run_migrations(&mut conn, f64::NAN),
        Err(MigrationError::InvalidTimestamp(_))
    ));

    run_migrations(&mut conn, 100.0).expect("apply baseline");

    // Simulate tampered checksum in schema_migrations.
    conn.execute(
        "UPDATE schema_migrations SET checksum_sha256 = 'deadbeef' WHERE version = 1",
        [],
    )
    .expect("corrupt checksum");
    assert!(matches!(
        run_migrations(&mut conn, 101.0),
        Err(MigrationError::ChecksumMismatch { version: 1, .. })
    ));

    // Simulate newer DB version without mutating the database.
    let mut newer_conn = Connection::open_in_memory().expect("open newer DB");
    newer_conn
        .execute_batch(
            "CREATE TABLE schema_migrations (
                version INTEGER PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                checksum_sha256 TEXT NOT NULL,
                applied_at REAL NOT NULL
            );
            INSERT INTO schema_migrations VALUES (99, 'future', '00', 100.0);",
        )
        .expect("seed future version");
    assert!(matches!(
        run_migrations(&mut newer_conn, 101.0),
        Err(MigrationError::UnsupportedNewerVersion {
            found: 99,
            supported: LATEST_SCHEMA_VERSION
        })
    ));
}

#[test]
fn bundled_runner_rolls_back_failed_migration_atomically() {
    let mut conn = Connection::open_in_memory().expect("open in-memory SQLite");
    let custom = [
        Migration {
            version: 1,
            name: "init_schema_migrations",
            sql: "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    name TEXT NOT NULL UNIQUE,
                    checksum_sha256 TEXT NOT NULL,
                    applied_at REAL NOT NULL
                  );
                  CREATE TABLE good_table (id INTEGER PRIMARY KEY);",
        },
        Migration {
            version: 2,
            name: "broken_step",
            sql: "CREATE TABLE partial_table (id INTEGER PRIMARY KEY);
                  INSERT INTO nonexistent_table VALUES (1);",
        },
    ];

    let err = run_migrations_with(&mut conn, &custom, 100.0).expect_err("step 2 must fail");
    assert!(matches!(err, MigrationError::Sqlite(_)));

    let partial_exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'partial_table')",
            [],
            |row| row.get(0),
        )
        .expect("check partial_table");
    assert!(
        !partial_exists,
        "failed migration must roll back partial DDL atomically"
    );

    let applied = read_applied_migrations(&conn).expect("read applied");
    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0].0, 1);
}
