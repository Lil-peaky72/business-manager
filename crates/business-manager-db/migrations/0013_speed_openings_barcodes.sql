-- Speed with years of records. Opening debts and barcodes follow below.
-- Forward-only. Do not edit after release; add a new numbered migration.

-- What an account holds, and what one record moved, without reading the ledger.
CREATE INDEX idx_cash_entry_balance ON cash_entry (business_id, account_id, amount_minor);
CREATE INDEX idx_cash_entry_of_source ON cash_entry (business_id, source_type, source_id, amount_minor);
-- Sales and returns of a period for the dashboard and reports.
CREATE INDEX idx_sale_posted_day ON sale (business_id, business_date, branch_id, total_minor) WHERE status = 'posted';
CREATE INDEX idx_sale_drafts ON sale (business_id, branch_id) WHERE status = 'draft';
CREATE INDEX idx_sale_recent ON sale (business_id, updated_at);
CREATE INDEX idx_stock_movement_day ON stock_movement (business_id, business_date, branch_id, product_id, qty_base);
CREATE INDEX idx_audit_denied ON audit_log (business_id, occurred_at) WHERE action = 'access.denied';
CREATE INDEX idx_sale_return_day ON sale_return (business_id, business_date, branch_id, total_minor);

-- Opening debts ---------------------------------------------------------------
-- What a customer already owed before the business used this program. It is a
-- debt without a sale: payments and credits settle it, and no report counts it
-- as sold.
CREATE TABLE customer_opening (
    id            TEXT NOT NULL,
    business_id   TEXT NOT NULL,
    branch_id     TEXT NOT NULL,
    device_id     TEXT NOT NULL,
    customer_id   TEXT NOT NULL,
    doc_number    TEXT NOT NULL,
    note          TEXT NOT NULL DEFAULT '',
    currency      TEXT NOT NULL CHECK (length(currency) = 3),
    amount_minor  INTEGER NOT NULL CHECK (amount_minor > 0),
    created_by    TEXT NOT NULL,
    created_at    TEXT NOT NULL,
    -- Since when it is owed, so reports show how old it is.
    business_date TEXT NOT NULL CHECK (business_date GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, doc_number),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id) REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, customer_id) REFERENCES customer (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_customer_opening_customer ON customer_opening (business_id, customer_id);

CREATE TABLE customer_opening_reversal (
    id            TEXT NOT NULL,
    business_id   TEXT NOT NULL,
    opening_id    TEXT NOT NULL,
    reason        TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    created_by    TEXT NOT NULL,
    created_at    TEXT NOT NULL,
    business_date TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, opening_id),
    FOREIGN KEY (business_id, opening_id) REFERENCES customer_opening (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;

-- What a payment or a credit settled of an opening debt.
CREATE TABLE opening_allocation (
    id           TEXT NOT NULL,
    business_id  TEXT NOT NULL,
    payment_id   TEXT,
    credit_id    TEXT,
    opening_id   TEXT NOT NULL,
    amount_minor INTEGER NOT NULL CHECK (amount_minor > 0),
    created_by   TEXT NOT NULL,
    created_at   TEXT NOT NULL,
    CHECK ((payment_id IS NULL) <> (credit_id IS NULL)),
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id, payment_id) REFERENCES payment (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, credit_id) REFERENCES customer_credit (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, opening_id) REFERENCES customer_opening (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_opening_allocation_opening ON opening_allocation (business_id, opening_id);
CREATE INDEX idx_opening_allocation_payment ON opening_allocation (business_id, payment_id);
CREATE INDEX idx_opening_allocation_credit ON opening_allocation (business_id, credit_id);

-- Everything customers owe: posted sales and opening debts that still stand.
CREATE VIEW customer_debt AS
    SELECT b.business_id, 'sale' AS kind, b.sale_id AS debt_id, s.doc_number, b.branch_id, b.customer_id,
           s.closed_at AS at, s.business_date, b.total_minor, b.outstanding_minor
    FROM sale_balance b JOIN sale s ON s.business_id = b.business_id AND s.id = b.sale_id
    UNION ALL
    SELECT o.business_id, 'opening', o.id, o.doc_number, o.branch_id, o.customer_id,
           o.business_date, o.business_date, o.amount_minor,
           o.amount_minor - COALESCE((
               SELECT sum(a.amount_minor) FROM opening_allocation a
               WHERE a.business_id = o.business_id AND a.opening_id = o.id
                 AND NOT EXISTS (SELECT 1 FROM payment_reversal v
                                 WHERE v.business_id = a.business_id AND v.payment_id = a.payment_id)
           ), 0)
    FROM customer_opening o
    WHERE NOT EXISTS (SELECT 1 FROM customer_opening_reversal r
                      WHERE r.business_id = o.business_id AND r.opening_id = o.id);

-- A credit or a payment can now be used in two places, and both count.
DROP VIEW customer_credit_balance;
CREATE VIEW customer_credit_balance AS
    SELECT c.business_id, c.id AS credit_id, c.branch_id, c.customer_id, c.created_at,
           c.amount_minor - COALESCE((
               SELECT sum(a.amount_minor) FROM allocation a
               WHERE a.business_id = c.business_id AND a.credit_id = c.id
           ), 0) - COALESCE((
               SELECT sum(a.amount_minor) FROM opening_allocation a
               WHERE a.business_id = c.business_id AND a.credit_id = c.id
           ), 0) AS available_minor
    FROM customer_credit c;

DROP TRIGGER allocation_from_payment;
CREATE TRIGGER allocation_from_payment BEFORE INSERT ON allocation
WHEN NEW.payment_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM payment p JOIN sale s ON s.business_id = p.business_id AND s.id = NEW.sale_id
    WHERE p.business_id = NEW.business_id AND p.id = NEW.payment_id AND p.direction = 'in'
      AND p.customer_id IS s.customer_id AND p.branch_id = s.branch_id
      AND NOT EXISTS (SELECT 1 FROM payment_reversal v WHERE v.business_id = p.business_id AND v.payment_id = p.id)
      AND p.amount_minor >= NEW.amount_minor + COALESCE((SELECT sum(a.amount_minor) FROM allocation a
            WHERE a.business_id = p.business_id AND a.payment_id = p.id), 0)
          + COALESCE((SELECT sum(a.amount_minor) FROM opening_allocation a
            WHERE a.business_id = p.business_id AND a.payment_id = p.id), 0))
BEGIN SELECT RAISE(ABORT, 'payment does not cover this allocation'); END;

CREATE TRIGGER opening_allocation_from_payment BEFORE INSERT ON opening_allocation
WHEN NEW.payment_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM payment p JOIN customer_opening o ON o.business_id = p.business_id AND o.id = NEW.opening_id
    WHERE p.business_id = NEW.business_id AND p.id = NEW.payment_id AND p.direction = 'in'
      AND p.customer_id = o.customer_id AND p.branch_id = o.branch_id
      AND NOT EXISTS (SELECT 1 FROM payment_reversal v WHERE v.business_id = p.business_id AND v.payment_id = p.id)
      AND p.amount_minor >= NEW.amount_minor + COALESCE((SELECT sum(a.amount_minor) FROM allocation a
            WHERE a.business_id = p.business_id AND a.payment_id = p.id), 0)
          + COALESCE((SELECT sum(a.amount_minor) FROM opening_allocation a
            WHERE a.business_id = p.business_id AND a.payment_id = p.id), 0))
BEGIN SELECT RAISE(ABORT, 'payment does not cover this allocation'); END;
CREATE TRIGGER opening_allocation_from_credit BEFORE INSERT ON opening_allocation
WHEN NEW.credit_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM customer_credit_balance c JOIN customer_opening o ON o.business_id = c.business_id AND o.id = NEW.opening_id
    WHERE c.business_id = NEW.business_id AND c.credit_id = NEW.credit_id AND c.available_minor >= NEW.amount_minor
      AND c.customer_id = o.customer_id AND c.branch_id = o.branch_id)
