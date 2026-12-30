-- Milestone 7: suppliers, purchase orders, goods received, supplier invoices,
-- payments, credits and returns.
-- Forward-only. Do not edit after release; add a new numbered migration.
-- An order creates neither stock nor debt. Receiving creates stock. An invoice
-- creates debt. What is owed is always derived, never stored.

INSERT INTO permission_catalog (code, label, description, sensitive) VALUES
 ('supplier.view', 'View suppliers', 'View suppliers, orders, deliveries, invoices and what is owed.', 0),
 ('supplier.manage', 'Manage suppliers', 'Add, edit and deactivate suppliers and their contacts.', 1),
 ('cost.view', 'View costs', 'View what goods cost, stock value and margin.', 1),
 ('purchase.create', 'Prepare purchase orders', 'Create and edit purchase order drafts.', 0),
 ('purchase.approve', 'Approve purchase orders', 'Approve, close and cancel purchase orders.', 1),
 ('goods_receipt.post', 'Receive supplier deliveries', 'Record goods delivered by a supplier.', 0),
 ('goods_receipt.reverse', 'Reverse supplier deliveries', 'Reverse a delivery recorded by mistake.', 1),
 ('supplier_invoice.record', 'Record supplier invoices', 'Record what a supplier charged.', 1),
 ('supplier_invoice.reverse', 'Reverse supplier invoices', 'Reverse a supplier invoice recorded by mistake.', 1),
 ('supplier_payment.record', 'Pay suppliers', 'Record payments to suppliers and use supplier credit.', 1),
 ('supplier_payment.reverse', 'Reverse supplier payments', 'Reverse a supplier payment recorded by mistake.', 1),
 ('supplier_return.create', 'Return goods to suppliers', 'Send goods back to a supplier.', 1);

INSERT INTO default_role_permission (role_name, permission_code) VALUES
 ('Store Manager', 'supplier.view'), ('Store Manager', 'supplier.manage'),
 ('Store Manager', 'cost.view'), ('Store Manager', 'purchase.create'),
 ('Store Manager', 'goods_receipt.post'), ('Store Manager', 'supplier_invoice.record'),
 ('Store Manager', 'supplier_return.create'),
 ('Inventory Clerk', 'supplier.view'), ('Inventory Clerk', 'goods_receipt.post');

INSERT OR IGNORE INTO role_permission (business_id, role_id, permission_code)
    SELECT r.business_id, r.id, d.permission_code
    FROM role r JOIN default_role_permission d ON d.role_name = r.name
    WHERE r.is_system = 0
      AND (d.permission_code LIKE 'supplier%' OR d.permission_code LIKE 'purchase.%'
        OR d.permission_code LIKE 'goods_receipt.%' OR d.permission_code = 'cost.view');

