-- Migration 0001: Authoritative Core Ideal Goggles Schema
--
-- Transaction ownership belongs to the migration runner (do not embed BEGIN/COMMIT).
-- Reconciles legacy backend/src/db/migrations/001_initial_schema.sql (19 indexes) and
-- backend/alembic/... (8 indexes), fixing:
--   - D-04: numeric CHECK constraints on REAL timestamp columns (rejects ISO TEXT)
--   - D-05: explicit vector_dim and blob_format columns on embeddings
--   - D-07: explicit encrypted flag on people and faces
--   - D-09: size_preset column on thumbnails
--   - D-19: ON DELETE CASCADE foreign keys on exif and thumbnails + all 19 indexes

CREATE TABLE IF NOT EXISTS schema_migrations (
  version INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  checksum_sha256 TEXT NOT NULL,
  applied_at REAL NOT NULL CHECK (typeof(applied_at) IN ('real', 'integer'))
);

-- Core photo metadata
-- Note: `sha1` column name is preserved for legacy schema compatibility; it stores
-- a 64-character lowercase SHA-256 hex digest.
CREATE TABLE IF NOT EXISTS photos (
  id INTEGER PRIMARY KEY,
  path TEXT UNIQUE NOT NULL CHECK (length(trim(path)) > 0),
  folder TEXT NOT NULL,
  filename TEXT NOT NULL,
  ext TEXT NOT NULL,
  size INTEGER NOT NULL CHECK (size >= 0),
  created_ts REAL NOT NULL CHECK (typeof(created_ts) IN ('real', 'integer')),
  modified_ts REAL NOT NULL CHECK (typeof(modified_ts) IN ('real', 'integer')),
  sha1 TEXT NOT NULL,
  phash TEXT,
  indexed_at REAL CHECK (indexed_at IS NULL OR typeof(indexed_at) IN ('real', 'integer')),
  index_version INTEGER NOT NULL DEFAULT 1 CHECK (index_version >= 1)
);

-- EXIF metadata (adds missing FK to photos(id) ON DELETE CASCADE)
CREATE TABLE IF NOT EXISTS exif (
  file_id INTEGER PRIMARY KEY,
  shot_dt TEXT,
  camera_make TEXT,
  camera_model TEXT,
  lens TEXT,
  iso INTEGER CHECK (iso IS NULL OR iso > 0),
  aperture REAL CHECK (aperture IS NULL OR aperture > 0.0),
  shutter_speed TEXT,
  focal_length REAL CHECK (focal_length IS NULL OR focal_length > 0.0),
  gps_lat REAL CHECK (gps_lat IS NULL OR (gps_lat >= -90.0 AND gps_lat <= 90.0)),
  gps_lon REAL CHECK (gps_lon IS NULL OR (gps_lon >= -180.0 AND gps_lon <= 180.0)),
  orientation INTEGER CHECK (orientation IS NULL OR (orientation >= 1 AND orientation <= 8)),
  FOREIGN KEY (file_id) REFERENCES photos(id) ON DELETE CASCADE
);

-- Semantic / visual vector embeddings
CREATE TABLE IF NOT EXISTS embeddings (
  file_id INTEGER PRIMARY KEY,
  clip_vector BLOB NOT NULL,
  embedding_model TEXT NOT NULL,
  vector_dim INTEGER NOT NULL DEFAULT 512 CHECK (vector_dim > 0),
  blob_format TEXT NOT NULL DEFAULT 'f32_le_v1' CHECK (blob_format IN ('f32_le_v1', 'legacy_raw_f32')),
  processed_at REAL NOT NULL CHECK (typeof(processed_at) IN ('real', 'integer')),
  FOREIGN KEY (file_id) REFERENCES photos(id) ON DELETE CASCADE
);

-- Enrolled people (encrypted = 1 for AEAD envelopes; 0 only for quarantined legacy rows)
CREATE TABLE IF NOT EXISTS people (
  id INTEGER PRIMARY KEY,
  name TEXT UNIQUE NOT NULL CHECK (length(trim(name)) > 0),
  face_vector BLOB NOT NULL,
  sample_count INTEGER NOT NULL CHECK (sample_count >= 0),
  encrypted INTEGER NOT NULL DEFAULT 1 CHECK (encrypted IN (0, 1)),
  created_at REAL NOT NULL CHECK (typeof(created_at) IN ('real', 'integer')),
  updated_at REAL NOT NULL CHECK (typeof(updated_at) IN ('real', 'integer')),
  active INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0, 1))
);

