-- Business Manager local foundation schema.
-- Applied by the Rust migration runner inside one IMMEDIATE transaction.
-- Keep this migration immutable after release; add a new numbered migration.

CREATE TABLE business (
    id              TEXT PRIMARY KEY NOT NULL,
    name            TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 160),
    currency        TEXT NOT NULL DEFAULT 'TZS' CHECK (length(currency) = 3),
    time_zone       TEXT NOT NULL DEFAULT 'Africa/Dar_es_Salaam',
    locale          TEXT NOT NULL DEFAULT 'en-TZ',
    status          TEXT NOT NULL DEFAULT 'provisioning'
                    CHECK (status IN ('provisioning', 'active', 'suspended', 'archived')),
    owner_user_id   TEXT,
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL,
    FOREIGN KEY (id, owner_user_id)
        REFERENCES app_user (business_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE TABLE app_user (
    id              TEXT NOT NULL,
    business_id     TEXT NOT NULL,
    login           TEXT NOT NULL CHECK (length(trim(login)) BETWEEN 1 AND 120),
    display_name    TEXT NOT NULL CHECK (length(trim(display_name)) BETWEEN 1 AND 160),
    password_hash   TEXT NOT NULL,
    status          TEXT NOT NULL DEFAULT 'active'
                    CHECK (status IN ('active', 'disabled', 'locked')),
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, login),
    FOREIGN KEY (business_id) REFERENCES business(id) ON DELETE RESTRICT
) STRICT;

CREATE TABLE branch (
    id              TEXT NOT NULL,
    business_id     TEXT NOT NULL,
    code            TEXT NOT NULL CHECK (length(trim(code)) BETWEEN 1 AND 40),
    name            TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 160),
    is_active       INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, code),
    FOREIGN KEY (business_id) REFERENCES business(id) ON DELETE RESTRICT
) STRICT;

CREATE TABLE role (
    id              TEXT NOT NULL,
    business_id     TEXT NOT NULL,
    name            TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 80),
    is_system        INTEGER NOT NULL DEFAULT 0 CHECK (is_system IN (0, 1)),
    created_at      TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, name),
    FOREIGN KEY (business_id) REFERENCES business(id) ON DELETE RESTRICT
) STRICT;

CREATE TABLE role_permission (
    business_id     TEXT NOT NULL,
    role_id         TEXT NOT NULL,
    permission_code TEXT NOT NULL CHECK (length(trim(permission_code)) BETWEEN 1 AND 120),
    PRIMARY KEY (business_id, role_id, permission_code),
    FOREIGN KEY (business_id, role_id)
        REFERENCES role (business_id, id) ON DELETE RESTRICT
) STRICT;

CREATE TABLE user_role (
    id              TEXT PRIMARY KEY NOT NULL,
    business_id     TEXT NOT NULL,
    user_id         TEXT NOT NULL,
    role_id         TEXT NOT NULL,
    scope_branch_id TEXT,
    created_at      TEXT NOT NULL,
    FOREIGN KEY (business_id, user_id)
        REFERENCES app_user (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, role_id)
        REFERENCES role (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, scope_branch_id)
        REFERENCES branch (business_id, id) ON DELETE RESTRICT
) STRICT;

CREATE UNIQUE INDEX idx_user_role_scope_all
    ON user_role (business_id, user_id, role_id)
    WHERE scope_branch_id IS NULL;

CREATE UNIQUE INDEX idx_user_role_scope_branch
    ON user_role (business_id, user_id, role_id, scope_branch_id)
    WHERE scope_branch_id IS NOT NULL;

CREATE TABLE device (
    id              TEXT NOT NULL,
    business_id     TEXT NOT NULL,
    branch_id       TEXT NOT NULL,
    kind            TEXT NOT NULL CHECK (kind IN ('hub', 'terminal')),
    public_key      BLOB,
    key_id          TEXT,
    number_prefix   TEXT NOT NULL CHECK (length(trim(number_prefix)) BETWEEN 1 AND 24),
    epoch           INTEGER NOT NULL DEFAULT 1 CHECK (epoch > 0),
    status          TEXT NOT NULL DEFAULT 'active'
                    CHECK (status IN ('active', 'revoked', 'retired')),
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, number_prefix),
    FOREIGN KEY (business_id, branch_id)
        REFERENCES branch (business_id, id) ON DELETE RESTRICT
) STRICT;

