-- Milestone 6: customers, sales, payments, customer balances and returns.
-- Forward-only. Do not edit after release; add a new numbered migration.
-- Money is integer minor units. Balances are always derived, never stored.

INSERT INTO permission_catalog (code, label, description, sensitive) VALUES
 ('customer.view', 'View customers', 'View customers, what they owe and their statements.', 0),
 ('customer.create', 'Add customers', 'Register a customer.', 0),
 ('customer.update', 'Edit customers', 'Edit customer details and whether they are active.', 0),
 ('customer.credit.configure', 'Set customer credit', 'Allow buying on credit and set credit limits.', 1),
 ('sale.view', 'View sales', 'View sales, their payments and returns.', 0),
 ('sale.create', 'Prepare sales', 'Create and edit sale drafts.', 0),
 ('sale.post', 'Complete sales', 'Post a sale, which issues the stock.', 0),
 ('sale.discount.override', 'Change prices and give discounts', 'Sell at a price other than the set price, or with a discount.', 1),
 ('payment.receive', 'Receive payments', 'Record money received from customers.', 0),
 ('payment.allocate', 'Use customer credit', 'Settle a sale with credit the customer already holds.', 0),
 ('payment.reverse', 'Reverse payments', 'Reverse a payment recorded by mistake.', 1),
 ('return.create', 'Record returns', 'Accept returned goods and credit their value.', 1),
 ('refund.issue', 'Issue refunds', 'Pay money back to a customer.', 1);

INSERT INTO default_role_permission (role_name, permission_code) VALUES
 ('Store Manager', 'customer.view'), ('Store Manager', 'customer.create'),
 ('Store Manager', 'customer.update'), ('Store Manager', 'sale.view'),
 ('Store Manager', 'sale.create'), ('Store Manager', 'sale.post'),
 ('Store Manager', 'sale.discount.override'), ('Store Manager', 'payment.receive'),
 ('Store Manager', 'payment.allocate'), ('Store Manager', 'return.create'),
 ('Store Manager', 'refund.issue'),
 ('Seller', 'customer.view'), ('Seller', 'customer.create'), ('Seller', 'sale.view'),
 ('Seller', 'sale.create'), ('Seller', 'sale.post'),
 ('Cashier', 'customer.view'), ('Cashier', 'sale.view'), ('Cashier', 'sale.post'),
 ('Cashier', 'payment.receive');

-- Only this milestone's codes: an owner may have removed earlier defaults.
INSERT OR IGNORE INTO role_permission (business_id, role_id, permission_code)
    SELECT r.business_id, r.id, d.permission_code
    FROM role r JOIN default_role_permission d ON d.role_name = r.name
    WHERE r.is_system = 0
      AND (d.permission_code LIKE 'customer.%' OR d.permission_code LIKE 'sale.%'
        OR d.permission_code LIKE 'payment.%' OR d.permission_code IN ('return.create', 'refund.issue'));

