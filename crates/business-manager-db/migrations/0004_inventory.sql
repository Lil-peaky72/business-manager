-- Milestone 5: product catalogue, units, wholesale prices, locations and the stock ledger.
-- Forward-only. Do not edit after release; add a new numbered migration.
-- Quantities are integers in the product's base unit times 10^qty_scale.
-- Money is integer minor units. Nothing here uses floating point.

INSERT INTO permission_catalog (code, label, description, sensitive) VALUES
 ('branch.create', 'Create branches', 'Add a branch to the business.', 1),
 ('product.view', 'View products', 'View products, categories and units.', 0),
 ('product.create', 'Create products', 'Add products to the catalogue.', 0),
 ('product.update', 'Edit products and units', 'Edit product details, units and conversions.', 1),
 ('product.deactivate', 'Activate or deactivate products', 'Change whether a product is in use.', 1),
 ('category.manage', 'Manage categories', 'Create, edit and deactivate categories.', 0),
 ('price.view', 'View prices', 'View current prices and price history.', 0),
 ('price.update', 'Change prices', 'Set and cancel wholesale prices.', 1),
 ('warehouse.view', 'View locations', 'View warehouses and stock locations.', 0),
 ('warehouse.manage', 'Manage locations', 'Create, edit and deactivate locations.', 1),
 ('stock.view', 'View stock', 'View balances and movement history.', 0),
 ('stock.opening', 'Record opening stock', 'Record the starting quantity of a product at a location.', 1),
 ('stock.receive', 'Receive stock', 'Record goods received into a location.', 0),
 ('stock.transfer', 'Transfer stock', 'Dispatch and receive transfers between locations.', 0),
 ('stock.count', 'Count stock', 'Submit physical stock counts.', 0),
 ('stock.adjust.create', 'Request stock adjustments', 'Request a stock adjustment for approval.', 0),
 ('stock.adjust.approve', 'Approve adjustments and counts', 'Approve or reject adjustments and counts made by others.', 1),
 ('stock.reverse', 'Reverse stock entries', 'Reverse a posted stock entry.', 1);

-- Starting permissions for the seeded staff roles. Registration reads this table
-- too, so new and upgraded businesses get the same defaults.
CREATE TABLE default_role_permission (
    role_name       TEXT NOT NULL,
    permission_code TEXT NOT NULL REFERENCES permission_catalog (code),
    PRIMARY KEY (role_name, permission_code)
) STRICT;

INSERT INTO default_role_permission (role_name, permission_code) VALUES
 ('Store Manager', 'product.view'), ('Store Manager', 'product.create'),
 ('Store Manager', 'product.update'), ('Store Manager', 'product.deactivate'),
 ('Store Manager', 'category.manage'), ('Store Manager', 'price.view'),
 ('Store Manager', 'price.update'), ('Store Manager', 'warehouse.view'),
 ('Store Manager', 'warehouse.manage'), ('Store Manager', 'stock.view'),
 ('Store Manager', 'stock.receive'), ('Store Manager', 'stock.transfer'),
 ('Store Manager', 'stock.count'), ('Store Manager', 'stock.adjust.create'),
 ('Store Manager', 'stock.adjust.approve'),
 ('Inventory Clerk', 'product.view'), ('Inventory Clerk', 'warehouse.view'),
 ('Inventory Clerk', 'stock.view'), ('Inventory Clerk', 'stock.receive'),
 ('Inventory Clerk', 'stock.transfer'), ('Inventory Clerk', 'stock.count'),
 ('Inventory Clerk', 'stock.adjust.create'),
 ('Seller', 'product.view'), ('Seller', 'price.view'), ('Seller', 'stock.view'),
 ('Cashier', 'product.view'), ('Cashier', 'price.view');

INSERT OR IGNORE INTO role_permission (business_id, role_id, permission_code)
    SELECT r.business_id, r.id, d.permission_code
    FROM role r JOIN default_role_permission d ON d.role_name = r.name
    WHERE r.is_system = 0;