CREATE TABLE supplier (
    id                 TEXT NOT NULL,
    business_id        TEXT NOT NULL,
    name               TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 160),
    phone              TEXT NOT NULL DEFAULT '',
    email              TEXT NOT NULL DEFAULT '',
    address            TEXT NOT NULL DEFAULT '',
    tax_number         TEXT NOT NULL DEFAULT '',
    -- Where the supplier asks to be paid, typed by hand.
    payment_details    TEXT NOT NULL DEFAULT '',
    payment_terms_days INTEGER CHECK (payment_terms_days IS NULL OR payment_terms_days BETWEEN 0 AND 365),
    note               TEXT NOT NULL DEFAULT '',
    is_active          INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    version            INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
    created_at         TEXT NOT NULL,
    updated_at         TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id) REFERENCES business (id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_supplier_name ON supplier (business_id, lower(name));

CREATE TABLE supplier_contact (
    id          TEXT NOT NULL,
    business_id TEXT NOT NULL,
    supplier_id TEXT NOT NULL,
    name        TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 160),
    position    TEXT NOT NULL DEFAULT '',
    phone       TEXT NOT NULL DEFAULT '',
    email       TEXT NOT NULL DEFAULT '',
    is_active   INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    version     INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id, supplier_id) REFERENCES supplier (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_supplier_contact ON supplier_contact (business_id, supplier_id);

-- A draft is editable. Approval freezes it. How much has arrived is derived.
CREATE TABLE purchase_order (
    id             TEXT NOT NULL,
    business_id    TEXT NOT NULL,
    branch_id      TEXT NOT NULL,
    location_id    TEXT NOT NULL,
    device_id      TEXT NOT NULL,
    supplier_id    TEXT NOT NULL,
    doc_number     TEXT NOT NULL,
    status         TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'approved', 'closed', 'cancelled')),
    expected_date  TEXT CHECK (expected_date IS NULL OR expected_date GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    note           TEXT NOT NULL DEFAULT '',
    currency       TEXT NOT NULL CHECK (length(currency) = 3),
    total_minor    INTEGER NOT NULL CHECK (total_minor >= 0),
    version        INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
    created_by     TEXT NOT NULL,
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL,
    business_date  TEXT NOT NULL,
    approved_by    TEXT,
    approved_at    TEXT,
    -- Closed: no more is expected. Cancelled: nothing had arrived.
    ended_by       TEXT,
    ended_at       TEXT,
    end_reason     TEXT,
    CHECK ((status = 'draft' AND approved_at IS NULL) OR status = 'cancelled' OR approved_at IS NOT NULL),
    CHECK ((status IN ('closed', 'cancelled')) = (ended_at IS NOT NULL)),
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, doc_number),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, location_id) REFERENCES location (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id) REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, supplier_id) REFERENCES supplier (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, approved_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, ended_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_purchase_order_branch ON purchase_order (business_id, branch_id, business_date);
CREATE INDEX idx_purchase_order_supplier ON purchase_order (business_id, supplier_id, status);

CREATE TABLE purchase_order_line (
    id               TEXT NOT NULL,
    business_id      TEXT NOT NULL,
    order_id         TEXT NOT NULL,
    line_no          INTEGER NOT NULL CHECK (line_no > 0),
    product_id       TEXT NOT NULL,
    product_unit_id  TEXT NOT NULL,
    unit_name        TEXT NOT NULL,
    factor_num       INTEGER NOT NULL CHECK (factor_num > 0),
    factor_den       INTEGER NOT NULL CHECK (factor_den > 0),
    entered_qty      TEXT NOT NULL,
    qty_base         INTEGER NOT NULL CHECK (qty_base > 0),
    unit_cost_minor  INTEGER NOT NULL CHECK (unit_cost_minor >= 0),
    line_total_minor INTEGER NOT NULL CHECK (line_total_minor >= 0),
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, order_id, line_no),
    UNIQUE (business_id, order_id, product_unit_id),
    FOREIGN KEY (business_id, order_id) REFERENCES purchase_order (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, product_id) REFERENCES product (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, product_unit_id) REFERENCES product_unit (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_purchase_order_line_product ON purchase_order_line (business_id, product_id);

CREATE TABLE goods_receipt (
    id                 TEXT NOT NULL,
    business_id        TEXT NOT NULL,
    branch_id          TEXT NOT NULL,
    location_id        TEXT NOT NULL,
    device_id          TEXT NOT NULL,
    supplier_id        TEXT NOT NULL,
    order_id           TEXT,
    doc_number         TEXT NOT NULL,
    supplier_reference TEXT NOT NULL DEFAULT '',
    note               TEXT NOT NULL DEFAULT '',
    created_by         TEXT NOT NULL,
    created_at         TEXT NOT NULL,
    business_date      TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, doc_number),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, location_id) REFERENCES location (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id) REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, supplier_id) REFERENCES supplier (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, order_id) REFERENCES purchase_order (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_goods_receipt_order ON goods_receipt (business_id, order_id);
CREATE INDEX idx_goods_receipt_supplier ON goods_receipt (business_id, supplier_id, business_date);

CREATE TABLE goods_receipt_line (
    id              TEXT NOT NULL,
    business_id     TEXT NOT NULL,
    receipt_id      TEXT NOT NULL,
    line_no         INTEGER NOT NULL CHECK (line_no > 0),
    order_line_id   TEXT,
    product_id      TEXT NOT NULL,
    product_unit_id TEXT NOT NULL,
    unit_name       TEXT NOT NULL,
    factor_num      INTEGER NOT NULL CHECK (factor_num > 0),
    factor_den      INTEGER NOT NULL CHECK (factor_den > 0),
    entered_qty     TEXT NOT NULL,
    -- Accepted into stock.
    qty_base        INTEGER NOT NULL CHECK (qty_base >= 0),
    -- Delivered but unusable: recorded, never put into stock.
    damaged_base    INTEGER NOT NULL DEFAULT 0 CHECK (damaged_base >= 0),
    -- Per unit named above. NULL when the cost is not known yet.
    unit_cost_minor INTEGER CHECK (unit_cost_minor IS NULL OR unit_cost_minor >= 0),
    difference_note TEXT NOT NULL DEFAULT '',
    CHECK (qty_base + damaged_base > 0),
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, receipt_id, line_no),
    FOREIGN KEY (business_id, receipt_id) REFERENCES goods_receipt (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, order_line_id) REFERENCES purchase_order_line (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, product_id) REFERENCES product (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, product_unit_id) REFERENCES product_unit (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_goods_receipt_line_order_line ON goods_receipt_line (business_id, order_line_id);
CREATE INDEX idx_goods_receipt_line_product ON goods_receipt_line (business_id, product_id);

CREATE TABLE goods_receipt_reversal (
    id            TEXT NOT NULL,
    business_id   TEXT NOT NULL,
    receipt_id    TEXT NOT NULL,
    reason        TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    created_by    TEXT NOT NULL,
    created_at    TEXT NOT NULL,
    business_date TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, receipt_id),
    FOREIGN KEY (business_id, receipt_id) REFERENCES goods_receipt (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;

CREATE TABLE supplier_invoice (
    id                 TEXT NOT NULL,
    business_id        TEXT NOT NULL,
    branch_id          TEXT NOT NULL,
    device_id          TEXT NOT NULL,
    supplier_id        TEXT NOT NULL,
    doc_number         TEXT NOT NULL,
    supplier_reference TEXT NOT NULL DEFAULT '',
    invoice_date       TEXT NOT NULL CHECK (invoice_date GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    due_date           TEXT CHECK (due_date IS NULL OR due_date >= invoice_date),
    note               TEXT NOT NULL DEFAULT '',
    currency           TEXT NOT NULL CHECK (length(currency) = 3),
    total_minor        INTEGER NOT NULL CHECK (total_minor > 0),
    created_by         TEXT NOT NULL,
    created_at         TEXT NOT NULL,
    business_date      TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, doc_number),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id) REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, supplier_id) REFERENCES supplier (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_supplier_invoice_supplier ON supplier_invoice (business_id, supplier_id, business_date);
CREATE INDEX idx_supplier_invoice_reference
    ON supplier_invoice (business_id, supplier_id, lower(supplier_reference)) WHERE supplier_reference <> '';

CREATE TABLE supplier_invoice_line (
    id              TEXT NOT NULL,
    business_id     TEXT NOT NULL,
    invoice_id      TEXT NOT NULL,
    line_no         INTEGER NOT NULL CHECK (line_no > 0),
    -- Matched to a delivery, or a described charge such as transport.
    receipt_line_id TEXT,
    description     TEXT NOT NULL DEFAULT '',
    qty_base        INTEGER CHECK (qty_base IS NULL OR qty_base > 0),
    amount_minor    INTEGER NOT NULL CHECK (amount_minor >= 0),
    CHECK ((receipt_line_id IS NULL) = (qty_base IS NULL)),
    CHECK (receipt_line_id IS NOT NULL OR length(trim(description)) > 0),
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, invoice_id, line_no),
    FOREIGN KEY (business_id, invoice_id) REFERENCES supplier_invoice (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, receipt_line_id) REFERENCES goods_receipt_line (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_supplier_invoice_line_receipt ON supplier_invoice_line (business_id, receipt_line_id);

CREATE TABLE supplier_invoice_reversal (
    id            TEXT NOT NULL,
    business_id   TEXT NOT NULL,
    invoice_id    TEXT NOT NULL,
    reason        TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    created_by    TEXT NOT NULL,
    created_at    TEXT NOT NULL,
    business_date TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, invoice_id),
    FOREIGN KEY (business_id, invoice_id) REFERENCES supplier_invoice (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;

CREATE TABLE supplier_return (
    id            TEXT NOT NULL,
    business_id   TEXT NOT NULL,
    branch_id     TEXT NOT NULL,
    device_id     TEXT NOT NULL,
    supplier_id   TEXT NOT NULL,
    receipt_id    TEXT NOT NULL,
    doc_number    TEXT NOT NULL,
    reason        TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    created_by    TEXT NOT NULL,
    created_at    TEXT NOT NULL,
    business_date TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, doc_number),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id) REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, supplier_id) REFERENCES supplier (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, receipt_id) REFERENCES goods_receipt (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_supplier_return_receipt ON supplier_return (business_id, receipt_id);

CREATE TABLE supplier_return_line (
    id              TEXT NOT NULL,
    business_id     TEXT NOT NULL,
    return_id       TEXT NOT NULL,
    receipt_line_id TEXT NOT NULL,
    entered_qty     TEXT NOT NULL,
    qty_base        INTEGER NOT NULL CHECK (qty_base > 0),
    -- The part that was never invoiced: it lowers what may be invoiced, not the debt.
    uninvoiced_base INTEGER NOT NULL CHECK (uninvoiced_base >= 0),
    credit_minor    INTEGER NOT NULL CHECK (credit_minor >= 0),
    CHECK (uninvoiced_base <= qty_base),
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, return_id, receipt_line_id),
    FOREIGN KEY (business_id, return_id) REFERENCES supplier_return (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, receipt_line_id) REFERENCES goods_receipt_line (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_supplier_return_line_receipt ON supplier_return_line (business_id, receipt_line_id);

-- Money to a supplier, or back from one.
CREATE TABLE supplier_payment (
    id            TEXT NOT NULL,
    business_id   TEXT NOT NULL,
    branch_id     TEXT NOT NULL,
    device_id     TEXT NOT NULL,
    supplier_id   TEXT NOT NULL,
    direction     TEXT NOT NULL CHECK (direction IN ('out', 'in')),
    doc_number    TEXT NOT NULL,
    method        TEXT NOT NULL CHECK (method IN ('cash', 'bank', 'mobile_money')),
    reference     TEXT NOT NULL DEFAULT '',
    note          TEXT NOT NULL DEFAULT '',
    currency      TEXT NOT NULL CHECK (length(currency) = 3),
    amount_minor  INTEGER NOT NULL CHECK (amount_minor > 0),
    created_by    TEXT NOT NULL,
    created_at    TEXT NOT NULL,
    business_date TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, doc_number),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id) REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, supplier_id) REFERENCES supplier (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_supplier_payment_supplier ON supplier_payment (business_id, supplier_id, business_date);
CREATE INDEX idx_supplier_payment_reference
    ON supplier_payment (business_id, method, lower(reference)) WHERE reference <> '';

CREATE TABLE supplier_payment_reversal (
    id            TEXT NOT NULL,
    business_id   TEXT NOT NULL,
    payment_id    TEXT NOT NULL,
    reason        TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    created_by    TEXT NOT NULL,
    created_at    TEXT NOT NULL,
    business_date TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, payment_id),
    FOREIGN KEY (business_id, payment_id) REFERENCES supplier_payment (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;

-- What a supplier owes back: for returned goods, or a correction they agreed to.
CREATE TABLE supplier_credit (
    id                 TEXT NOT NULL,
    business_id        TEXT NOT NULL,
    branch_id          TEXT NOT NULL,
    device_id          TEXT NOT NULL,
    supplier_id        TEXT NOT NULL,
    supplier_return_id TEXT,
    doc_number         TEXT NOT NULL,
    supplier_reference TEXT NOT NULL DEFAULT '',
    reason             TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    amount_minor       INTEGER NOT NULL CHECK (amount_minor > 0),
    created_by         TEXT NOT NULL,
    created_at         TEXT NOT NULL,
    business_date      TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, doc_number),
    UNIQUE (business_id, supplier_return_id),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id) REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, supplier_id) REFERENCES supplier (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, supplier_return_id) REFERENCES supplier_return (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_supplier_credit_supplier ON supplier_credit (business_id, supplier_id);

-- What each payment or credit was used for.
CREATE TABLE supplier_allocation (
    id                TEXT NOT NULL,
    business_id       TEXT NOT NULL,
    payment_id        TEXT,
    credit_id         TEXT,
    invoice_id        TEXT,
    refund_payment_id TEXT,
    amount_minor      INTEGER NOT NULL CHECK (amount_minor > 0),
    created_by        TEXT NOT NULL,
    created_at        TEXT NOT NULL,
    CHECK ((payment_id IS NULL) <> (credit_id IS NULL)),
    CHECK ((invoice_id IS NULL) <> (refund_payment_id IS NULL)),
    CHECK (refund_payment_id IS NULL OR credit_id IS NOT NULL),
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id, payment_id) REFERENCES supplier_payment (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, credit_id) REFERENCES supplier_credit (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, invoice_id) REFERENCES supplier_invoice (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, refund_payment_id) REFERENCES supplier_payment (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_supplier_allocation_invoice ON supplier_allocation (business_id, invoice_id);
CREATE INDEX idx_supplier_allocation_payment ON supplier_allocation (business_id, payment_id);
CREATE INDEX idx_supplier_allocation_credit ON supplier_allocation (business_id, credit_id);
CREATE INDEX idx_supplier_allocation_refund ON supplier_allocation (business_id, refund_payment_id);

-- The one definition of what is still owed on an invoice. Reversed invoices are
-- not owed, and reversed payments do not count.
CREATE VIEW supplier_invoice_balance AS
    SELECT i.business_id, i.id AS invoice_id, i.branch_id, i.supplier_id, i.total_minor,
           i.total_minor - COALESCE((
               SELECT sum(a.amount_minor) FROM supplier_allocation a
               WHERE a.business_id = i.business_id AND a.invoice_id = i.id
                 AND NOT EXISTS (SELECT 1 FROM supplier_payment_reversal v
                                 WHERE v.business_id = a.business_id AND v.payment_id = a.payment_id)
           ), 0) AS outstanding_minor
    FROM supplier_invoice i
    WHERE NOT EXISTS (SELECT 1 FROM supplier_invoice_reversal r
                      WHERE r.business_id = i.business_id AND r.invoice_id = i.id);

CREATE VIEW supplier_credit_balance AS
    SELECT c.business_id, c.id AS credit_id, c.branch_id, c.supplier_id, c.created_at,
           c.amount_minor - COALESCE((
               SELECT sum(a.amount_minor) FROM supplier_allocation a
               WHERE a.business_id = c.business_id AND a.credit_id = c.id
           ), 0) AS available_minor
    FROM supplier_credit c;

-- Per delivery line: delivered, invoiced and returned so far.
CREATE VIEW goods_receipt_line_state AS
    SELECT n.business_id, n.id AS receipt_line_id, n.receipt_id, n.order_line_id, r.supplier_id, r.branch_id,
           n.qty_base, n.damaged_base,
           COALESCE((SELECT sum(x.qty_base) FROM supplier_invoice_line x
               WHERE x.business_id = n.business_id AND x.receipt_line_id = n.id
                 AND NOT EXISTS (SELECT 1 FROM supplier_invoice_reversal v
                                 WHERE v.business_id = x.business_id AND v.invoice_id = x.invoice_id)), 0) AS invoiced_base,
           COALESCE((SELECT sum(x.amount_minor) FROM supplier_invoice_line x
               WHERE x.business_id = n.business_id AND x.receipt_line_id = n.id
                 AND NOT EXISTS (SELECT 1 FROM supplier_invoice_reversal v
                                 WHERE v.business_id = x.business_id AND v.invoice_id = x.invoice_id)), 0) AS invoiced_minor,
           COALESCE((SELECT sum(x.qty_base) FROM supplier_return_line x
               WHERE x.business_id = n.business_id AND x.receipt_line_id = n.id), 0) AS returned_base,
           COALESCE((SELECT sum(x.uninvoiced_base) FROM supplier_return_line x
               WHERE x.business_id = n.business_id AND x.receipt_line_id = n.id), 0) AS returned_uninvoiced_base,
           COALESCE((SELECT sum(x.credit_minor) FROM supplier_return_line x
               WHERE x.business_id = n.business_id AND x.receipt_line_id = n.id), 0) AS credited_minor
    FROM goods_receipt_line n
    JOIN goods_receipt r ON r.business_id = n.business_id AND r.id = n.receipt_id
    WHERE NOT EXISTS (SELECT 1 FROM goods_receipt_reversal v
                      WHERE v.business_id = n.business_id AND v.receipt_id = n.receipt_id);

CREATE TRIGGER supplier_no_delete BEFORE DELETE ON supplier
BEGIN SELECT RAISE(ABORT, 'suppliers are retained; deactivate instead'); END;
CREATE TRIGGER supplier_contact_no_delete BEFORE DELETE ON supplier_contact
BEGIN SELECT RAISE(ABORT, 'supplier contacts are retained; deactivate instead'); END;

CREATE TRIGGER purchase_order_starts_as_draft BEFORE INSERT ON purchase_order
WHEN NEW.status <> 'draft'
BEGIN SELECT RAISE(ABORT, 'an order starts as a draft'); END;
CREATE TRIGGER purchase_order_transitions BEFORE UPDATE OF status ON purchase_order
WHEN NEW.status <> OLD.status AND NOT (
       (OLD.status = 'draft' AND NEW.status IN ('approved', 'cancelled'))
    OR (OLD.status = 'approved' AND NEW.status IN ('closed', 'cancelled')))
BEGIN SELECT RAISE(ABORT, 'invalid purchase order transition'); END;
CREATE TRIGGER purchase_order_frozen BEFORE UPDATE OF id, business_id, branch_id, location_id, device_id, supplier_id,
    doc_number, expected_date, note, currency, total_minor, created_by, created_at, business_date ON purchase_order
WHEN OLD.status <> 'draft'
BEGIN SELECT RAISE(ABORT, 'an approved order is immutable'); END;
CREATE TRIGGER purchase_order_ended BEFORE UPDATE ON purchase_order
WHEN OLD.status IN ('closed', 'cancelled')
BEGIN SELECT RAISE(ABORT, 'a finished order is immutable'); END;
CREATE TRIGGER purchase_order_total_matches BEFORE UPDATE OF status ON purchase_order
WHEN NEW.status = 'approved' AND COALESCE((SELECT sum(l.line_total_minor) FROM purchase_order_line l
        WHERE l.business_id = NEW.business_id AND l.order_id = NEW.id), -1) <> NEW.total_minor
BEGIN SELECT RAISE(ABORT, 'order total does not match its lines'); END;
CREATE TRIGGER purchase_order_no_delete BEFORE DELETE ON purchase_order
BEGIN SELECT RAISE(ABORT, 'orders are retained'); END;
CREATE TRIGGER purchase_order_line_insert_draft_only BEFORE INSERT ON purchase_order_line
WHEN NOT EXISTS (SELECT 1 FROM purchase_order o WHERE o.business_id = NEW.business_id AND o.id = NEW.order_id AND o.status = 'draft')
BEGIN SELECT RAISE(ABORT, 'lines of an approved order are immutable'); END;
CREATE TRIGGER purchase_order_line_no_update BEFORE UPDATE ON purchase_order_line
BEGIN SELECT RAISE(ABORT, 'order lines are replaced, not edited'); END;
CREATE TRIGGER purchase_order_line_delete_draft_only BEFORE DELETE ON purchase_order_line
WHEN NOT EXISTS (SELECT 1 FROM purchase_order o WHERE o.business_id = OLD.business_id AND o.id = OLD.order_id AND o.status = 'draft')
BEGIN SELECT RAISE(ABORT, 'lines of an approved order are immutable'); END;

CREATE TRIGGER goods_receipt_open_order_only BEFORE INSERT ON goods_receipt
WHEN NEW.order_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM purchase_order o
    WHERE o.business_id = NEW.business_id AND o.id = NEW.order_id AND o.status = 'approved'
      AND o.supplier_id = NEW.supplier_id AND o.branch_id = NEW.branch_id)
BEGIN SELECT RAISE(ABORT, 'only an approved order can be received, at its own branch'); END;
CREATE TRIGGER goods_receipt_line_same_order BEFORE INSERT ON goods_receipt_line
WHEN NEW.order_line_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM purchase_order_line l
    JOIN goods_receipt r ON r.business_id = l.business_id AND r.id = NEW.receipt_id AND r.order_id = l.order_id
    WHERE l.business_id = NEW.business_id AND l.id = NEW.order_line_id AND l.product_id = NEW.product_id)
BEGIN SELECT RAISE(ABORT, 'a delivery line must match its order'); END;
CREATE TRIGGER goods_receipt_reversal_unused_only BEFORE INSERT ON goods_receipt_reversal
WHEN EXISTS (SELECT 1 FROM goods_receipt_line_state s WHERE s.business_id = NEW.business_id AND s.receipt_id = NEW.receipt_id
             AND (s.invoiced_base > 0 OR s.returned_base > 0))
BEGIN SELECT RAISE(ABORT, 'an invoiced or returned delivery cannot be reversed'); END;

CREATE TRIGGER supplier_invoice_line_within_delivered BEFORE INSERT ON supplier_invoice_line
WHEN NEW.receipt_line_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM goods_receipt_line_state s
    JOIN supplier_invoice i ON i.business_id = s.business_id AND i.id = NEW.invoice_id
    WHERE s.business_id = NEW.business_id AND s.receipt_line_id = NEW.receipt_line_id
      AND s.supplier_id = i.supplier_id AND s.branch_id = i.branch_id
      AND s.qty_base + s.damaged_base - s.returned_uninvoiced_base - s.invoiced_base >= NEW.qty_base)
BEGIN SELECT RAISE(ABORT, 'more than was delivered cannot be invoiced'); END;
CREATE TRIGGER supplier_invoice_reversal_unsettled_only BEFORE INSERT ON supplier_invoice_reversal
WHEN NOT EXISTS (SELECT 1 FROM supplier_invoice_balance b WHERE b.business_id = NEW.business_id
                 AND b.invoice_id = NEW.invoice_id AND b.outstanding_minor = b.total_minor)
  OR EXISTS (SELECT 1 FROM supplier_invoice_line x JOIN supplier_return_line t
             ON t.business_id = x.business_id AND t.receipt_line_id = x.receipt_line_id AND t.credit_minor > 0
             WHERE x.business_id = NEW.business_id AND x.invoice_id = NEW.invoice_id)
BEGIN SELECT RAISE(ABORT, 'a settled invoice cannot be reversed'); END;

CREATE TRIGGER supplier_return_live_receipt_only BEFORE INSERT ON supplier_return
WHEN NOT EXISTS (SELECT 1 FROM goods_receipt r WHERE r.business_id = NEW.business_id AND r.id = NEW.receipt_id
                 AND r.supplier_id = NEW.supplier_id AND r.branch_id = NEW.branch_id
                 AND NOT EXISTS (SELECT 1 FROM goods_receipt_reversal v WHERE v.business_id = r.business_id AND v.receipt_id = r.id))
BEGIN SELECT RAISE(ABORT, 'only a delivery that still stands can be returned'); END;
CREATE TRIGGER supplier_return_line_within_received BEFORE INSERT ON supplier_return_line
WHEN NOT EXISTS (
    SELECT 1 FROM goods_receipt_line_state s
    JOIN supplier_return r ON r.business_id = s.business_id AND r.id = NEW.return_id AND r.receipt_id = s.receipt_id
    WHERE s.business_id = NEW.business_id AND s.receipt_line_id = NEW.receipt_line_id
      AND s.qty_base >= s.returned_base + NEW.qty_base
      AND s.invoiced_minor >= s.credited_minor + NEW.credit_minor)
BEGIN SELECT RAISE(ABORT, 'more than was received cannot be returned'); END;

CREATE TRIGGER supplier_payment_reversal_outgoing_only BEFORE INSERT ON supplier_payment_reversal
WHEN NOT EXISTS (SELECT 1 FROM supplier_payment p WHERE p.business_id = NEW.business_id AND p.id = NEW.payment_id AND p.direction = 'out')
BEGIN SELECT RAISE(ABORT, 'only a payment to a supplier can be reversed'); END;

CREATE TRIGGER supplier_allocation_from_payment BEFORE INSERT ON supplier_allocation
WHEN NEW.payment_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM supplier_payment p JOIN supplier_invoice i ON i.business_id = p.business_id AND i.id = NEW.invoice_id
    WHERE p.business_id = NEW.business_id AND p.id = NEW.payment_id AND p.direction = 'out'
      AND p.supplier_id = i.supplier_id AND p.branch_id = i.branch_id
      AND NOT EXISTS (SELECT 1 FROM supplier_payment_reversal v WHERE v.business_id = p.business_id AND v.payment_id = p.id)
      AND p.amount_minor >= NEW.amount_minor + COALESCE((SELECT sum(a.amount_minor) FROM supplier_allocation a
            WHERE a.business_id = p.business_id AND a.payment_id = p.id), 0))
BEGIN SELECT RAISE(ABORT, 'payment does not cover this allocation'); END;
CREATE TRIGGER supplier_allocation_from_credit BEFORE INSERT ON supplier_allocation
WHEN NEW.credit_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM supplier_credit_balance c
    WHERE c.business_id = NEW.business_id AND c.credit_id = NEW.credit_id AND c.available_minor >= NEW.amount_minor
      AND (NEW.invoice_id IS NULL OR EXISTS (SELECT 1 FROM supplier_invoice i WHERE i.business_id = c.business_id
              AND i.id = NEW.invoice_id AND i.supplier_id = c.supplier_id AND i.branch_id = c.branch_id))
      AND (NEW.refund_payment_id IS NULL OR EXISTS (SELECT 1 FROM supplier_payment p WHERE p.business_id = c.business_id
              AND p.id = NEW.refund_payment_id AND p.direction = 'in' AND p.supplier_id = c.supplier_id AND p.branch_id = c.branch_id)))
