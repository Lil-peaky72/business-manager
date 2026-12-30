-- Milestone 8: money accounts, the cash ledger, expenses, transfers, shifts and counts.
-- Forward-only. Do not edit after release; add a new numbered migration.
-- `cash_entry` is the authority for where money is. Every customer and supplier
-- payment posts to it in its own transaction. This is a record of cash movements,
-- not a double-entry general ledger.

INSERT INTO permission_catalog (code, label, description, sensitive) VALUES
 ('cash.view', 'View cash and accounts', 'View money accounts, balances and movements.', 1),
 ('cash.account.manage', 'Manage money accounts', 'Add, edit and deactivate cash, bank and mobile money accounts.', 1),
 ('cash.opening', 'Record opening balances', 'Record what an account held when it was first used here.', 1),
 ('cash.transfer', 'Move money between accounts', 'Record money moved between accounts of a branch.', 1),
 ('cash.owner', 'Record owner money', 'Record money the owner put in or took out.', 1),
 ('cash.open', 'Open a cash shift', 'Start a shift on a cash account.', 0),
 ('cash.close', 'Close a cash shift', 'Count the cash and close a shift.', 0),
 ('cash.reconcile', 'Reconcile accounts', 'Compare an account with a count or a statement.', 0),
 ('cash.adjust.approve', 'Approve cash differences', 'Accept or reject a difference found by others.', 1),
 ('cash.reverse', 'Reverse money records', 'Reverse an expense, transfer or other money record.', 1),
 ('expense.view', 'View expenses', 'View expenses and their categories.', 0),
 ('expense.create', 'Record expenses', 'Request an expense for approval.', 0),
 ('expense.approve', 'Approve expenses', 'Approve or reject expenses and manage their categories.', 1),
 ('report.export', 'Export reports', 'Save a report as a file that anyone can read.', 1);

INSERT INTO default_role_permission (role_name, permission_code) VALUES
 ('Store Manager', 'cash.view'), ('Store Manager', 'cash.transfer'),
 ('Store Manager', 'cash.open'), ('Store Manager', 'cash.close'),
 ('Store Manager', 'cash.reconcile'), ('Store Manager', 'expense.view'),
 ('Store Manager', 'expense.create'),
 ('Cashier', 'cash.open'), ('Cashier', 'cash.close'), ('Cashier', 'expense.create');

INSERT OR IGNORE INTO role_permission (business_id, role_id, permission_code)
    SELECT r.business_id, r.id, d.permission_code
    FROM role r JOIN default_role_permission d ON d.role_name = r.name
    WHERE r.is_system = 0 AND (d.permission_code LIKE 'cash.%' OR d.permission_code LIKE 'expense.%');

CREATE TABLE money_account (
    id          TEXT NOT NULL,
    business_id TEXT NOT NULL,
    branch_id   TEXT NOT NULL,
    name        TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 80),
    kind        TEXT NOT NULL CHECK (kind IN ('cash', 'bank', 'mobile_money')),
    -- Used when a payment by this method names no account.
    is_default  INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0, 1)),
    is_active   INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    version     INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    CHECK (is_default = 0 OR is_active = 1),
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX idx_money_account_name ON money_account (business_id, branch_id, lower(name));
CREATE UNIQUE INDEX idx_money_account_default ON money_account (business_id, branch_id, kind) WHERE is_default = 1;

-- Every branch starts with one account per payment method.
INSERT INTO money_account (id, business_id, branch_id, name, kind, is_default, created_at, updated_at)
    SELECT lower(hex(randomblob(16))), b.business_id, b.id, k.column1, k.column2, 1, b.created_at, b.created_at
    FROM branch b CROSS JOIN (VALUES ('Cash', 'cash'), ('Bank', 'bank'), ('Mobile money', 'mobile_money')) k;