CREATE TABLE app_meta (
    key             TEXT PRIMARY KEY NOT NULL,
    value           TEXT NOT NULL,
    updated_at      TEXT NOT NULL
) STRICT;

CREATE TABLE audit_log (
    id              TEXT NOT NULL,
    business_id     TEXT NOT NULL,
    branch_id       TEXT,
    device_id       TEXT NOT NULL,
    actor_user_id   TEXT,
    action          TEXT NOT NULL,
    entity_type     TEXT NOT NULL,
    entity_id       TEXT,
    occurred_at     TEXT NOT NULL,
    reason          TEXT,
    before_json     TEXT CHECK (before_json IS NULL OR json_valid(before_json)),
    after_json      TEXT CHECK (after_json IS NULL OR json_valid(after_json)),
    prev_hash       BLOB CHECK (prev_hash IS NULL OR length(prev_hash) = 32),
    hash            BLOB NOT NULL CHECK (length(hash) = 32),
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id) REFERENCES business(id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, branch_id)
        REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id)
        REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, actor_user_id)
        REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;

CREATE TABLE outbox (
    event_id        TEXT PRIMARY KEY NOT NULL,
    business_id     TEXT NOT NULL,
    stream_id       TEXT NOT NULL,
    epoch           INTEGER NOT NULL CHECK (epoch > 0),
    seq             INTEGER NOT NULL CHECK (seq > 0),
    event_type      TEXT NOT NULL,
    schema_version  INTEGER NOT NULL CHECK (schema_version > 0),
    payload_json    TEXT NOT NULL CHECK (json_valid(payload_json)),
    payload_hash    BLOB NOT NULL CHECK (length(payload_hash) = 32),
    signature       BLOB,
    state           TEXT NOT NULL DEFAULT 'pending'
                    CHECK (state IN ('pending', 'sending', 'synced', 'failed', 'quarantined')),
    attempts        INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    next_attempt_at TEXT,
    last_error      TEXT,
    created_at      TEXT NOT NULL,
    UNIQUE (business_id, stream_id, epoch, seq),
    FOREIGN KEY (business_id) REFERENCES business(id) ON DELETE RESTRICT
) STRICT;

CREATE TABLE inbox (
    event_id        TEXT PRIMARY KEY NOT NULL,
    business_id     TEXT NOT NULL,
    origin_stream   TEXT NOT NULL,
    epoch           INTEGER NOT NULL CHECK (epoch > 0),
    seq             INTEGER NOT NULL CHECK (seq > 0),
    payload_hash    BLOB NOT NULL CHECK (length(payload_hash) = 32),
    applied_at      TEXT NOT NULL,
    FOREIGN KEY (business_id) REFERENCES business(id) ON DELETE RESTRICT
) STRICT;

CREATE TABLE command_receipt (
    command_id      TEXT PRIMARY KEY NOT NULL,
    business_id     TEXT NOT NULL,
    device_id       TEXT NOT NULL,
    user_id         TEXT NOT NULL,
    request_hash    BLOB NOT NULL CHECK (length(request_hash) = 32),
    result_json     TEXT NOT NULL CHECK (json_valid(result_json)),
    created_at      TEXT NOT NULL,
    FOREIGN KEY (business_id) REFERENCES business(id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id)
        REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, user_id)
        REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;

CREATE TABLE sync_cursor (
    business_id     TEXT NOT NULL,
    stream_id       TEXT NOT NULL,
    last_position   INTEGER NOT NULL DEFAULT 0 CHECK (last_position >= 0),
    updated_at      TEXT NOT NULL,
    PRIMARY KEY (business_id, stream_id),
    FOREIGN KEY (business_id) REFERENCES business(id) ON DELETE RESTRICT
) STRICT;

