-- Milestone 10: connection of this computer to the central service.
-- Forward-only. Do not edit after release; add a new numbered migration.
-- The outbox, inbox, cursor and exception tables exist since migration 0001.
-- Until a row exists here nothing is queued and nothing uses the network.

INSERT INTO permission_catalog (code, label, description, sensitive) VALUES
 ('device.view', 'View computers and sync', 'View connected computers and what is waiting to be sent.', 0),
 ('sync.resolve', 'Resolve sync conflicts', 'Choose which version of a record is kept.', 1);

INSERT INTO default_role_permission (role_name, permission_code) VALUES
 ('Store Manager', 'device.view');
INSERT OR IGNORE INTO role_permission (business_id, role_id, permission_code)
    SELECT r.business_id, r.id, 'device.view' FROM role r WHERE r.is_system = 0 AND r.name = 'Store Manager';

CREATE TABLE sync_connection (
    id              INTEGER PRIMARY KEY CHECK (id = 1),
    business_id     TEXT NOT NULL,
    -- This computer. Its id is also the name of its event stream.
    device_id       TEXT NOT NULL,
    epoch           INTEGER NOT NULL CHECK (epoch > 0),
    server_url      TEXT NOT NULL CHECK (length(server_url) BETWEEN 8 AND 300),
    -- Pinned when connecting; everything received must be signed by it.
    server_key      BLOB NOT NULL CHECK (length(server_key) = 32),
    -- While recovering, nothing new may be recorded.
    status          TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'recovering', 'revoked')),
    enrolled_at     TEXT NOT NULL,
    last_success_at TEXT,
    last_error      TEXT,
    FOREIGN KEY (business_id, device_id) REFERENCES device (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE TRIGGER sync_connection_no_delete BEFORE DELETE ON sync_connection
BEGIN SELECT RAISE(ABORT, 'a connection is changed, not removed'); END;
-- An event is never dropped because sending it failed.
CREATE TRIGGER outbox_no_delete BEFORE DELETE ON outbox
BEGIN SELECT RAISE(ABORT, 'queued events are retained'); END;
CREATE TRIGGER outbox_synced_is_final BEFORE UPDATE OF state ON outbox
WHEN OLD.state = 'synced' AND NEW.state <> 'synced'
BEGIN SELECT RAISE(ABORT, 'a delivered event stays delivered'); END;

-- Once connected, a new branch gets its accounts from its own computer.
DROP TRIGGER branch_default_accounts;
CREATE TRIGGER branch_default_accounts AFTER INSERT ON branch
WHEN NOT EXISTS (SELECT 1 FROM sync_connection)
BEGIN
    INSERT INTO money_account (id, business_id, branch_id, name, kind, is_default, created_at, updated_at)
    VALUES (lower(hex(randomblob(16))), NEW.business_id, NEW.id, 'Cash', 'cash', 1, NEW.created_at, NEW.created_at),
           (lower(hex(randomblob(16))), NEW.business_id, NEW.id, 'Bank', 'bank', 1, NEW.created_at, NEW.created_at),
           (lower(hex(randomblob(16))), NEW.business_id, NEW.id, 'Mobile money', 'mobile_money', 1, NEW.created_at, NEW.created_at);
END;