CREATE TRIGGER branch_default_accounts AFTER INSERT ON branch
BEGIN
    INSERT INTO money_account (id, business_id, branch_id, name, kind, is_default, created_at, updated_at)
    VALUES (lower(hex(randomblob(16))), NEW.business_id, NEW.id, 'Cash', 'cash', 1, NEW.created_at, NEW.created_at),
           (lower(hex(randomblob(16))), NEW.business_id, NEW.id, 'Bank', 'bank', 1, NEW.created_at, NEW.created_at),
           (lower(hex(randomblob(16))), NEW.business_id, NEW.id, 'Mobile money', 'mobile_money', 1, NEW.created_at, NEW.created_at);
END;

CREATE TABLE expense_category (
    id          TEXT NOT NULL,
    business_id TEXT NOT NULL,
    name        TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 80),
    is_active   INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    version     INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id) REFERENCES business (id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX idx_expense_category_name ON expense_category (business_id, lower(name));

-- A period during which someone answers for a cash account.
CREATE TABLE cash_shift (
    id             TEXT NOT NULL,
    business_id    TEXT NOT NULL,
    branch_id      TEXT NOT NULL,
    account_id     TEXT NOT NULL,
    device_id      TEXT NOT NULL,
    status         TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'closed')),
    opening_minor  INTEGER NOT NULL CHECK (opening_minor >= 0),
    opened_by      TEXT NOT NULL,
    opened_at      TEXT NOT NULL,
    business_date  TEXT NOT NULL,
    closed_by      TEXT,
    closed_at      TEXT,
    CHECK ((status = 'closed') = (closed_at IS NOT NULL) AND (closed_at IS NULL) = (closed_by IS NULL)),
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, account_id) REFERENCES money_account (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id) REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, opened_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, closed_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX idx_cash_shift_open ON cash_shift (business_id, account_id) WHERE status = 'open';

