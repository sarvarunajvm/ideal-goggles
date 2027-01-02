-- Migration 0002: Normalized Tags, Offline OCR, Biometric Consent & FTS5 Search
--
-- Transaction ownership belongs to the migration runner (do not embed BEGIN/COMMIT).
-- Addresses legacy gaps:
--   - D-06: normalized tags + photo_tags join table (replaces missing photos.tags column)
--   - F-04: offline ocr_text storage table
--   - D-07: explicit consent_records audit log for opt-in biometric features
--   - F-03: FTS5 virtual table + sync triggers spanning filename, folder, EXIF, OCR, and tags

CREATE TABLE IF NOT EXISTS tags (
  id INTEGER PRIMARY KEY,
  name TEXT UNIQUE NOT NULL CHECK (length(trim(name)) > 0),
  created_at REAL NOT NULL CHECK (typeof(created_at) IN ('real', 'integer'))
);

CREATE TABLE IF NOT EXISTS photo_tags (
  file_id INTEGER NOT NULL,
  tag_id INTEGER NOT NULL,
  created_at REAL NOT NULL CHECK (typeof(created_at) IN ('real', 'integer')),
  PRIMARY KEY (file_id, tag_id),
  FOREIGN KEY (file_id) REFERENCES photos(id) ON DELETE CASCADE,
  FOREIGN KEY (tag_id) REFERENCES tags(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_photo_tags_tag_id ON photo_tags(tag_id);

CREATE TABLE IF NOT EXISTS ocr_text (
  file_id INTEGER PRIMARY KEY,
  extracted_text TEXT NOT NULL,
  language TEXT NOT NULL CHECK (length(trim(language)) > 0),
  engine_version TEXT NOT NULL,
  confidence REAL CHECK (confidence IS NULL OR (confidence >= 0.0 AND confidence <= 1.0)),
  processed_at REAL NOT NULL CHECK (typeof(processed_at) IN ('real', 'integer')),
  FOREIGN KEY (file_id) REFERENCES photos(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_ocr_text_language ON ocr_text(language);

CREATE TABLE IF NOT EXISTS consent_records (
  id INTEGER PRIMARY KEY,
  feature TEXT NOT NULL CHECK (feature IN ('face_recognition')),
  granted INTEGER NOT NULL CHECK (granted IN (0, 1)),
  policy_version TEXT NOT NULL CHECK (length(trim(policy_version)) > 0),
  recorded_at REAL NOT NULL CHECK (typeof(recorded_at) IN ('real', 'integer')),
  notes TEXT
);

CREATE INDEX IF NOT EXISTS idx_consent_records_feature_time
  ON consent_records(feature, recorded_at DESC);

-- Standalone rowid-keyed FTS5 index (rowid === photos.id)
CREATE VIRTUAL TABLE IF NOT EXISTS photos_fts USING fts5(
  filename,
  folder,
  camera_make,
  camera_model,
  lens,
  ocr_text,
  tags_text,
  tokenize = 'unicode61 remove_diacritics 2'
);

-- Keep photos_fts synchronized with photos
CREATE TRIGGER IF NOT EXISTS trg_photos_fts_insert
AFTER INSERT ON photos
BEGIN
  INSERT OR REPLACE INTO photos_fts(
    rowid, filename, folder, camera_make, camera_model, lens, ocr_text, tags_text
  )
  VALUES (NEW.id, NEW.filename, NEW.folder, '', '', '', '', '');
END;

CREATE TRIGGER IF NOT EXISTS trg_photos_fts_update
AFTER UPDATE OF filename, folder ON photos
BEGIN
  UPDATE photos_fts
     SET filename = NEW.filename,
         folder = NEW.folder
   WHERE rowid = NEW.id;
END;

CREATE TRIGGER IF NOT EXISTS trg_photos_fts_delete
AFTER DELETE ON photos
BEGIN
  DELETE FROM photos_fts WHERE rowid = OLD.id;
END;

-- Keep photos_fts synchronized with exif
CREATE TRIGGER IF NOT EXISTS trg_exif_fts_insert
AFTER INSERT ON exif
BEGIN
  UPDATE photos_fts
     SET camera_make = COALESCE(NEW.camera_make, ''),
         camera_model = COALESCE(NEW.camera_model, ''),
         lens = COALESCE(NEW.lens, '')
   WHERE rowid = NEW.file_id;
END;

CREATE TRIGGER IF NOT EXISTS trg_exif_fts_update
AFTER UPDATE OF camera_make, camera_model, lens ON exif
BEGIN
  UPDATE photos_fts
     SET camera_make = COALESCE(NEW.camera_make, ''),
         camera_model = COALESCE(NEW.camera_model, ''),
         lens = COALESCE(NEW.lens, '')
   WHERE rowid = NEW.file_id;
END;

CREATE TRIGGER IF NOT EXISTS trg_exif_fts_delete
AFTER DELETE ON exif
BEGIN
  UPDATE photos_fts
     SET camera_make = '',
         camera_model = '',
         lens = ''
   WHERE rowid = OLD.file_id;
END;

-- Keep photos_fts synchronized with ocr_text
CREATE TRIGGER IF NOT EXISTS trg_ocr_fts_insert
AFTER INSERT ON ocr_text
BEGIN
  UPDATE photos_fts
     SET ocr_text = NEW.extracted_text
   WHERE rowid = NEW.file_id;
END;

CREATE TRIGGER IF NOT EXISTS trg_ocr_fts_update
AFTER UPDATE OF extracted_text ON ocr_text
BEGIN
  UPDATE photos_fts
     SET ocr_text = NEW.extracted_text
   WHERE rowid = NEW.file_id;
END;

CREATE TRIGGER IF NOT EXISTS trg_ocr_fts_delete
AFTER DELETE ON ocr_text
BEGIN
  UPDATE photos_fts
     SET ocr_text = ''
   WHERE rowid = OLD.file_id;
END;

-- Keep photos_fts synchronized with normalized photo_tags and tag renames
CREATE TRIGGER IF NOT EXISTS trg_photo_tags_fts_insert
AFTER INSERT ON photo_tags
BEGIN
  UPDATE photos_fts
     SET tags_text = COALESCE((
       SELECT group_concat(t.name, ' ')
         FROM photo_tags pt
         JOIN tags t ON t.id = pt.tag_id
        WHERE pt.file_id = NEW.file_id
     ), '')
   WHERE rowid = NEW.file_id;
END;

CREATE TRIGGER IF NOT EXISTS trg_photo_tags_fts_delete
AFTER DELETE ON photo_tags
BEGIN
  UPDATE photos_fts
     SET tags_text = COALESCE((
       SELECT group_concat(t.name, ' ')
         FROM photo_tags pt
         JOIN tags t ON t.id = pt.tag_id
        WHERE pt.file_id = OLD.file_id
     ), '')
   WHERE rowid = OLD.file_id;
END;

CREATE TRIGGER IF NOT EXISTS trg_tags_fts_rename
AFTER UPDATE OF name ON tags
BEGIN
  UPDATE photos_fts
     SET tags_text = COALESCE((
       SELECT group_concat(t.name, ' ')
         FROM photo_tags pt
         JOIN tags t ON t.id = pt.tag_id
        WHERE pt.file_id = photos_fts.rowid
     ), '')
   WHERE rowid IN (
     SELECT file_id FROM photo_tags WHERE tag_id = NEW.id
   );
END;

UPDATE settings
   SET value = '2',
       updated_at = CAST(strftime('%s', 'now') AS REAL)
 WHERE key = 'schema_version';
