-- Made by `npm run supabase` in the folder `server`. Change the source there, not this file.
-- Paste all of it into the SQL Editor of an empty Supabase project, and press Run.
-- Central service. Run by the database owner, never by the service itself.
-- The service signs in as bm_app, which owns nothing, cannot bypass row-level
-- security, and has no UPDATE or DELETE on accepted events.
--
-- Everything is in a schema of its own, which Supabase does not publish.

BEGIN;

DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'bm_app') THEN
        CREATE ROLE bm_app NOLOGIN;
    END IF;
    -- Lets the owner work as bm_app. Not needed where the service signs in as its own user.
    EXECUTE format('GRANT bm_app TO %I', current_user);
EXCEPTION WHEN insufficient_privilege THEN NULL;
END $$;

CREATE SCHEMA bm_center;
GRANT USAGE ON SCHEMA bm_center TO bm_app;
SET LOCAL search_path = bm_center;

CREATE TABLE tenant (
    business_id text PRIMARY KEY,
    name        text NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    -- Last position given out in this business's feed. Locked while events are applied.
    position    bigint NOT NULL DEFAULT 0
);

CREATE TABLE device (
    device_id     text PRIMARY KEY,
    business_id   text NOT NULL REFERENCES tenant,
    branch_id     text NOT NULL,
    public_key    bytea NOT NULL CHECK (length(public_key) = 32),
    number_prefix text NOT NULL,
    epoch         bigint NOT NULL CHECK (epoch > 0),
    status        text NOT NULL CHECK (status IN ('active', 'recovering', 'revoked')),
    enrolled_at   timestamptz NOT NULL DEFAULT now(),
    last_seen_at  timestamptz,
    revoked_at    timestamptz,
    UNIQUE (business_id, number_prefix)
);
-- A branch's stock and cash have one writing computer.
CREATE UNIQUE INDEX device_one_per_branch ON device (business_id, branch_id) WHERE status <> 'revoked';

-- Only the hash of a code is kept. business_id is empty until a first enrolment.
CREATE TABLE enrolment_code (
    code_hash     text PRIMARY KEY,
    kind          text NOT NULL CHECK (kind IN ('enrol', 'join', 'replace')),
    business_id   text REFERENCES tenant,
    device_id     text,
    branch_id     text,
    number_prefix text,
    created_at    timestamptz NOT NULL DEFAULT now(),
    expires_at    timestamptz NOT NULL,
    used_at       timestamptz
);

CREATE TABLE event (
    business_id    text NOT NULL REFERENCES tenant,
    event_id       text NOT NULL,
    position       bigint NOT NULL,
    stream_id      text NOT NULL,
    epoch          bigint NOT NULL,
    seq            bigint NOT NULL,
    type           text NOT NULL,
    schema_version integer NOT NULL,
    occurred_at    text NOT NULL,
    received_at    timestamptz NOT NULL DEFAULT now(),
    payload        text NOT NULL,
    payload_hash   text NOT NULL,
    signature      text NOT NULL,
    -- The accepted rows other branches receive; empty when there are none.
    shared         jsonb,
    decided        boolean NOT NULL DEFAULT false,
    PRIMARY KEY (business_id, event_id),
    UNIQUE (business_id, stream_id, epoch, seq),
    UNIQUE (business_id, position)
);

-- The current state of every accepted record, as the branch sent it.
CREATE TABLE entity (
    business_id text NOT NULL REFERENCES tenant,
    table_name  text NOT NULL,
    row_id      text NOT NULL,
    version     bigint,
    branch_id   text,
    writer      text NOT NULL,
    data        jsonb NOT NULL,
    event_id    text NOT NULL,
    PRIMARY KEY (business_id, table_name, row_id)
);
CREATE INDEX entity_customer ON entity (business_id, table_name, (data ->> 'customer_id'));
CREATE INDEX entity_sale ON entity (business_id, table_name, (data ->> 'sale_id'));
CREATE INDEX entity_payment ON entity (business_id, table_name, (data ->> 'payment_id'));

-- Names and numbers that must be unique within a business.
CREATE TABLE entity_name (
    business_id text NOT NULL REFERENCES tenant,
    table_name  text NOT NULL,
    name        text NOT NULL,
    row_id      text NOT NULL,
    PRIMARY KEY (business_id, table_name, name)
);
CREATE INDEX entity_name_row ON entity_name (business_id, table_name, row_id);

