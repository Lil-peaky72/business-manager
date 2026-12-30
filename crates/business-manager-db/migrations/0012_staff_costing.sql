-- Staff sign-in, and the owner's choice of stock costing method.
-- Forward-only. Do not edit after release; add a new numbered migration.

-- A password chosen by someone else must be replaced at the first sign-in.
ALTER TABLE user_auth ADD COLUMN must_change INTEGER NOT NULL DEFAULT 0 CHECK (must_change IN (0, 1));
ALTER TABLE user_auth ADD COLUMN last_sign_in_at TEXT;

-- The records do not depend on the method: cost is worked out from the stock
-- ledger each time, so the owner may change it at any time.
ALTER TABLE business ADD COLUMN costing_method TEXT NOT NULL DEFAULT 'moving_average'
    CHECK (costing_method IN ('moving_average', 'fifo'));