-- Opening balances, expenses, transfers and the owner's own money. Nothing
-- reaches the ledger until a record is posted.
CREATE TABLE cash_document (
    id              TEXT NOT NULL,
    business_id     TEXT NOT NULL,
    branch_id       TEXT NOT NULL,
    device_id       TEXT NOT NULL,
    doc_type        TEXT NOT NULL CHECK (doc_type IN ('opening', 'expense', 'transfer', 'contribution', 'drawing')),
    doc_number      TEXT NOT NULL,
    status          TEXT NOT NULL CHECK (status IN ('pending', 'posted', 'rejected', 'reversed')),
    account_id      TEXT NOT NULL,
    to_account_id   TEXT,
    category_id     TEXT,
    payee           TEXT NOT NULL DEFAULT '',
    reference       TEXT NOT NULL DEFAULT '',
    note            TEXT NOT NULL DEFAULT '',
    amount_minor    INTEGER NOT NULL CHECK (amount_minor > 0),
    created_by      TEXT NOT NULL,
    created_at      TEXT NOT NULL,
    business_date   TEXT NOT NULL,
    decided_by      TEXT,
    decided_at      TEXT,
    decision_note   TEXT,
    -- The day the money moved: the day of posting, not of asking.
    posted_date     TEXT,
    reversed_by     TEXT,
    reversed_at     TEXT,
    reversal_reason TEXT,
    CHECK ((doc_type = 'transfer') = (to_account_id IS NOT NULL) AND to_account_id IS NOT account_id),
    CHECK ((doc_type = 'expense') = (category_id IS NOT NULL)),
    CHECK ((status IN ('posted', 'reversed')) = (posted_date IS NOT NULL)),
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, doc_number),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id) REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, account_id) REFERENCES money_account (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, to_account_id) REFERENCES money_account (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, category_id) REFERENCES expense_category (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, decided_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, reversed_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_cash_document_branch ON cash_document (business_id, branch_id, doc_type, created_at);
CREATE UNIQUE INDEX idx_cash_document_one_opening ON cash_document (business_id, account_id)
    WHERE doc_type = 'opening' AND status = 'posted';

-- A physical count or a statement compared with the ledger. The difference is
-- posted as an adjustment only once it is accepted.
CREATE TABLE cash_count (
    id             TEXT NOT NULL,
    business_id    TEXT NOT NULL,
    branch_id      TEXT NOT NULL,
    device_id      TEXT NOT NULL,
    account_id     TEXT NOT NULL,
    shift_id       TEXT,
    doc_number     TEXT NOT NULL,
    status         TEXT NOT NULL CHECK (status IN ('pending', 'posted', 'rejected')),
    expected_minor INTEGER NOT NULL,
    counted_minor  INTEGER NOT NULL,
    reason         TEXT NOT NULL DEFAULT '',
    created_by     TEXT NOT NULL,
    created_at     TEXT NOT NULL,
    business_date  TEXT NOT NULL,
    decided_by     TEXT,
    decided_at     TEXT,
    decision_note  TEXT,
    CHECK (counted_minor = expected_minor OR length(trim(reason)) > 0),
    CHECK (counted_minor <> expected_minor OR status = 'posted'),
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, doc_number),
    UNIQUE (business_id, shift_id),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id) REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, account_id) REFERENCES money_account (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, shift_id) REFERENCES cash_shift (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, decided_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
-- Two undecided differences on one account could be the same missing money.
CREATE UNIQUE INDEX idx_cash_count_pending ON cash_count (business_id, account_id) WHERE status = 'pending';
CREATE INDEX idx_cash_count_account ON cash_count (business_id, account_id, created_at);

-- The authoritative, append-only cash ledger. Positive is money in.
CREATE TABLE cash_entry (
    id            TEXT NOT NULL,
    business_id   TEXT NOT NULL,
    branch_id     TEXT NOT NULL,
    account_id    TEXT NOT NULL,
    device_id     TEXT NOT NULL,
    shift_id      TEXT,
    entry_type    TEXT NOT NULL CHECK (entry_type IN
        ('opening', 'customer_payment', 'customer_refund', 'supplier_payment', 'supplier_refund', 'expense',
         'transfer_out', 'transfer_in', 'contribution', 'drawing', 'adjustment', 'reversal')),
    amount_minor  INTEGER NOT NULL CHECK (amount_minor <> 0),
    source_type   TEXT NOT NULL CHECK (source_type IN ('payment', 'supplier_payment', 'cash_document', 'cash_count')),
    source_id     TEXT NOT NULL,
    reverses_id   TEXT,
    actor_user_id TEXT NOT NULL,
    occurred_at   TEXT NOT NULL,
    business_date TEXT NOT NULL,
    CHECK ((entry_type = 'reversal') = (reverses_id IS NOT NULL)),
    CHECK (entry_type IN ('adjustment', 'reversal')
        OR (amount_minor > 0) = (entry_type IN ('opening', 'customer_payment', 'supplier_refund', 'transfer_in', 'contribution'))),
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, account_id) REFERENCES money_account (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id) REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, shift_id) REFERENCES cash_shift (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, reverses_id) REFERENCES cash_entry (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, actor_user_id) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
-- One source posts once per account, and an entry is reversed once.
CREATE UNIQUE INDEX idx_cash_entry_source
    ON cash_entry (business_id, source_type, source_id, account_id) WHERE reverses_id IS NULL;
CREATE UNIQUE INDEX idx_cash_entry_reverses ON cash_entry (business_id, reverses_id) WHERE reverses_id IS NOT NULL;
CREATE INDEX idx_cash_entry_account ON cash_entry (business_id, account_id, business_date);
CREATE INDEX idx_cash_entry_shift ON cash_entry (business_id, shift_id);

