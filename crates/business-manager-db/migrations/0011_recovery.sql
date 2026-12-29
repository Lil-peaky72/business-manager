-- Milestone 12: recovery code, backup settings and what was backed up.
-- Forward-only. Do not edit after release; add a new numbered migration.
-- No frequency or number of copies is assumed (D-16): both stay off until set.

-- Backups are locked with secret_key. It is kept here, inside the encrypted
-- database, and in every backup sealed with the owner's recovery code.
CREATE TABLE recovery_key (
    id           TEXT NOT NULL,
    business_id  TEXT NOT NULL,
    secret_key   BLOB NOT NULL CHECK (length(secret_key) = 32),
    sealed       TEXT NOT NULL CHECK (json_valid(sealed)),
    created_by   TEXT NOT NULL,
    created_at   TEXT NOT NULL,
    -- Set when the owner typed the code back. Only then is it used.
    confirmed_at TEXT,
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id) REFERENCES business (id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE TRIGGER recovery_key_changes BEFORE UPDATE ON recovery_key
WHEN OLD.confirmed_at IS NOT NULL OR NEW.confirmed_at IS NULL OR NEW.id <> OLD.id
  OR NEW.business_id <> OLD.business_id OR NEW.secret_key <> OLD.secret_key OR NEW.sealed <> OLD.sealed
BEGIN SELECT RAISE(ABORT, 'a recovery key is only confirmed, once'); END;
CREATE TRIGGER recovery_key_no_delete BEFORE DELETE ON recovery_key
WHEN OLD.confirmed_at IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'confirmed recovery keys are retained'); END;

CREATE TABLE backup_setting (
    business_id TEXT PRIMARY KEY NOT NULL REFERENCES business (id) ON DELETE RESTRICT,
    folder      TEXT NOT NULL CHECK (length(folder) BETWEEN 1 AND 1000),
    every_days  INTEGER CHECK (every_days BETWEEN 1 AND 365),
    -- At least two, so a damaged newest copy never leaves none.
    keep_last   INTEGER CHECK (keep_last BETWEEN 2 AND 1000),
    updated_by  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    FOREIGN KEY (business_id, updated_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;

-- A row is written only after the finished file was opened again and checked.
CREATE TABLE backup_record (
    id              TEXT NOT NULL,
    business_id     TEXT NOT NULL,
    recovery_key_id TEXT NOT NULL,
    folder          TEXT NOT NULL,
    file_name       TEXT NOT NULL,
    size_bytes      INTEGER NOT NULL CHECK (size_bytes > 0),
    automatic       INTEGER NOT NULL CHECK (automatic IN (0, 1)),
    created_by      TEXT NOT NULL,
    created_at      TEXT NOT NULL,
    verified_at     TEXT NOT NULL,
    -- Set when the owner's keep_last rule removed the file.
    removed_at      TEXT,
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id, recovery_key_id) REFERENCES recovery_key (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE TRIGGER backup_record_changes BEFORE UPDATE ON backup_record
WHEN OLD.removed_at IS NOT NULL OR NEW.removed_at IS NULL OR NEW.id <> OLD.id OR NEW.file_name <> OLD.file_name
  OR NEW.folder <> OLD.folder OR NEW.created_at <> OLD.created_at OR NEW.verified_at <> OLD.verified_at
BEGIN SELECT RAISE(ABORT, 'a backup record only notes that its file was removed'); END;
CREATE TRIGGER backup_record_no_delete BEFORE DELETE ON backup_record
BEGIN SELECT RAISE(ABORT, 'backup records are retained'); END;