CREATE TABLE sync_exception (
    event_id            TEXT PRIMARY KEY NOT NULL,
    business_id         TEXT NOT NULL,
    kind                TEXT NOT NULL,
    detail              TEXT NOT NULL,
    state               TEXT NOT NULL DEFAULT 'open'
                        CHECK (state IN ('open', 'investigating', 'resolved')),
    resolved_by         TEXT,
    resolution_event_id TEXT,
    created_at          TEXT NOT NULL,
    resolved_at         TEXT,
    FOREIGN KEY (business_id) REFERENCES business(id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, resolved_by)
        REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;

CREATE INDEX idx_branch_active
    ON branch (business_id, is_active, name);
CREATE INDEX idx_user_status
    ON app_user (business_id, status, login);
CREATE INDEX idx_device_branch_status
    ON device (business_id, branch_id, status);
CREATE INDEX idx_audit_entity
    ON audit_log (business_id, entity_type, entity_id, occurred_at);
CREATE INDEX idx_audit_actor
    ON audit_log (business_id, actor_user_id, occurred_at);
CREATE INDEX idx_outbox_pending
    ON outbox (business_id, state, next_attempt_at)
    WHERE state IN ('pending', 'failed');
CREATE UNIQUE INDEX idx_inbox_stream
    ON inbox (business_id, origin_stream, epoch, seq);
CREATE INDEX idx_sync_exception_state
    ON sync_exception (business_id, state, created_at);

CREATE TRIGGER audit_log_no_update
BEFORE UPDATE ON audit_log
BEGIN
    SELECT RAISE(ABORT, 'audit_log is append-only');
END;

CREATE TRIGGER audit_log_no_delete
BEFORE DELETE ON audit_log
BEGIN
    SELECT RAISE(ABORT, 'audit_log is append-only');
END;

CREATE TRIGGER inbox_no_update
BEFORE UPDATE ON inbox
BEGIN
    SELECT RAISE(ABORT, 'inbox is immutable');
END;

CREATE TRIGGER inbox_no_delete
BEFORE DELETE ON inbox
BEGIN
    SELECT RAISE(ABORT, 'inbox is immutable');
END;

CREATE TRIGGER command_receipt_no_update
BEFORE UPDATE ON command_receipt
BEGIN
    SELECT RAISE(ABORT, 'command_receipt is immutable');
END;

CREATE TRIGGER command_receipt_no_delete
BEFORE DELETE ON command_receipt
BEGIN
    SELECT RAISE(ABORT, 'command_receipt is immutable');
END;

CREATE TRIGGER business_must_have_active_owner
BEFORE UPDATE OF status ON business
WHEN NEW.status = 'active'
BEGIN
    SELECT CASE
        WHEN NEW.owner_user_id IS NULL OR NOT EXISTS (
            SELECT 1 FROM app_user
            WHERE business_id = NEW.id
              AND id = NEW.owner_user_id
              AND status = 'active'
        )
        THEN RAISE(ABORT, 'active business requires an active owner')
    END;
END;

CREATE TRIGGER business_active_owner_on_insert
BEFORE INSERT ON business
WHEN NEW.status = 'active'
BEGIN
    SELECT RAISE(ABORT, 'business must be provisioned before activation');
END;

CREATE TRIGGER owner_must_remain_active
BEFORE UPDATE OF status ON app_user
WHEN NEW.status <> 'active'
BEGIN
    SELECT CASE
        WHEN EXISTS (
            SELECT 1 FROM business
            WHERE id = OLD.business_id
              AND owner_user_id = OLD.id
              AND status = 'active'
        )
        THEN RAISE(ABORT, 'transfer business ownership before disabling the owner')
    END;
END;

CREATE TRIGGER business_owner_must_be_active
BEFORE UPDATE OF owner_user_id ON business
WHEN NEW.status = 'active'
BEGIN
    SELECT CASE
        WHEN NEW.owner_user_id IS NULL OR NOT EXISTS (
            SELECT 1 FROM app_user
            WHERE business_id = NEW.id
              AND id = NEW.owner_user_id
              AND status = 'active'
        )
        THEN RAISE(ABORT, 'active business requires an active owner')
    END;
END;

CREATE TRIGGER outbox_immutable_event
BEFORE UPDATE OF event_id, business_id, stream_id, epoch, seq, event_type,
                 schema_version, payload_json, payload_hash, signature, created_at
ON outbox
BEGIN
    SELECT RAISE(ABORT, 'outbox event payload and identity are immutable');
END;

CREATE TRIGGER app_user_no_delete
BEFORE DELETE ON app_user
BEGIN
    SELECT RAISE(ABORT, 'app_user cannot be deleted; disable the user instead');
END;

CREATE TRIGGER app_user_immutable_id
BEFORE UPDATE OF id, business_id ON app_user
BEGIN
    SELECT RAISE(ABORT, 'app_user identity cannot be changed');
END;