-- Payments recorded before accounts existed go to the branch's account for their method.
INSERT INTO cash_entry (id, business_id, branch_id, account_id, device_id, entry_type, amount_minor, source_type, source_id,
                        actor_user_id, occurred_at, business_date)
    SELECT lower(hex(randomblob(16))), p.business_id, p.branch_id, a.id, p.device_id,
           CASE p.direction WHEN 'in' THEN 'customer_payment' ELSE 'customer_refund' END,
           CASE p.direction WHEN 'in' THEN p.amount_minor ELSE -p.amount_minor END,
           'payment', p.id, p.created_by, p.created_at, p.business_date
    FROM payment p JOIN money_account a ON a.business_id = p.business_id AND a.branch_id = p.branch_id
                                       AND a.kind = p.method AND a.is_default = 1
    ORDER BY p.rowid;
INSERT INTO cash_entry (id, business_id, branch_id, account_id, device_id, entry_type, amount_minor, source_type, source_id,
                        actor_user_id, occurred_at, business_date)
    SELECT lower(hex(randomblob(16))), p.business_id, p.branch_id, a.id, p.device_id,
           CASE p.direction WHEN 'in' THEN 'supplier_refund' ELSE 'supplier_payment' END,
           CASE p.direction WHEN 'in' THEN p.amount_minor ELSE -p.amount_minor END,
           'supplier_payment', p.id, p.created_by, p.created_at, p.business_date
    FROM supplier_payment p JOIN money_account a ON a.business_id = p.business_id AND a.branch_id = p.branch_id
                                                AND a.kind = p.method AND a.is_default = 1
    ORDER BY p.rowid;
INSERT INTO cash_entry (id, business_id, branch_id, account_id, device_id, entry_type, amount_minor, source_type, source_id,
                        reverses_id, actor_user_id, occurred_at, business_date)
    SELECT lower(hex(randomblob(16))), e.business_id, e.branch_id, e.account_id, e.device_id, 'reversal', -e.amount_minor,
           e.source_type, e.source_id, e.id, v.created_by, v.created_at, v.business_date
    FROM cash_entry e JOIN (
        SELECT business_id, 'payment' AS source_type, payment_id, created_by, created_at, business_date FROM payment_reversal
        UNION ALL
        SELECT business_id, 'supplier_payment', payment_id, created_by, created_at, business_date FROM supplier_payment_reversal
    ) v ON v.business_id = e.business_id AND v.source_type = e.source_type AND v.payment_id = e.source_id
    ORDER BY v.created_at;

CREATE VIEW money_account_balance AS
    SELECT a.business_id, a.id AS account_id, a.branch_id, a.kind,
           COALESCE((SELECT sum(e.amount_minor) FROM cash_entry e
                     WHERE e.business_id = a.business_id AND e.account_id = a.id), 0) AS balance_minor
    FROM money_account a;

CREATE TRIGGER money_account_no_delete BEFORE DELETE ON money_account
BEGIN SELECT RAISE(ABORT, 'money accounts are retained; deactivate instead'); END;
CREATE TRIGGER money_account_meaning_locked BEFORE UPDATE OF id, business_id, branch_id, kind ON money_account
BEGIN SELECT RAISE(ABORT, 'an account keeps its branch and kind'); END;
CREATE TRIGGER expense_category_no_delete BEFORE DELETE ON expense_category
BEGIN SELECT RAISE(ABORT, 'expense categories are retained; deactivate instead'); END;

CREATE TRIGGER cash_entry_own_branch BEFORE INSERT ON cash_entry
WHEN NOT EXISTS (SELECT 1 FROM money_account a WHERE a.business_id = NEW.business_id AND a.id = NEW.account_id
                 AND a.branch_id = NEW.branch_id)
BEGIN SELECT RAISE(ABORT, 'money moves only through an account of its own branch'); END;
CREATE TRIGGER cash_entry_reversal_exact BEFORE INSERT ON cash_entry
WHEN NEW.reverses_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM cash_entry e WHERE e.business_id = NEW.business_id
        AND e.id = NEW.reverses_id AND e.reverses_id IS NULL AND e.amount_minor = -NEW.amount_minor
        AND e.account_id = NEW.account_id AND e.source_type = NEW.source_type AND e.source_id = NEW.source_id)