CREATE TABLE unit (
    id          TEXT NOT NULL,
    business_id TEXT NOT NULL,
    name        TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 40),
    symbol      TEXT NOT NULL CHECK (length(trim(symbol)) BETWEEN 1 AND 12),
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id) REFERENCES business (id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX idx_unit_name ON unit (business_id, lower(name));

CREATE TABLE category (
    id          TEXT NOT NULL,
    business_id TEXT NOT NULL,
    name        TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 80),
    parent_id   TEXT CHECK (parent_id IS NULL OR parent_id <> id),
    is_active   INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    version     INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id) REFERENCES business (id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, parent_id) REFERENCES category (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX idx_category_root_name
    ON category (business_id, lower(name)) WHERE parent_id IS NULL;
CREATE UNIQUE INDEX idx_category_child_name
    ON category (business_id, parent_id, lower(name)) WHERE parent_id IS NOT NULL;

CREATE TABLE product (
    id           TEXT NOT NULL,
    business_id  TEXT NOT NULL,
    sku          TEXT NOT NULL CHECK (length(trim(sku)) BETWEEN 1 AND 40),
    name         TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 160),
    description  TEXT NOT NULL DEFAULT '' CHECK (length(description) <= 1000),
    category_id  TEXT,
    base_unit_id TEXT NOT NULL,
    qty_scale    INTEGER NOT NULL CHECK (qty_scale BETWEEN 0 AND 6),
    stock_policy TEXT NOT NULL DEFAULT 'block_negative' CHECK (stock_policy IN ('block_negative')),
    is_active    INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    version      INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id) REFERENCES business (id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, category_id) REFERENCES category (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, base_unit_id) REFERENCES unit (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX idx_product_sku ON product (business_id, lower(sku));
CREATE INDEX idx_product_name ON product (business_id, lower(name));
CREATE INDEX idx_product_category ON product (business_id, category_id);

-- One row per unit a product can be handled in. 1 unit = factor_num / factor_den base units.
CREATE TABLE product_unit (
    id           TEXT NOT NULL,
    business_id  TEXT NOT NULL,
    product_id   TEXT NOT NULL,
    unit_id      TEXT NOT NULL,
    factor_num   INTEGER NOT NULL CHECK (factor_num > 0),
    factor_den   INTEGER NOT NULL CHECK (factor_den > 0),
    for_sale     INTEGER NOT NULL CHECK (for_sale IN (0, 1)),
    for_purchase INTEGER NOT NULL CHECK (for_purchase IN (0, 1)),
    is_base      INTEGER NOT NULL DEFAULT 0 CHECK (is_base IN (0, 1)),
    is_active    INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    created_at   TEXT NOT NULL,
    retired_at   TEXT,
    CHECK (is_base = 0 OR (factor_num = 1 AND factor_den = 1)),
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id, product_id) REFERENCES product (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, unit_id) REFERENCES unit (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX idx_product_unit_active
    ON product_unit (business_id, product_id, unit_id) WHERE is_active = 1;
CREATE UNIQUE INDEX idx_product_unit_base
    ON product_unit (business_id, product_id) WHERE is_active = 1 AND is_base = 1;

CREATE TABLE price (
    id               TEXT NOT NULL,
    business_id      TEXT NOT NULL,
    product_unit_id  TEXT NOT NULL,
    min_qty_base     INTEGER NOT NULL CHECK (min_qty_base > 0),
    unit_price_minor INTEGER NOT NULL CHECK (unit_price_minor >= 0),
    currency         TEXT NOT NULL CHECK (length(currency) = 3),
    valid_from       TEXT NOT NULL CHECK (valid_from GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    valid_to         TEXT CHECK (valid_to IS NULL OR valid_to GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    status           TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'cancelled')),
    created_by       TEXT NOT NULL,
    created_at       TEXT NOT NULL,
    cancelled_by     TEXT,
    cancelled_at     TEXT,
    cancel_reason    TEXT,
    CHECK (valid_to IS NULL OR valid_to >= valid_from),
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id, product_unit_id) REFERENCES product_unit (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, cancelled_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_price_lookup ON price (business_id, product_unit_id, min_qty_base, valid_from);

CREATE TABLE location (
    id          TEXT NOT NULL,
    business_id TEXT NOT NULL,
    branch_id   TEXT NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('warehouse', 'shopfloor')),
    name        TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 80),
    address     TEXT NOT NULL DEFAULT '' CHECK (length(address) <= 240),
    notes       TEXT NOT NULL DEFAULT '' CHECK (length(notes) <= 500),
    is_active   INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    version     INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX idx_location_name ON location (business_id, branch_id, lower(name));

-- Opening stock, receipts, adjustments and counts. Adjustments and counts can
-- wait for approval; nothing reaches the ledger until a document is posted.
CREATE TABLE stock_document (
    id              TEXT NOT NULL,
    business_id     TEXT NOT NULL,
    branch_id       TEXT NOT NULL,
    location_id     TEXT NOT NULL,
    device_id       TEXT NOT NULL,
    doc_type        TEXT NOT NULL CHECK (doc_type IN ('opening', 'receipt', 'adjustment', 'count')),
    doc_number      TEXT NOT NULL,
    status          TEXT NOT NULL CHECK (status IN ('pending', 'posted', 'rejected', 'reversed')),
    supplier_name   TEXT NOT NULL DEFAULT '',
    reference       TEXT NOT NULL DEFAULT '',
    reason          TEXT NOT NULL DEFAULT '',
    created_by      TEXT NOT NULL,
    created_at      TEXT NOT NULL,
    business_date   TEXT NOT NULL,
    decided_by      TEXT,
    decided_at      TEXT,
    decision_note   TEXT,
    reversed_by     TEXT,
    reversed_at     TEXT,
    reversal_reason TEXT,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, doc_number),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, location_id) REFERENCES location (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id) REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, decided_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, reversed_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_stock_document_location
    ON stock_document (business_id, location_id, status, created_at);

CREATE TABLE stock_document_line (
    id              TEXT NOT NULL,
    business_id     TEXT NOT NULL,
    document_id     TEXT NOT NULL,
    line_no         INTEGER NOT NULL CHECK (line_no > 0),
    product_id      TEXT NOT NULL,
    product_unit_id TEXT NOT NULL,
    unit_name       TEXT NOT NULL,
    factor_num      INTEGER NOT NULL CHECK (factor_num > 0),
    factor_den      INTEGER NOT NULL CHECK (factor_den > 0),
    entered_qty     TEXT NOT NULL,
    qty_base        INTEGER NOT NULL,
    expected_base   INTEGER,
    counted_base    INTEGER,
    unit_cost_minor INTEGER CHECK (unit_cost_minor IS NULL OR unit_cost_minor >= 0),
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, document_id, line_no),
    FOREIGN KEY (business_id, document_id) REFERENCES stock_document (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, product_id) REFERENCES product (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, product_unit_id) REFERENCES product_unit (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_stock_document_line_product ON stock_document_line (business_id, product_id);

CREATE TABLE stock_transfer (
    id               TEXT NOT NULL,
    business_id      TEXT NOT NULL,
    from_location_id TEXT NOT NULL,
    to_location_id   TEXT NOT NULL,
    device_id        TEXT NOT NULL,
    doc_number       TEXT NOT NULL,
    status           TEXT NOT NULL CHECK (status IN ('in_transit', 'completed', 'cancelled')),
    reason           TEXT NOT NULL DEFAULT '',
    reference        TEXT NOT NULL DEFAULT '',
    created_by       TEXT NOT NULL,
    created_at       TEXT NOT NULL,
    business_date    TEXT NOT NULL,
    cancelled_by     TEXT,
    cancelled_at     TEXT,
    cancel_reason    TEXT,
    CHECK (from_location_id <> to_location_id),
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, doc_number),
    FOREIGN KEY (business_id, from_location_id) REFERENCES location (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, to_location_id) REFERENCES location (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id) REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, created_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, cancelled_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;

CREATE TABLE stock_transfer_line (
    id              TEXT NOT NULL,
    business_id     TEXT NOT NULL,
    transfer_id     TEXT NOT NULL,
    line_no         INTEGER NOT NULL CHECK (line_no > 0),
    product_id      TEXT NOT NULL,
    product_unit_id TEXT NOT NULL,
    unit_name       TEXT NOT NULL,
    factor_num      INTEGER NOT NULL CHECK (factor_num > 0),
    factor_den      INTEGER NOT NULL CHECK (factor_den > 0),
    entered_qty     TEXT NOT NULL,
    qty_base        INTEGER NOT NULL CHECK (qty_base > 0),
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, transfer_id, line_no),
    FOREIGN KEY (business_id, transfer_id) REFERENCES stock_transfer (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, product_id) REFERENCES product (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, product_unit_id) REFERENCES product_unit (business_id, id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_stock_transfer_line_product ON stock_transfer_line (business_id, product_id);

-- Receiving is a separate, append-only event from dispatch.
CREATE TABLE stock_transfer_receipt (
    id            TEXT NOT NULL,
    business_id   TEXT NOT NULL,
    transfer_id   TEXT NOT NULL,
    received_by   TEXT NOT NULL,
    received_at   TEXT NOT NULL,
    business_date TEXT NOT NULL,
    note          TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id, transfer_id) REFERENCES stock_transfer (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, received_by) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;

CREATE TABLE stock_transfer_receipt_line (
    id                 TEXT NOT NULL,
    business_id        TEXT NOT NULL,
    receipt_id         TEXT NOT NULL,
    transfer_line_id   TEXT NOT NULL,
    received_base      INTEGER NOT NULL CHECK (received_base >= 0),
    damaged_base       INTEGER NOT NULL CHECK (damaged_base >= 0),
    short_base         INTEGER NOT NULL CHECK (short_base >= 0),
    discrepancy_reason TEXT NOT NULL DEFAULT '',
    CHECK (received_base + damaged_base + short_base > 0),
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id, receipt_id) REFERENCES stock_transfer_receipt (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, transfer_line_id) REFERENCES stock_transfer_line (business_id, id) ON DELETE RESTRICT
) STRICT;

-- The authoritative, append-only stock ledger.
CREATE TABLE stock_movement (
    id             TEXT NOT NULL,
    business_id    TEXT NOT NULL,
    branch_id      TEXT NOT NULL,
    location_id    TEXT NOT NULL,
    device_id      TEXT NOT NULL,
    product_id     TEXT NOT NULL,
    qty_base       INTEGER NOT NULL CHECK (qty_base <> 0),
    movement_type  TEXT NOT NULL CHECK (movement_type IN
        ('opening', 'receipt', 'sale', 'sale_return', 'supplier_return',
         'transfer_out', 'transfer_in', 'adjustment', 'reversal')),
    source_type    TEXT NOT NULL,
    source_id      TEXT NOT NULL,
    source_line_id TEXT NOT NULL,
    reverses_id    TEXT,
    actor_user_id  TEXT NOT NULL,
    occurred_at    TEXT NOT NULL,
    business_date  TEXT NOT NULL,
    CHECK ((movement_type = 'reversal') = (reverses_id IS NOT NULL)),
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id, branch_id) REFERENCES branch (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, location_id) REFERENCES location (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, device_id) REFERENCES device (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, product_id) REFERENCES product (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, reverses_id) REFERENCES stock_movement (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, actor_user_id) REFERENCES app_user (business_id, id) ON DELETE RESTRICT
) STRICT;
-- The same source line can never be posted twice, and a movement is reversed once.
CREATE UNIQUE INDEX idx_stock_movement_source
    ON stock_movement (business_id, source_type, source_line_id, movement_type, location_id);
CREATE UNIQUE INDEX idx_stock_movement_reverses
    ON stock_movement (business_id, reverses_id) WHERE reverses_id IS NOT NULL;
CREATE INDEX idx_stock_movement_history
    ON stock_movement (business_id, location_id, product_id, occurred_at);
CREATE INDEX idx_stock_movement_product ON stock_movement (business_id, product_id, occurred_at);

-- A projection of the ledger, rebuildable from it at any time.
CREATE TABLE stock_balance (
    business_id      TEXT NOT NULL,
    location_id      TEXT NOT NULL,
    product_id       TEXT NOT NULL,
    on_hand_base     INTEGER NOT NULL,
    last_movement_id TEXT NOT NULL,
    PRIMARY KEY (business_id, location_id, product_id),
    FOREIGN KEY (business_id, location_id) REFERENCES location (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, product_id) REFERENCES product (business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, last_movement_id) REFERENCES stock_movement (business_id, id) ON DELETE RESTRICT
) STRICT;

CREATE INDEX idx_audit_time ON audit_log (business_id, occurred_at);

-- Master data is deactivated, never deleted.
CREATE TRIGGER unit_no_delete BEFORE DELETE ON unit
BEGIN SELECT RAISE(ABORT, 'units are retained'); END;
CREATE TRIGGER category_no_delete BEFORE DELETE ON category
BEGIN SELECT RAISE(ABORT, 'categories are retained; deactivate instead'); END;
CREATE TRIGGER product_no_delete BEFORE DELETE ON product
BEGIN SELECT RAISE(ABORT, 'products are retained; deactivate instead'); END;
CREATE TRIGGER product_unit_no_delete BEFORE DELETE ON product_unit
BEGIN SELECT RAISE(ABORT, 'product units are retained; retire instead'); END;
CREATE TRIGGER location_no_delete BEFORE DELETE ON location
BEGIN SELECT RAISE(ABORT, 'locations are retained; deactivate instead'); END;
CREATE TRIGGER price_no_delete BEFORE DELETE ON price
BEGIN SELECT RAISE(ABORT, 'price history is retained'); END;

CREATE TRIGGER product_base_locked
BEFORE UPDATE OF base_unit_id, qty_scale ON product
WHEN (NEW.base_unit_id IS NOT OLD.base_unit_id OR NEW.qty_scale IS NOT OLD.qty_scale)
 AND (EXISTS (SELECT 1 FROM stock_movement WHERE business_id = OLD.business_id AND product_id = OLD.id)
   OR EXISTS (SELECT 1 FROM stock_document_line WHERE business_id = OLD.business_id AND product_id = OLD.id)
   OR EXISTS (SELECT 1 FROM stock_transfer_line WHERE business_id = OLD.business_id AND product_id = OLD.id))
BEGIN SELECT RAISE(ABORT, 'base unit and precision are locked once stock is recorded'); END;

CREATE TRIGGER product_unit_meaning_immutable
BEFORE UPDATE OF id, business_id, product_id, unit_id, factor_num, factor_den, is_base ON product_unit
BEGIN SELECT RAISE(ABORT, 'a conversion is never edited; retire it and add a new one'); END;

CREATE TRIGGER price_meaning_immutable
BEFORE UPDATE OF id, business_id, product_unit_id, min_qty_base, unit_price_minor, currency,
                 valid_from, created_by, created_at ON price
BEGIN SELECT RAISE(ABORT, 'a price is never edited; set a new one'); END;

CREATE TRIGGER price_no_overlap_insert
BEFORE INSERT ON price
WHEN NEW.status = 'active' AND EXISTS (
    SELECT 1 FROM price p
    WHERE p.business_id = NEW.business_id AND p.product_unit_id = NEW.product_unit_id
      AND p.min_qty_base = NEW.min_qty_base AND p.status = 'active'
      AND p.valid_from <= COALESCE(NEW.valid_to, '9999-12-31')
      AND COALESCE(p.valid_to, '9999-12-31') >= NEW.valid_from)
BEGIN SELECT RAISE(ABORT, 'price periods overlap'); END;

CREATE TRIGGER price_no_overlap_update
BEFORE UPDATE OF valid_to, status ON price
WHEN NEW.status = 'active' AND EXISTS (
    SELECT 1 FROM price p
    WHERE p.business_id = NEW.business_id AND p.product_unit_id = NEW.product_unit_id
      AND p.min_qty_base = NEW.min_qty_base AND p.status = 'active' AND p.id <> NEW.id
      AND p.valid_from <= COALESCE(NEW.valid_to, '9999-12-31')
      AND COALESCE(p.valid_to, '9999-12-31') >= NEW.valid_from)
BEGIN SELECT RAISE(ABORT, 'price periods overlap'); END;

CREATE TRIGGER location_branch_locked
BEFORE UPDATE OF branch_id ON location
WHEN NEW.branch_id IS NOT OLD.branch_id
 AND (EXISTS (SELECT 1 FROM stock_document WHERE business_id = OLD.business_id AND location_id = OLD.id)
   OR EXISTS (SELECT 1 FROM stock_movement WHERE business_id = OLD.business_id AND location_id = OLD.id)
   OR EXISTS (SELECT 1 FROM stock_transfer WHERE business_id = OLD.business_id
              AND (from_location_id = OLD.id OR to_location_id = OLD.id)))
BEGIN SELECT RAISE(ABORT, 'a location with stock history cannot change branch'); END;

CREATE TRIGGER stock_document_content_immutable
BEFORE UPDATE OF id, business_id, branch_id, location_id, device_id, doc_type, doc_number,
                 supplier_name, reference, reason, created_by, created_at, business_date ON stock_document
BEGIN SELECT RAISE(ABORT, 'stock documents are immutable'); END;
CREATE TRIGGER stock_document_transitions
BEFORE UPDATE OF status ON stock_document
WHEN NOT ((OLD.status = 'pending' AND NEW.status IN ('posted', 'rejected'))
       OR (OLD.status = 'posted' AND NEW.status = 'reversed'))
BEGIN SELECT RAISE(ABORT, 'invalid stock document transition'); END;
CREATE TRIGGER stock_document_decision_once
BEFORE UPDATE OF decided_by, decided_at, decision_note ON stock_document
WHEN OLD.status <> 'pending'
BEGIN SELECT RAISE(ABORT, 'a decision is recorded once'); END;
CREATE TRIGGER stock_document_reversal_once
BEFORE UPDATE OF reversed_by, reversed_at, reversal_reason ON stock_document
WHEN OLD.status <> 'posted'
BEGIN SELECT RAISE(ABORT, 'a reversal is recorded once'); END;
CREATE TRIGGER stock_document_no_delete BEFORE DELETE ON stock_document
BEGIN SELECT RAISE(ABORT, 'stock documents are retained'); END;

CREATE TRIGGER stock_document_line_no_update BEFORE UPDATE ON stock_document_line
BEGIN SELECT RAISE(ABORT, 'stock document lines are immutable'); END;
CREATE TRIGGER stock_document_line_no_delete BEFORE DELETE ON stock_document_line
BEGIN SELECT RAISE(ABORT, 'stock document lines are immutable'); END;

CREATE TRIGGER stock_transfer_content_immutable
BEFORE UPDATE OF id, business_id, from_location_id, to_location_id, device_id, doc_number, reason,
                 reference, created_by, created_at, business_date ON stock_transfer
BEGIN SELECT RAISE(ABORT, 'transfers are immutable'); END;
CREATE TRIGGER stock_transfer_transitions
BEFORE UPDATE OF status ON stock_transfer
WHEN OLD.status <> 'in_transit'
BEGIN SELECT RAISE(ABORT, 'a finished transfer cannot change'); END;
CREATE TRIGGER stock_transfer_no_delete BEFORE DELETE ON stock_transfer
BEGIN SELECT RAISE(ABORT, 'transfers are retained'); END;
CREATE TRIGGER stock_transfer_line_no_update BEFORE UPDATE ON stock_transfer_line
BEGIN SELECT RAISE(ABORT, 'transfer lines are immutable'); END;
CREATE TRIGGER stock_transfer_line_no_delete BEFORE DELETE ON stock_transfer_line
BEGIN SELECT RAISE(ABORT, 'transfer lines are immutable'); END;
CREATE TRIGGER stock_transfer_receipt_no_update BEFORE UPDATE ON stock_transfer_receipt
BEGIN SELECT RAISE(ABORT, 'transfer receipts are immutable'); END;
CREATE TRIGGER stock_transfer_receipt_no_delete BEFORE DELETE ON stock_transfer_receipt
BEGIN SELECT RAISE(ABORT, 'transfer receipts are immutable'); END;
CREATE TRIGGER stock_transfer_receipt_line_no_update BEFORE UPDATE ON stock_transfer_receipt_line
BEGIN SELECT RAISE(ABORT, 'transfer receipts are immutable'); END;
CREATE TRIGGER stock_transfer_receipt_line_no_delete BEFORE DELETE ON stock_transfer_receipt_line
BEGIN SELECT RAISE(ABORT, 'transfer receipts are immutable'); END;

CREATE TRIGGER stock_movement_no_update BEFORE UPDATE ON stock_movement
BEGIN SELECT RAISE(ABORT, 'the stock ledger is append-only'); END;
CREATE TRIGGER stock_movement_no_delete BEFORE DELETE ON stock_movement
BEGIN SELECT RAISE(ABORT, 'the stock ledger is append-only'); END;