CREATE TABLE stock (
    business_id text NOT NULL REFERENCES tenant,
    location_id text NOT NULL,
    product_id  text NOT NULL,
    on_hand     bigint NOT NULL,
    PRIMARY KEY (business_id, location_id, product_id)
);

-- Accepted, but needing a person. The event itself always stays.
CREATE TABLE exception (
    id          text PRIMARY KEY,
    business_id text NOT NULL REFERENCES tenant,
    event_id    text NOT NULL,
    stream_id   text NOT NULL,
    kind        text NOT NULL,
    table_name  text,
    row_id      text,
    mine        jsonb,
    detail      jsonb NOT NULL,
    state       text NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'resolved')),
    created_at  timestamptz NOT NULL DEFAULT now(),
    resolved_at timestamptz,
    resolution  jsonb
);
CREATE UNIQUE INDEX exception_open_row ON exception (business_id, table_name, row_id) WHERE state = 'open' AND mine IS NOT NULL;

-- Set aside: not trusted, but never thrown away.
CREATE TABLE quarantine (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    business_id text NOT NULL REFERENCES tenant,
    device_id   text NOT NULL,
    event_id    text NOT NULL,
    reason      text NOT NULL,
    body        text NOT NULL,
    body_hash   text NOT NULL,
    received_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (business_id, event_id, body_hash)
);

-- Stops a captured request from being used again. Holds no business data.
CREATE TABLE request_nonce (
    device_id text NOT NULL,
    nonce     text NOT NULL,
    seen_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (device_id, nonce)
);
CREATE INDEX request_nonce_age ON request_nonce (seen_at);

CREATE FUNCTION current_business() RETURNS text LANGUAGE sql STABLE AS
    $$ SELECT NULLIF(current_setting('app.business_id', true), '') $$;

