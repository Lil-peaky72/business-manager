-- Branches with their own manager and staff.
-- Forward-only. Do not edit after release; add a new numbered migration.

-- A role that was taken away is recorded, so that the other branches take it
-- away too. Giving the role again makes a new assignment with a new id.
-- Triggers do not run for records that arrive; outbox.rs does the same for them.
CREATE TABLE user_role_removal (
    id          TEXT NOT NULL,
    business_id TEXT NOT NULL,
    user_id     TEXT NOT NULL,
    removed_at  TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    FOREIGN KEY (business_id) REFERENCES business (id) ON DELETE RESTRICT
) STRICT;

CREATE TRIGGER user_role_removal_applies AFTER INSERT ON user_role_removal
BEGIN
    DELETE FROM user_role WHERE business_id = NEW.business_id AND id = NEW.id;
END;
CREATE TRIGGER user_role_removal_no_delete BEFORE DELETE ON user_role_removal
BEGIN SELECT RAISE(ABORT, 'a removed role stays recorded'); END;

-- The owner may change someone whom a branch hired, and the other way round. The
-- version shows that an edit was made with the newest record in view.
ALTER TABLE employee ADD COLUMN version INTEGER NOT NULL DEFAULT 1 CHECK (version > 0);
ALTER TABLE app_user ADD COLUMN version INTEGER NOT NULL DEFAULT 1 CHECK (version > 0);

CREATE TRIGGER employee_version AFTER UPDATE ON employee
WHEN NEW.version = OLD.version
 AND (NEW.employee_number, NEW.full_name, NEW.phone, NEW.email, NEW.job_title, NEW.home_branch_id, NEW.linked_user_id, NEW.status)
  IS NOT (OLD.employee_number, OLD.full_name, OLD.phone, OLD.email, OLD.job_title, OLD.home_branch_id, OLD.linked_user_id, OLD.status)
BEGIN
    UPDATE employee SET version = OLD.version + 1 WHERE business_id = NEW.business_id AND id = NEW.id;
END;
CREATE TRIGGER app_user_version AFTER UPDATE ON app_user
WHEN NEW.version = OLD.version
 AND (NEW.login, NEW.display_name, NEW.status) IS NOT (OLD.login, OLD.display_name, OLD.status)
BEGIN
    UPDATE app_user SET version = OLD.version + 1 WHERE business_id = NEW.business_id AND id = NEW.id;
END;

-- A password belongs to one computer, so changing it is nothing to send. This is
-- the version of the account that the other computers have.
ALTER TABLE user_auth ADD COLUMN shared_version INTEGER NOT NULL DEFAULT 0;