BEGIN SELECT RAISE(ABORT, 'credit does not cover this allocation'); END;
CREATE TRIGGER supplier_allocation_within_owed BEFORE INSERT ON supplier_allocation
WHEN NEW.invoice_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM supplier_invoice_balance b WHERE b.business_id = NEW.business_id AND b.invoice_id = NEW.invoice_id
      AND b.outstanding_minor >= NEW.amount_minor)
BEGIN SELECT RAISE(ABORT, 'more than is owed cannot be settled'); END;
CREATE TRIGGER supplier_allocation_within_refund BEFORE INSERT ON supplier_allocation
WHEN NEW.refund_payment_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM supplier_payment p WHERE p.business_id = NEW.business_id AND p.id = NEW.refund_payment_id
      AND p.amount_minor >= NEW.amount_minor + COALESCE((SELECT sum(a.amount_minor) FROM supplier_allocation a
            WHERE a.business_id = p.business_id AND a.refund_payment_id = p.id), 0))
BEGIN SELECT RAISE(ABORT, 'refund does not match its credit'); END;

CREATE TRIGGER goods_receipt_no_update BEFORE UPDATE ON goods_receipt
BEGIN SELECT RAISE(ABORT, 'goods receipt records are immutable'); END;
CREATE TRIGGER goods_receipt_no_delete BEFORE DELETE ON goods_receipt
BEGIN SELECT RAISE(ABORT, 'goods receipt records are immutable'); END;
CREATE TRIGGER goods_receipt_line_no_update BEFORE UPDATE ON goods_receipt_line
BEGIN SELECT RAISE(ABORT, 'goods receipt line records are immutable'); END;
CREATE TRIGGER goods_receipt_line_no_delete BEFORE DELETE ON goods_receipt_line
BEGIN SELECT RAISE(ABORT, 'goods receipt line records are immutable'); END;
CREATE TRIGGER goods_receipt_reversal_no_update BEFORE UPDATE ON goods_receipt_reversal
BEGIN SELECT RAISE(ABORT, 'goods receipt reversal records are immutable'); END;
CREATE TRIGGER goods_receipt_reversal_no_delete BEFORE DELETE ON goods_receipt_reversal
BEGIN SELECT RAISE(ABORT, 'goods receipt reversal records are immutable'); END;
CREATE TRIGGER supplier_invoice_no_update BEFORE UPDATE ON supplier_invoice
BEGIN SELECT RAISE(ABORT, 'supplier invoice records are immutable'); END;
CREATE TRIGGER supplier_invoice_no_delete BEFORE DELETE ON supplier_invoice
BEGIN SELECT RAISE(ABORT, 'supplier invoice records are immutable'); END;
CREATE TRIGGER supplier_invoice_line_no_update BEFORE UPDATE ON supplier_invoice_line
BEGIN SELECT RAISE(ABORT, 'supplier invoice line records are immutable'); END;
CREATE TRIGGER supplier_invoice_line_no_delete BEFORE DELETE ON supplier_invoice_line
BEGIN SELECT RAISE(ABORT, 'supplier invoice line records are immutable'); END;
CREATE TRIGGER supplier_invoice_reversal_no_update BEFORE UPDATE ON supplier_invoice_reversal
BEGIN SELECT RAISE(ABORT, 'supplier invoice reversal records are immutable'); END;
CREATE TRIGGER supplier_invoice_reversal_no_delete BEFORE DELETE ON supplier_invoice_reversal
BEGIN SELECT RAISE(ABORT, 'supplier invoice reversal records are immutable'); END;
CREATE TRIGGER supplier_return_no_update BEFORE UPDATE ON supplier_return
BEGIN SELECT RAISE(ABORT, 'supplier return records are immutable'); END;
CREATE TRIGGER supplier_return_no_delete BEFORE DELETE ON supplier_return
BEGIN SELECT RAISE(ABORT, 'supplier return records are immutable'); END;
CREATE TRIGGER supplier_return_line_no_update BEFORE UPDATE ON supplier_return_line
BEGIN SELECT RAISE(ABORT, 'supplier return line records are immutable'); END;
CREATE TRIGGER supplier_return_line_no_delete BEFORE DELETE ON supplier_return_line
BEGIN SELECT RAISE(ABORT, 'supplier return line records are immutable'); END;
CREATE TRIGGER supplier_payment_no_update BEFORE UPDATE ON supplier_payment
BEGIN SELECT RAISE(ABORT, 'supplier payment records are immutable'); END;
CREATE TRIGGER supplier_payment_no_delete BEFORE DELETE ON supplier_payment
BEGIN SELECT RAISE(ABORT, 'supplier payment records are immutable'); END;
CREATE TRIGGER supplier_payment_reversal_no_update BEFORE UPDATE ON supplier_payment_reversal
BEGIN SELECT RAISE(ABORT, 'supplier payment reversal records are immutable'); END;
CREATE TRIGGER supplier_payment_reversal_no_delete BEFORE DELETE ON supplier_payment_reversal
BEGIN SELECT RAISE(ABORT, 'supplier payment reversal records are immutable'); END;
CREATE TRIGGER supplier_credit_no_update BEFORE UPDATE ON supplier_credit
BEGIN SELECT RAISE(ABORT, 'supplier credit records are immutable'); END;
CREATE TRIGGER supplier_credit_no_delete BEFORE DELETE ON supplier_credit
BEGIN SELECT RAISE(ABORT, 'supplier credit records are immutable'); END;
CREATE TRIGGER supplier_allocation_no_update BEFORE UPDATE ON supplier_allocation
BEGIN SELECT RAISE(ABORT, 'supplier allocation records are immutable'); END;
CREATE TRIGGER supplier_allocation_no_delete BEFORE DELETE ON supplier_allocation
BEGIN SELECT RAISE(ABORT, 'supplier allocation records are immutable'); END;

-- An order fixes the meaning of its quantities and its destination too.
CREATE TRIGGER product_base_locked_by_order
BEFORE UPDATE OF base_unit_id, qty_scale ON product
WHEN (NEW.base_unit_id IS NOT OLD.base_unit_id OR NEW.qty_scale IS NOT OLD.qty_scale)
 AND EXISTS (SELECT 1 FROM purchase_order_line WHERE business_id = OLD.business_id AND product_id = OLD.id)
BEGIN SELECT RAISE(ABORT, 'base unit and precision are locked once ordered'); END;
CREATE TRIGGER location_branch_locked_by_order
BEFORE UPDATE OF branch_id ON location
WHEN NEW.branch_id IS NOT OLD.branch_id
 AND EXISTS (SELECT 1 FROM purchase_order WHERE business_id = OLD.business_id AND location_id = OLD.id)
BEGIN SELECT RAISE(ABORT, 'a location with orders cannot change branch'); END;