-- Detected faces
CREATE TABLE IF NOT EXISTS faces (
  id INTEGER PRIMARY KEY,
  file_id INTEGER NOT NULL,
  person_id INTEGER,
  box_xyxy TEXT NOT NULL,
  face_vector BLOB NOT NULL,
  confidence REAL NOT NULL CHECK (confidence >= 0.0 AND confidence <= 1.0),
  verified INTEGER NOT NULL DEFAULT 0 CHECK (verified IN (0, 1)),
  encrypted INTEGER NOT NULL DEFAULT 1 CHECK (encrypted IN (0, 1)),
  FOREIGN KEY (file_id) REFERENCES photos(id) ON DELETE CASCADE,
  FOREIGN KEY (person_id) REFERENCES people(id) ON DELETE SET NULL
);

-- Thumbnail cache (adds missing FK to photos(id) ON DELETE CASCADE and size_preset)
CREATE TABLE IF NOT EXISTS thumbnails (
  file_id INTEGER PRIMARY KEY,
  thumb_path TEXT NOT NULL,
  width INTEGER NOT NULL CHECK (width > 0),
  height INTEGER NOT NULL CHECK (height > 0),
  format TEXT NOT NULL,
  size_preset TEXT NOT NULL DEFAULT 'medium' CHECK (size_preset IN ('small', 'medium', 'large')),
  generated_at REAL NOT NULL CHECK (typeof(generated_at) IN ('real', 'integer')),
  FOREIGN KEY (file_id) REFERENCES photos(id) ON DELETE CASCADE
);

-- Key/value settings table (numeric epoch REAL timestamps; never datetime('now') TEXT)
CREATE TABLE IF NOT EXISTS settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL,
  updated_at REAL NOT NULL CHECK (typeof(updated_at) IN ('real', 'integer'))
);

-- Removable / external drive alias mappings
CREATE TABLE IF NOT EXISTS drive_aliases (
  device_id TEXT PRIMARY KEY,
  alias TEXT UNIQUE NOT NULL,
  mount_point TEXT,
  last_seen REAL NOT NULL CHECK (typeof(last_seen) IN ('real', 'integer'))
);

-- All 19 authoritative indexes (8 core + 11 missing in legacy Alembic)
CREATE INDEX IF NOT EXISTS idx_photos_sha1 ON photos(sha1);
CREATE INDEX IF NOT EXISTS idx_photos_folder ON photos(folder);
CREATE INDEX IF NOT EXISTS idx_photos_ext ON photos(ext);
CREATE INDEX IF NOT EXISTS idx_photos_indexed_at ON photos(indexed_at);
CREATE INDEX IF NOT EXISTS idx_exif_shot_dt ON exif(shot_dt);
CREATE INDEX IF NOT EXISTS idx_faces_person_id ON faces(person_id);
CREATE INDEX IF NOT EXISTS idx_faces_confidence ON faces(confidence);
CREATE INDEX IF NOT EXISTS idx_thumbnails_format ON thumbnails(format);

CREATE INDEX IF NOT EXISTS idx_photos_filename ON photos(filename);
CREATE INDEX IF NOT EXISTS idx_photos_modified_ts ON photos(modified_ts);
CREATE INDEX IF NOT EXISTS idx_photos_created_ts ON photos(created_ts);
CREATE INDEX IF NOT EXISTS idx_photos_folder_indexed ON photos(folder, indexed_at);
CREATE INDEX IF NOT EXISTS idx_faces_file_id ON faces(file_id);
CREATE INDEX IF NOT EXISTS idx_exif_camera_make ON exif(camera_make);
CREATE INDEX IF NOT EXISTS idx_exif_camera_model ON exif(camera_model);
CREATE INDEX IF NOT EXISTS idx_exif_gps ON exif(gps_lat, gps_lon);
CREATE INDEX IF NOT EXISTS idx_embeddings_model ON embeddings(embedding_model);
CREATE INDEX IF NOT EXISTS idx_people_active ON people(active);
CREATE INDEX IF NOT EXISTS idx_people_name ON people(name);

-- Seed version keys with numeric epoch REAL (compatible with all SQLite 3.x releases)
INSERT OR IGNORE INTO settings (key, value, updated_at)
  VALUES ('schema_version', '1', CAST(strftime('%s', 'now') AS REAL));
INSERT OR IGNORE INTO settings (key, value, updated_at)
  VALUES ('index_version', '1', CAST(strftime('%s', 'now') AS REAL));
