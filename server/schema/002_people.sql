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