DO $$
DECLARE t text;
BEGIN
    FOREACH t IN ARRAY ARRAY['tenant', 'device', 'enrolment_code', 'event', 'entity', 'entity_name', 'stock', 'exception', 'quarantine'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', t);
        EXECUTE format('CREATE POLICY own_business ON %I TO bm_app USING (business_id = current_business()) WITH CHECK (business_id = current_business())', t);
    END LOOP;
END $$;

-- The owner of the schema issues codes, and answers the two lookups below.
CREATE POLICY operator ON device TO CURRENT_USER USING (true) WITH CHECK (true);
CREATE POLICY operator ON enrolment_code TO CURRENT_USER USING (true) WITH CHECK (true);
CREATE POLICY operator ON tenant TO CURRENT_USER USING (true) WITH CHECK (true);

GRANT SELECT, INSERT, UPDATE ON tenant, device, entity, stock, exception TO bm_app;
GRANT SELECT, INSERT ON event, quarantine, enrolment_code TO bm_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON entity_name TO bm_app;
GRANT SELECT, INSERT, DELETE ON request_nonce TO bm_app;

-- Two questions must be answered before the business is known. These functions
-- answer exactly those and nothing else.
CREATE FUNCTION find_device(wanted text)
RETURNS TABLE (business_id text, branch_id text, public_key bytea, number_prefix text, epoch bigint, status text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = bm_center, pg_temp AS
    $$ SELECT d.business_id, d.branch_id, d.public_key, d.number_prefix, d.epoch, d.status FROM device d WHERE d.device_id = wanted $$;

CREATE FUNCTION redeem_code(wanted_hash text, wanted_kind text)
RETURNS TABLE (business_id text, device_id text, branch_id text, number_prefix text)
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = bm_center, pg_temp AS
    $$ UPDATE enrolment_code c SET used_at = now()
       WHERE c.code_hash = wanted_hash AND c.kind = wanted_kind AND c.used_at IS NULL AND c.expires_at > now()
       RETURNING c.business_id, c.device_id, c.branch_id, c.number_prefix $$;

REVOKE ALL ON FUNCTION find_device(text), redeem_code(text, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION find_device(text), redeem_code(text, text), current_business() TO bm_app;

-- For whoever looks after the service ------------------------------------------

-- Only on Supabase, where the service has no folder for its key. bm_app cannot read it.
CREATE TABLE service_key (
    id     integer PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    seed   bytea NOT NULL CHECK (length(seed) = 32),
    key_id text NOT NULL
);

CREATE FUNCTION new_code(wanted_kind text, business text, device text) RETURNS text
LANGUAGE plpgsql SET search_path = bm_center, pg_temp AS $$
DECLARE
    secret text := replace(gen_random_uuid()::text, '-', '');
    service text := (SELECT key_id FROM service_key);
BEGIN
    IF service IS NULL THEN
        RAISE EXCEPTION 'Open the address of the service in a browser first. Then run this again.';
    END IF;
    INSERT INTO enrolment_code (code_hash, kind, business_id, device_id, expires_at)
        VALUES (encode(sha256(convert_to(secret, 'UTF8')), 'hex'), wanted_kind, business, device, now() + interval '1 day');
    RETURN 'BM1-' || secret || '-' || service;
END $$;

-- SELECT bm_center.setup_code();  connects a business. It works once, for one day.
CREATE FUNCTION setup_code() RETURNS text LANGUAGE sql SET search_path = bm_center, pg_temp AS
    $$ SELECT new_code('enrol', NULL, NULL) $$;

-- SELECT * FROM bm_center.computers;
CREATE VIEW computers AS
    SELECT t.name AS business, d.number_prefix AS numbers_start_with, d.status, d.last_seen_at
    FROM device d JOIN tenant t USING (business_id) ORDER BY t.name, d.enrolled_at;

-- SELECT bm_center.replacement_code('ARUSHA');  gives a restored computer its place back.
CREATE FUNCTION replacement_code(numbers_start_with text) RETURNS text
LANGUAGE plpgsql SET search_path = bm_center, pg_temp AS $$
DECLARE found device%ROWTYPE;
BEGIN
    SELECT * INTO STRICT found FROM device WHERE number_prefix = upper(trim(numbers_start_with)) AND status <> 'revoked';
    RETURN new_code('replace', found.business_id, found.device_id);
EXCEPTION
    WHEN no_data_found THEN RAISE EXCEPTION 'No computer has numbers that start with %.', numbers_start_with;
    WHEN too_many_rows THEN RAISE EXCEPTION 'More than one business has numbers that start with %.', numbers_start_with;
END $$;

REVOKE ALL ON FUNCTION new_code(text, text, text), setup_code(), replacement_code(text) FROM PUBLIC;

COMMIT;

-- Invitations belong to one person. Run after 001_init.sql, by the same owner.

BEGIN;
SET LOCAL search_path = bm_center;

ALTER TABLE enrolment_code ADD COLUMN user_id text;
ALTER TABLE enrolment_code DROP CONSTRAINT enrolment_code_kind_check;
-- 'person' lets someone choose a password on the computer that a branch already has.
ALTER TABLE enrolment_code ADD CONSTRAINT enrolment_code_kind_check CHECK (kind IN ('enrol', 'join', 'replace', 'person'));

DROP FUNCTION redeem_code(text, text);
CREATE FUNCTION redeem_code(wanted_hash text, wanted_kind text)
RETURNS TABLE (business_id text, device_id text, branch_id text, number_prefix text, user_id text)
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = bm_center, pg_temp AS
    $$ UPDATE enrolment_code c SET used_at = now()
       WHERE c.code_hash = wanted_hash AND c.kind = wanted_kind AND c.used_at IS NULL AND c.expires_at > now()
       RETURNING c.business_id, c.device_id, c.branch_id, c.number_prefix, c.user_id $$;

-- Only on the computer of the branch it was made for. The same computer may ask
-- again after an interruption; no other one can.
CREATE FUNCTION accept_person(wanted_hash text, business text, branch text, device text) RETURNS text
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = bm_center, pg_temp AS
    $$ UPDATE enrolment_code c SET used_at = now(), device_id = device
       WHERE c.code_hash = wanted_hash AND c.kind = 'person' AND c.business_id = business AND c.branch_id = branch
         AND c.expires_at > now() AND (c.used_at IS NULL OR c.device_id = device)
       RETURNING c.user_id $$;

REVOKE ALL ON FUNCTION redeem_code(text, text), accept_person(text, text, text, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION redeem_code(text, text), accept_person(text, text, text, text) TO bm_app;

COMMIT;