BEGIN SELECT RAISE(ABORT, 'a reversal undoes exactly one entry'); END;
-- Cash that is not there cannot be paid out. A bank account may be overdrawn.
CREATE TRIGGER cash_entry_not_below_zero BEFORE INSERT ON cash_entry
WHEN NEW.amount_minor < 0 AND EXISTS (SELECT 1 FROM money_account_balance b WHERE b.business_id = NEW.business_id
        AND b.account_id = NEW.account_id AND b.kind = 'cash' AND b.balance_minor + NEW.amount_minor < 0)
BEGIN SELECT RAISE(ABORT, 'cash cannot go below zero'); END;
CREATE TRIGGER cash_entry_no_update BEFORE UPDATE ON cash_entry
BEGIN SELECT RAISE(ABORT, 'the cash ledger is append-only'); END;
CREATE TRIGGER cash_entry_no_delete BEFORE DELETE ON cash_entry
BEGIN SELECT RAISE(ABORT, 'the cash ledger is append-only'); END;

CREATE TRIGGER cash_document_content_immutable BEFORE UPDATE OF id, business_id, branch_id, device_id, doc_type, doc_number,
    account_id, to_account_id, category_id, payee, reference, note, amount_minor, created_by, created_at, business_date ON cash_document
BEGIN SELECT RAISE(ABORT, 'money records are immutable'); END;
CREATE TRIGGER cash_document_transitions BEFORE UPDATE ON cash_document
WHEN NOT ((OLD.status = 'pending' AND NEW.status IN ('posted', 'rejected'))
       OR (OLD.status = 'posted' AND NEW.status = 'reversed' AND NEW.posted_date IS OLD.posted_date
           AND NEW.decided_by IS OLD.decided_by AND NEW.decided_at IS OLD.decided_at))
BEGIN SELECT RAISE(ABORT, 'invalid money record transition'); END;
CREATE TRIGGER cash_document_no_delete BEFORE DELETE ON cash_document
BEGIN SELECT RAISE(ABORT, 'money records are retained'); END;

CREATE TRIGGER cash_count_decided_once BEFORE UPDATE ON cash_count
WHEN NOT (OLD.status = 'pending' AND NEW.status IN ('posted', 'rejected') AND NEW.expected_minor = OLD.expected_minor
          AND NEW.counted_minor = OLD.counted_minor AND NEW.account_id = OLD.account_id AND NEW.reason = OLD.reason
          AND NEW.shift_id IS OLD.shift_id AND NEW.created_by = OLD.created_by AND NEW.created_at = OLD.created_at)
BEGIN SELECT RAISE(ABORT, 'a count is decided once and never edited'); END;
CREATE TRIGGER cash_count_no_delete BEFORE DELETE ON cash_count
BEGIN SELECT RAISE(ABORT, 'counts are retained'); END;

CREATE TRIGGER cash_shift_cash_only BEFORE INSERT ON cash_shift
WHEN NOT EXISTS (SELECT 1 FROM money_account a WHERE a.business_id = NEW.business_id AND a.id = NEW.account_id
                 AND a.kind = 'cash' AND a.branch_id = NEW.branch_id)
BEGIN SELECT RAISE(ABORT, 'a shift belongs to a cash account'); END;
CREATE TRIGGER cash_shift_closes_once BEFORE UPDATE ON cash_shift
WHEN NOT (OLD.status = 'open' AND NEW.status = 'closed' AND NEW.opening_minor = OLD.opening_minor
          AND NEW.account_id = OLD.account_id AND NEW.opened_by = OLD.opened_by AND NEW.opened_at = OLD.opened_at)
BEGIN SELECT RAISE(ABORT, 'a shift is closed once and never edited'); END;
CREATE TRIGGER cash_shift_no_delete BEFORE DELETE ON cash_shift
BEGIN SELECT RAISE(ABORT, 'shifts are retained'); END;
