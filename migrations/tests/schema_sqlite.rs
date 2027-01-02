//! Real SQLite execution tests for the embedded authoritative migrations.
//!
//! Runs the exact `.sql` files from `migrations/sql/` against a real SQLite engine
//! (with FTS5 and `foreign_keys = ON`) until `rusqlite` is added in M2.3.

use ideal_goggles_migrations::{
    AUTHORITATIVE_CORE_INDEXES, CONNECTION_PRAGMAS, LATEST_SCHEMA_VERSION, MIGRATIONS,
    V2_EXTENSION_INDEXES,
};
use std::process::Command;

fn python_exe() -> &'static str {
    let ok = Command::new("python3")
        .arg("--version")
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false);
    if ok {
        "python3"
    } else {
        "python"
    }
}

#[test]
fn embedded_sql_migrations_execute_cleanly_against_real_sqlite() {
    let script = r#"
import json, sqlite3, sys

payload = json.loads(sys.stdin.read())
conn = sqlite3.connect(":memory:", isolation_level=None)
conn.executescript(payload["pragmas"])

# Apply migrations atomically inside explicit transactions
for mig in payload["migrations"]:
    checksum = mig["checksum"].replace("'", "''")
    name = mig["name"].replace("'", "''")
    tx_sql = (
        "BEGIN IMMEDIATE;\n"
        + mig["sql"]
        + "\nINSERT INTO schema_migrations (version, name, checksum_sha256, applied_at) "
        + f"VALUES ({mig['version']}, '{name}', '{checksum}', 1735689600.0);\n"
        + "COMMIT;\n"
    )
    conn.executescript(tx_sql)

# Re-apply must be idempotent
for mig in payload["migrations"]:
    conn.executescript(mig["sql"])

# Verify schema integrity and foreign keys
assert conn.execute("PRAGMA integrity_check").fetchone()[0] == "ok"
assert conn.execute("PRAGMA foreign_key_check").fetchall() == []
assert conn.execute("PRAGMA foreign_keys").fetchone()[0] == 1

# Verify all 19 authoritative core indexes + 3 v2 extension indexes
indexes = {
    row[0]
    for row in conn.execute("SELECT name FROM sqlite_master WHERE type = 'index'").fetchall()
}
for name in payload["core_indexes"] + payload["v2_indexes"]:
    assert name in indexes, f"missing index: {name}"

# Verify seeded settings use numeric REAL timestamps (fixes D-04) and schema_version=2
rows = dict(conn.execute("SELECT key, value FROM settings").fetchall())
assert rows["schema_version"] == str(payload["latest_version"])
assert rows["index_version"] == "1"
types = {
    row[0]: row[1]
    for row in conn.execute("SELECT key, typeof(updated_at) FROM settings").fetchall()
}
assert types["schema_version"] == "real"
assert types["index_version"] == "real"

# Reject TEXT timestamps in photos.indexed_at (fixes D-04)
try:
    conn.execute(
        "INSERT INTO photos (path, folder, filename, ext, size, created_ts, modified_ts, sha1, indexed_at) "
        "VALUES ('/p/bad.jpg', '/p', 'bad.jpg', 'jpg', 10, 1.0, 1.0, 'abc', '2026-01-01T00:00:00Z')"
    )
    raise AssertionError("ISO TEXT indexed_at should be rejected")
except sqlite3.IntegrityError:
    pass

# Reject orphan exif / thumbnails rows (fixes D-19 / D-06)
for bad_sql in [
    "INSERT INTO exif (file_id, camera_make) VALUES (999, 'Fujifilm')",
    "INSERT INTO thumbnails (file_id, thumb_path, width, height, format, generated_at) VALUES (999, '/t.webp', 384, 256, 'webp', 1.0)",
]:
    try:
        conn.execute(bad_sql)
        raise AssertionError(f"orphan row should fail FK: {bad_sql}")
    except sqlite3.IntegrityError:
        pass

# Full roundtrip across photos, exif, embeddings, people, faces, thumbnails, tags, ocr_text, consent_records, FTS5
conn.execute(
    "INSERT INTO photos (id, path, folder, filename, ext, size, created_ts, modified_ts, sha1, indexed_at) "
    "VALUES (42, '/photos/2026/beach.jpg', '/photos/2026', 'beach.jpg', 'jpg', 1234, 10.0, 20.0, ?, 30.0)",
    ("a" * 64,),
)
conn.execute(
    "INSERT INTO exif (file_id, camera_make, camera_model, lens, iso, aperture, focal_length, orientation) "
    "VALUES (42, 'Fujifilm', 'X-T5', 'XF 23mm', 125, 2.0, 23.0, 6)"
)
conn.execute(
    "INSERT INTO embeddings (file_id, clip_vector, embedding_model, vector_dim, blob_format, processed_at) "
    "VALUES (42, zeroblob(2048), 'clip-vit-b-32', 512, 'f32_le_v1', 31.0)"
)
conn.execute(
    "INSERT INTO thumbnails (file_id, thumb_path, width, height, format, size_preset, generated_at) "
    "VALUES (42, '42/00/42.webp', 384, 256, 'webp', 'medium', 32.0)"
)
conn.execute(
    "INSERT INTO people (id, name, face_vector, sample_count, encrypted, created_at, updated_at) "
    "VALUES (7, 'Alex', X'010203', 1, 1, 33.0, 33.0)"
)
conn.execute(
    "INSERT INTO faces (file_id, person_id, box_xyxy, face_vector, confidence, encrypted) "
    "VALUES (42, 7, '[1,2,3,4]', X'040506', 0.92, 1)"
)
conn.execute(
    "INSERT INTO ocr_text (file_id, extracted_text, language, engine_version, confidence, processed_at) "
    "VALUES (42, 'Boardwalk Cafe receipt', 'eng', 'offline-1', 0.88, 34.0)"
)
conn.execute("INSERT INTO tags (id, name, created_at) VALUES (1, 'summer', 35.0)")
conn.execute("INSERT INTO photo_tags (file_id, tag_id, created_at) VALUES (42, 1, 35.0)")
conn.execute(
    "INSERT INTO consent_records (feature, granted, policy_version, recorded_at, notes) "
    "VALUES ('face_recognition', 1, 'v1', 36.0, 'explicit opt-in')"
)

# Verify FTS5 queries across filename, camera, OCR, and tag + tag rename trigger
for query in ["beach", "Fujifilm", "Boardwalk", "summer"]:
    hits = conn.execute("SELECT rowid FROM photos_fts WHERE photos_fts MATCH ?", (query,)).fetchall()
    assert hits == [(42,)], f"expected FTS5 hit for {query}, got {hits}"

conn.execute("UPDATE tags SET name = 'coastal' WHERE id = 1")
assert conn.execute("SELECT rowid FROM photos_fts WHERE photos_fts MATCH 'coastal'").fetchall() == [(42,)]
assert conn.execute("SELECT rowid FROM photos_fts WHERE photos_fts MATCH 'summer'").fetchall() == []

# Verify ON DELETE CASCADE removes all child rows and FTS5 entry (while keeping people & tags)
conn.execute("DELETE FROM photos WHERE id = 42")
for table in ["exif", "embeddings", "faces", "thumbnails", "ocr_text", "photo_tags"]:
    count = conn.execute(f"SELECT COUNT(*) FROM {table}").fetchone()[0]
    assert count == 0, f"expected 0 rows in {table} after cascade delete, found {count}"
assert conn.execute("SELECT COUNT(*) FROM photos_fts").fetchone()[0] == 0
assert conn.execute("SELECT COUNT(*) FROM people").fetchone()[0] == 1
assert conn.execute("SELECT COUNT(*) FROM tags").fetchone()[0] == 1
assert conn.execute("PRAGMA foreign_key_check").fetchall() == []
print(f"REAL_SQLITE_OK version={sqlite3.sqlite_version}")
"#;

    let payload = format!(
        r#"{{"pragmas":{pragmas},"core_indexes":{core},"v2_indexes":{v2},"latest_version":{latest},"migrations":[{migs}]}}"#,
        pragmas = json_str(CONNECTION_PRAGMAS),
        core = json_str_slice(AUTHORITATIVE_CORE_INDEXES),
        v2 = json_str_slice(V2_EXTENSION_INDEXES),
        latest = LATEST_SCHEMA_VERSION,
        migs = MIGRATIONS
            .iter()
            .map(|m| format!(
                r#"{{"version":{},"name":{},"sql":{},"checksum":{}}}"#,
                m.version,
                json_str(m.name),
                json_str(m.sql),
                json_str(&m.checksum_sha256()),
            ))
            .collect::<Vec<_>>()
            .join(","),
    );

    let mut child = Command::new(python_exe())
        .arg("-c")
        .arg(script)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn python sqlite3 verifier");

    use std::io::Write;
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(payload.as_bytes())
        .expect("write JSON payload");
    let output = child.wait_with_output().expect("wait for sqlite3 verifier");
    assert!(
        output.status.success(),
        "real SQLite verification failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json_str_slice(items: &[&str]) -> String {
    let inner = items
        .iter()
        .map(|s| json_str(s))
        .collect::<Vec<_>>()
        .join(",");
    format!("[{inner}]")
}