BEGIN SELECT RAISE(ABORT, 'credit does not cover this allocation'); END;
CREATE TRIGGER opening_allocation_within_owed BEFORE INSERT ON opening_allocation
WHEN NOT EXISTS (
    SELECT 1 FROM customer_debt d WHERE d.business_id = NEW.business_id AND d.kind = 'opening'
      AND d.debt_id = NEW.opening_id AND d.outstanding_minor >= NEW.amount_minor)
BEGIN SELECT RAISE(ABORT, 'more than is owed cannot be settled'); END;
CREATE TRIGGER customer_opening_reversal_unsettled_only BEFORE INSERT ON customer_opening_reversal
WHEN NOT EXISTS (
    SELECT 1 FROM customer_debt d WHERE d.business_id = NEW.business_id AND d.kind = 'opening'
      AND d.debt_id = NEW.opening_id AND d.outstanding_minor = d.total_minor)
BEGIN SELECT RAISE(ABORT, 'a settled opening debt cannot be removed'); END;

CREATE TRIGGER customer_opening_no_update BEFORE UPDATE ON customer_opening
BEGIN SELECT RAISE(ABORT, 'opening debts are immutable'); END;
CREATE TRIGGER customer_opening_no_delete BEFORE DELETE ON customer_opening
BEGIN SELECT RAISE(ABORT, 'opening debts are immutable'); END;
CREATE TRIGGER customer_opening_reversal_no_update BEFORE UPDATE ON customer_opening_reversal
BEGIN SELECT RAISE(ABORT, 'opening debt reversals are immutable'); END;
CREATE TRIGGER customer_opening_reversal_no_delete BEFORE DELETE ON customer_opening_reversal
BEGIN SELECT RAISE(ABORT, 'opening debt reversals are immutable'); END;
CREATE TRIGGER opening_allocation_no_update BEFORE UPDATE ON opening_allocation
BEGIN SELECT RAISE(ABORT, 'allocations are immutable'); END;
CREATE TRIGGER opening_allocation_no_delete BEFORE DELETE ON opening_allocation
BEGIN SELECT RAISE(ABORT, 'allocations are immutable'); END;

-- What the business already owed a supplier: an invoice from before, which no
-- report counts as bought.
ALTER TABLE supplier_invoice ADD COLUMN is_opening INTEGER NOT NULL DEFAULT 0 CHECK (is_opening IN (0, 1));

-- Barcodes ----------------------------------------------------------------------
-- A carton and a single piece carry different codes, so the code names the unit.
ALTER TABLE product_unit ADD COLUMN barcode TEXT CHECK (barcode IS NULL OR length(barcode) BETWEEN 3 AND 64);
CREATE UNIQUE INDEX idx_product_unit_barcode ON product_unit (business_id, barcode)
    WHERE barcode IS NOT NULL AND is_active = 1;