CREATE TABLE customer (
    id                 TEXT NOT NULL,
    business_id        TEXT NOT NULL,
    name               TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 160),
    phone              TEXT NOT NULL DEFAULT '',
    note               TEXT NOT NULL DEFAULT '',
    credit_allowed     INTEGER NOT NULL DEFAULT 0 CHECK (credit_allowed IN (0, 1)),
    credit_limit_minor INTEGER CHECK (credit_limit_minor IS NULL OR credit_limit_minor >= 0),
    is_active          INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    version            INTEGER NOT NULL DEFAULT 1,
    created_at         TEXT NOT NULL,
    updated_at         TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id) REFERENCES business (id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_customer_name ON customer (business_id, lower(name));

-- A draft is editable. Posting freezes it, numbers it and issues the stock.
CREATE TABLE sale (
    id             TEXT NOT NULL,
    business_id    TEXT NOT NULL,
    branch_id      TEXT NOT NULL,
    location_id    TEXT NOT NULL,
    device_id      TEXT NOT NULL,
    customer_id    TEXT,
    customer_name  TEXT NOT NULL DEFAULT '',
    status         TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'posted', 'discarded')),
    doc_number     TEXT,
    note           TEXT NOT NULL DEFAULT '',
    currency       TEXT NOT NULL CHECK (length(currency) = 3),
    subtotal_minor INTEGER NOT NULL CHECK (subtotal_minor >= 0),
    discount_minor INTEGER NOT NULL CHECK (discount_minor >= 0),
    total_minor    INTEGER NOT NULL CHECK (total_minor >= 0),
    version        INTEGER NOT NULL DEFAULT 1,
    created_by     TEXT NOT NULL,
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL,
    closed_by      TEXT,
    closed_at      TEXT,
    business_date  TEXT NOT NULL,
    CHECK (total_minor = subtotal_minor - discount_minor),
    CHECK ((status = 'posted') = (doc_number IS NOT NULL)),
    CHECK ((status = 'draft') = (closed_at IS NULL) AND (closed_at IS NULL) = (closed_by IS NULL)),
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, doc_number),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, location_id) REFERENCES location (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id) REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, customer_id) REFERENCES customer (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, closed_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_sale_branch_date ON sale (business_id, branch_id, business_date);
CREATE INDEX idx_sale_customer ON sale (business_id, customer_id, business_date);

CREATE TABLE sale_line (
    id               TEXT NOT NULL,
    business_id      TEXT NOT NULL,
    sale_id          TEXT NOT NULL,
    line_no          INTEGER NOT NULL CHECK (line_no > 0),
    product_id       TEXT NOT NULL,
    product_unit_id  TEXT NOT NULL,
    sku              TEXT NOT NULL,
    product_name     TEXT NOT NULL,
    unit_name        TEXT NOT NULL,
    factor_num       INTEGER NOT NULL CHECK (factor_num > 0),
    factor_den       INTEGER NOT NULL CHECK (factor_den > 0),
    entered_qty      TEXT NOT NULL,
    qty_base         INTEGER NOT NULL CHECK (qty_base > 0),
    price_id         TEXT,
    list_price_minor INTEGER CHECK (list_price_minor IS NULL OR list_price_minor >= 0),
    unit_price_minor INTEGER NOT NULL CHECK (unit_price_minor >= 0),
    gross_minor      INTEGER NOT NULL CHECK (gross_minor >= 0),
    discount_minor   INTEGER NOT NULL CHECK (discount_minor >= 0),
    line_total_minor INTEGER NOT NULL CHECK (line_total_minor >= 0),
    -- Who allowed a price or discount other than the set price.
    override_by      TEXT,
    CHECK (line_total_minor = gross_minor - discount_minor),
    CHECK (override_by IS NOT NULL OR (discount_minor = 0 AND unit_price_minor IS list_price_minor)),
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, sale_id, line_no),
    UNIQUE (business_id, sale_id, product_unit_id),
    FOREIGN KEY (business_id, sale_id) REFERENCES sale (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, product_id) REFERENCES product (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, product_unit_id) REFERENCES product_unit (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, price_id) REFERENCES price (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, override_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_sale_line_product ON sale_line (business_id, product_id);

CREATE TABLE sale_return (
    id            TEXT NOT NULL,
    business_id   TEXT NOT NULL,
    branch_id     TEXT NOT NULL,
    device_id     TEXT NOT NULL,
    sale_id       TEXT NOT NULL,
    doc_number    TEXT NOT NULL,
    reason        TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    total_minor   INTEGER NOT NULL CHECK (total_minor >= 0),
    created_by    TEXT NOT NULL,
    created_at    TEXT NOT NULL,
    business_date TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, doc_number),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id) REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, sale_id) REFERENCES sale (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_sale_return_sale ON sale_return (business_id, sale_id);

CREATE TABLE sale_return_line (
    id           TEXT NOT NULL,
    business_id  TEXT NOT NULL,
    return_id    TEXT NOT NULL,
    sale_line_id TEXT NOT NULL,
    entered_qty  TEXT NOT NULL,
    qty_base     INTEGER NOT NULL CHECK (qty_base > 0),
    disposition  TEXT NOT NULL CHECK (disposition IN ('restock', 'damaged')),
    note         TEXT NOT NULL DEFAULT '',
    value_minor  INTEGER NOT NULL CHECK (value_minor >= 0),
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, return_id, sale_line_id, disposition),
    FOREIGN KEY (business_id, return_id) REFERENCES sale_return (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, sale_line_id) REFERENCES sale_line (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_sale_return_line_sale_line ON sale_return_line (business_id, sale_line_id);

-- Money in from a customer, or out as a refund.
CREATE TABLE payment (
    id             TEXT NOT NULL,
    business_id    TEXT NOT NULL,
    branch_id      TEXT NOT NULL,
    device_id      TEXT NOT NULL,
    customer_id    TEXT,
    direction      TEXT NOT NULL CHECK (direction IN ('in', 'out')),
    doc_number     TEXT NOT NULL,
    method         TEXT NOT NULL CHECK (method IN ('cash', 'bank', 'mobile_money')),
    reference      TEXT NOT NULL DEFAULT '',
    note           TEXT NOT NULL DEFAULT '',
    currency       TEXT NOT NULL CHECK (length(currency) = 3),
    amount_minor   INTEGER NOT NULL CHECK (amount_minor > 0),
    sale_return_id TEXT,
    created_by     TEXT NOT NULL,
    created_at     TEXT NOT NULL,
    business_date  TEXT NOT NULL,
    CHECK (direction = 'out' OR sale_return_id IS NULL),
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, doc_number),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id) REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, customer_id) REFERENCES customer (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, sale_return_id) REFERENCES sale_return (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_payment_customer ON payment (business_id, customer_id, business_date);
CREATE INDEX idx_payment_reference ON payment (business_id, method, lower(reference)) WHERE reference <> '';

CREATE TABLE payment_reversal (
    id            TEXT NOT NULL,
    business_id   TEXT NOT NULL,
    payment_id    TEXT NOT NULL,
    reason        TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    created_by    TEXT NOT NULL,
    created_at    TEXT NOT NULL,
    business_date TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, payment_id),
    FOREIGN KEY (business_id, payment_id) REFERENCES payment (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;

-- The value of a return: it settles the sale first, and any rest is credit.
CREATE TABLE customer_credit (
    id             TEXT NOT NULL,
    business_id    TEXT NOT NULL,
    branch_id      TEXT NOT NULL,
    customer_id    TEXT,
    sale_return_id TEXT NOT NULL,
    amount_minor   INTEGER NOT NULL CHECK (amount_minor > 0),
    created_at     TEXT NOT NULL,
    business_date  TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, sale_return_id),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, customer_id) REFERENCES customer (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, sale_return_id) REFERENCES sale_return (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_customer_credit_customer ON customer_credit (business_id, customer_id);

-- What each payment or credit was used for.
CREATE TABLE allocation (
    id                TEXT NOT NULL,
    business_id       TEXT NOT NULL,
    payment_id        TEXT,
    credit_id         TEXT,
    sale_id           TEXT,
    refund_payment_id TEXT,
    amount_minor      INTEGER NOT NULL CHECK (amount_minor > 0),
    created_by        TEXT NOT NULL,
    created_at        TEXT NOT NULL,
    CHECK ((payment_id IS NULL) <> (credit_id IS NULL)),
    CHECK ((sale_id IS NULL) <> (refund_payment_id IS NULL)),
    CHECK (refund_payment_id IS NULL OR credit_id IS NOT NULL),
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id, payment_id) REFERENCES payment (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, credit_id) REFERENCES customer_credit (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, sale_id) REFERENCES sale (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, refund_payment_id) REFERENCES payment (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_allocation_sale ON allocation (business_id, sale_id);
CREATE INDEX idx_allocation_payment ON allocation (business_id, payment_id);
CREATE INDEX idx_allocation_credit ON allocation (business_id, credit_id);
CREATE INDEX idx_allocation_refund ON allocation (business_id, refund_payment_id);

-- The one definition of what a posted sale still owes. Reversed payments do not count.
CREATE VIEW sale_balance AS
    SELECT s.business_id, s.id AS sale_id, s.branch_id, s.customer_id, s.total_minor,
           s.total_minor - COALESCE((
               SELECT sum(a.amount_minor) FROM allocation a
               WHERE a.business_id = s.business_id AND a.sale_id = s.id
                 AND NOT EXISTS (SELECT 1 FROM payment_reversal v
                                 WHERE v.business_id = a.business_id AND v.payment_id = a.payment_id)
           ), 0) AS outstanding_minor
    FROM sale s WHERE s.status = 'posted';

CREATE VIEW customer_credit_balance AS
    SELECT c.business_id, c.id AS credit_id, c.branch_id, c.customer_id, c.created_at,
           c.amount_minor - COALESCE((
               SELECT sum(a.amount_minor) FROM allocation a
               WHERE a.business_id = c.business_id AND a.credit_id = c.id
           ), 0) AS available_minor
    FROM customer_credit c;

CREATE TRIGGER customer_no_delete BEFORE DELETE ON customer
BEGIN SELECT RAISE(ABORT, 'customers are retained; deactivate instead'); END;

CREATE TRIGGER sale_starts_as_draft BEFORE INSERT ON sale
WHEN NEW.status <> 'draft'
BEGIN SELECT RAISE(ABORT, 'a sale starts as a draft'); END;
CREATE TRIGGER sale_closed_immutable BEFORE UPDATE ON sale
WHEN OLD.status <> 'draft'
BEGIN SELECT RAISE(ABORT, 'a posted or discarded sale is immutable'); END;
CREATE TRIGGER sale_no_delete BEFORE DELETE ON sale
BEGIN SELECT RAISE(ABORT, 'sales are retained'); END;
CREATE TRIGGER sale_posts_with_matching_totals BEFORE UPDATE OF status ON sale
WHEN NEW.status = 'posted' AND COALESCE((
    SELECT sum(l.gross_minor) <> NEW.subtotal_minor OR sum(l.discount_minor) <> NEW.discount_minor
    FROM sale_line l WHERE l.business_id = NEW.business_id AND l.sale_id = NEW.id), 1)
BEGIN SELECT RAISE(ABORT, 'sale totals do not match its lines'); END;

CREATE TRIGGER sale_line_insert_draft_only BEFORE INSERT ON sale_line
WHEN NOT EXISTS (SELECT 1 FROM sale s WHERE s.business_id = NEW.business_id AND s.id = NEW.sale_id AND s.status = 'draft')
BEGIN SELECT RAISE(ABORT, 'lines of a posted sale are immutable'); END;
CREATE TRIGGER sale_line_no_update BEFORE UPDATE ON sale_line
BEGIN SELECT RAISE(ABORT, 'sale lines are replaced, not edited'); END;
CREATE TRIGGER sale_line_delete_draft_only BEFORE DELETE ON sale_line
WHEN NOT EXISTS (SELECT 1 FROM sale s WHERE s.business_id = OLD.business_id AND s.id = OLD.sale_id AND s.status = 'draft')
BEGIN SELECT RAISE(ABORT, 'lines of a posted sale are immutable'); END;

CREATE TRIGGER sale_return_posted_sale_only BEFORE INSERT ON sale_return
WHEN NOT EXISTS (SELECT 1 FROM sale s WHERE s.business_id = NEW.business_id AND s.id = NEW.sale_id
                 AND s.status = 'posted' AND s.branch_id = NEW.branch_id)
BEGIN SELECT RAISE(ABORT, 'only a posted sale can be returned, at its own branch'); END;
CREATE TRIGGER sale_return_line_within_sold BEFORE INSERT ON sale_return_line
WHEN NOT EXISTS (
    SELECT 1 FROM sale_line l
    JOIN sale_return r ON r.business_id = NEW.business_id AND r.id = NEW.return_id AND r.sale_id = l.sale_id
    WHERE l.business_id = NEW.business_id AND l.id = NEW.sale_line_id
      AND l.qty_base >= NEW.qty_base + COALESCE((SELECT sum(x.qty_base) FROM sale_return_line x
            WHERE x.business_id = NEW.business_id AND x.sale_line_id = NEW.sale_line_id), 0)
      AND l.line_total_minor >= NEW.value_minor + COALESCE((SELECT sum(x.value_minor) FROM sale_return_line x
            WHERE x.business_id = NEW.business_id AND x.sale_line_id = NEW.sale_line_id), 0))
BEGIN SELECT RAISE(ABORT, 'more than was sold cannot be returned'); END;

CREATE TRIGGER payment_reversal_incoming_only BEFORE INSERT ON payment_reversal
WHEN NOT EXISTS (SELECT 1 FROM payment p WHERE p.business_id = NEW.business_id AND p.id = NEW.payment_id AND p.direction = 'in')
BEGIN SELECT RAISE(ABORT, 'only a received payment can be reversed'); END;

-- The database refuses to settle more than is owed or more than was paid.
CREATE TRIGGER allocation_from_payment BEFORE INSERT ON allocation
WHEN NEW.payment_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM payment p JOIN sale s ON s.business_id = p.business_id AND s.id = NEW.sale_id
    WHERE p.business_id = NEW.business_id AND p.id = NEW.payment_id AND p.direction = 'in'
      AND p.customer_id IS s.customer_id AND p.branch_id = s.branch_id
      AND NOT EXISTS (SELECT 1 FROM payment_reversal v WHERE v.business_id = p.business_id AND v.payment_id = p.id)
      AND p.amount_minor >= NEW.amount_minor + COALESCE((SELECT sum(a.amount_minor) FROM allocation a
            WHERE a.business_id = p.business_id AND a.payment_id = p.id), 0))
BEGIN SELECT RAISE(ABORT, 'payment does not cover this allocation'); END;
CREATE TRIGGER allocation_from_credit BEFORE INSERT ON allocation
WHEN NEW.credit_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM customer_credit_balance c
    WHERE c.business_id = NEW.business_id AND c.credit_id = NEW.credit_id AND c.available_minor >= NEW.amount_minor
      AND (NEW.sale_id IS NULL OR EXISTS (SELECT 1 FROM sale s WHERE s.business_id = c.business_id AND s.id = NEW.sale_id
              AND s.customer_id IS c.customer_id AND s.branch_id = c.branch_id))
      AND (NEW.refund_payment_id IS NULL OR EXISTS (SELECT 1 FROM payment p WHERE p.business_id = c.business_id
              AND p.id = NEW.refund_payment_id AND p.direction = 'out' AND p.customer_id IS c.customer_id AND p.branch_id = c.branch_id)))
BEGIN SELECT RAISE(ABORT, 'credit does not cover this allocation'); END;
CREATE TRIGGER allocation_within_owed BEFORE INSERT ON allocation
WHEN NEW.sale_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM sale_balance b WHERE b.business_id = NEW.business_id AND b.sale_id = NEW.sale_id
      AND b.outstanding_minor >= NEW.amount_minor)
