-- Milestone 4 A1: business and owner identity.
-- Forward-only. Do not edit after release; add a new numbered migration.

-- The first owner is bootstrapped once per database file: a second row cannot
-- exist, and the row cannot be changed or removed.
CREATE TABLE owner_bootstrap (
    id              INTEGER PRIMARY KEY CHECK (id = 1),
    business_id     TEXT NOT NULL,
    user_id         TEXT NOT NULL,
    FOREIGN KEY (business_id, user_id)
        REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;

INSERT INTO owner_bootstrap (id, business_id, user_id)
    SELECT 1, id, owner_user_id FROM business
    WHERE owner_user_id IS NOT NULL LIMIT 1;

CREATE TRIGGER owner_bootstrap_no_update
BEFORE UPDATE ON owner_bootstrap
BEGIN
    SELECT RAISE(ABORT, 'owner_bootstrap is immutable');
END;

CREATE TRIGGER owner_bootstrap_no_delete
BEFORE DELETE ON owner_bootstrap
BEGIN
    SELECT RAISE(ABORT, 'owner_bootstrap is immutable');
END;

CREATE UNIQUE INDEX idx_app_user_login_nocase
    ON app_user (business_id, lower(login));

-- Authentication state, kept apart from the account record.
CREATE TABLE user_auth (
    business_id     TEXT NOT NULL,
    user_id         TEXT NOT NULL,
    -- A session is valid only while this equals the value it was created with.
    auth_epoch      INTEGER NOT NULL DEFAULT 1 CHECK (auth_epoch > 0),
    failed_attempts INTEGER NOT NULL DEFAULT 0 CHECK (failed_attempts >= 0),
    locked_until    INTEGER NOT NULL DEFAULT 0 CHECK (locked_until >= 0),
    PRIMARY KEY (business_id, user_id),
    FOREIGN KEY (business_id, user_id)
        REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;

INSERT INTO user_auth (business_id, user_id)
    SELECT business_id, id FROM app_user;

CREATE TRIGGER app_user_auth_row
AFTER INSERT ON app_user
BEGIN
    INSERT INTO user_auth (business_id, user_id) VALUES (NEW.business_id, NEW.id);
END;

-- Any status or password change ends that user's sessions, whoever makes it.
-- Re-enabling an account therefore never revives an old session.
CREATE TRIGGER app_user_revokes_sessions
AFTER UPDATE OF status, password_hash ON app_user
WHEN NEW.status IS NOT OLD.status OR NEW.password_hash IS NOT OLD.password_hash
BEGIN
    UPDATE user_auth SET auth_epoch = auth_epoch + 1
    WHERE business_id = NEW.business_id AND user_id = NEW.id;
END;
