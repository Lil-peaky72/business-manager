-- The notice board: what the owner tells the whole business, one branch or one
-- employee, and what the manager of a branch tells that branch.
-- Forward-only. Do not edit after release; add a new numbered migration.

INSERT INTO permission_catalog (code, label, description, sensitive) VALUES
 ('notice.post', 'Post notices', 'Write on the notice board for the business, a branch or an employee.', 0);

CREATE TABLE notice (
    id          TEXT NOT NULL,
    business_id TEXT NOT NULL,
    -- At most one of these. Without either it is for the whole business.
    branch_id   TEXT,
    employee_id TEXT,
    body        TEXT NOT NULL CHECK (length(trim(body)) BETWEEN 1 AND 600),
    -- The last day it is shown.
    shown_until TEXT CHECK (shown_until IS NULL OR shown_until GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    posted_by   TEXT NOT NULL,
    created_at  TEXT NOT NULL,
    removed_at  TEXT,
    removed_by  TEXT,
    version     INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
    PRIMARY KEY (business_id, id),
    CHECK (branch_id IS NULL OR employee_id IS NULL),
    CHECK ((removed_at IS NULL) = (removed_by IS NULL)),
    FOREIGN KEY (business_id) REFERENCES business (id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, employee_id) REFERENCES employee (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, posted_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, removed_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;

CREATE INDEX idx_notice_shown ON notice (business_id, created_at) WHERE removed_at IS NULL;

-- People may have acted on it, so what it said stays as it was.
CREATE TRIGGER notice_text_stays BEFORE UPDATE OF branch_id, employee_id, body, posted_by, created_at ON notice
BEGIN SELECT RAISE(ABORT, 'a notice is taken down, not rewritten'); END;
CREATE TRIGGER notice_no_delete BEFORE DELETE ON notice
BEGIN SELECT RAISE(ABORT, 'a notice is taken down, not deleted'); END;