BEGIN SELECT RAISE(ABORT, 'more than is owed cannot be settled'); END;
CREATE TRIGGER allocation_within_refund BEFORE INSERT ON allocation
WHEN NEW.refund_payment_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM payment p WHERE p.business_id = NEW.business_id AND p.id = NEW.refund_payment_id
      AND p.amount_minor >= NEW.amount_minor + COALESCE((SELECT sum(a.amount_minor) FROM allocation a
            WHERE a.business_id = p.business_id AND a.refund_payment_id = p.id), 0))
BEGIN SELECT RAISE(ABORT, 'refund does not match its credit'); END;

CREATE TRIGGER sale_return_no_update BEFORE UPDATE ON sale_return
BEGIN SELECT RAISE(ABORT, 'returns are immutable'); END;
CREATE TRIGGER sale_return_no_delete BEFORE DELETE ON sale_return
BEGIN SELECT RAISE(ABORT, 'returns are immutable'); END;
CREATE TRIGGER sale_return_line_no_update BEFORE UPDATE ON sale_return_line
BEGIN SELECT RAISE(ABORT, 'returns are immutable'); END;
CREATE TRIGGER sale_return_line_no_delete BEFORE DELETE ON sale_return_line
BEGIN SELECT RAISE(ABORT, 'returns are immutable'); END;
CREATE TRIGGER payment_no_update BEFORE UPDATE ON payment
BEGIN SELECT RAISE(ABORT, 'payments are immutable'); END;
CREATE TRIGGER payment_no_delete BEFORE DELETE ON payment
BEGIN SELECT RAISE(ABORT, 'payments are immutable'); END;
CREATE TRIGGER payment_reversal_no_update BEFORE UPDATE ON payment_reversal
BEGIN SELECT RAISE(ABORT, 'payment reversals are immutable'); END;
CREATE TRIGGER payment_reversal_no_delete BEFORE DELETE ON payment_reversal
BEGIN SELECT RAISE(ABORT, 'payment reversals are immutable'); END;
CREATE TRIGGER customer_credit_no_update BEFORE UPDATE ON customer_credit
BEGIN SELECT RAISE(ABORT, 'customer credits are immutable'); END;
CREATE TRIGGER customer_credit_no_delete BEFORE DELETE ON customer_credit
BEGIN SELECT RAISE(ABORT, 'customer credits are immutable'); END;
CREATE TRIGGER allocation_no_update BEFORE UPDATE ON allocation
BEGIN SELECT RAISE(ABORT, 'allocations are immutable'); END;
CREATE TRIGGER allocation_no_delete BEFORE DELETE ON allocation
BEGIN SELECT RAISE(ABORT, 'allocations are immutable'); END;
