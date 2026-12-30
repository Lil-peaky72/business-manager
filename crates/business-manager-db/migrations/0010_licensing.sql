-- Milestone 11: licence files imported by the owner.
-- Forward-only. Do not edit after release; add a new numbered migration.
-- The signed text is kept as received and checked again every time it is read.
-- No licence state removes data or stops reading, export, backup or restore.
CREATE TABLE licence_file (
    id          TEXT NOT NULL,
    business_id TEXT NOT NULL,
    licence_id  TEXT NOT NULL,
    -- Rises with every renewal, suspension or revocation of the same licence.
    serial      INTEGER NOT NULL CHECK (serial > 0),
    content     TEXT NOT NULL CHECK (length(content) BETWEEN 1 AND 20000),
    imported_by TEXT NOT NULL,
    imported_at TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, licence_id, serial),
    FOREIGN KEY (business_id) REFERENCES business (id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, imported_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE TRIGGER licence_file_no_update BEFORE UPDATE ON licence_file
BEGIN SELECT RAISE(ABORT, 'imported licences are immutable'); END;
CREATE TRIGGER licence_file_no_delete BEFORE DELETE ON licence_file
BEGIN SELECT RAISE(ABORT, 'imported licences are retained'); END;
