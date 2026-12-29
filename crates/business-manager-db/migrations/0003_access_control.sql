-- Milestone 4 Phase A2: employee directory, permission catalogue and role integrity.
-- Foundation migration 0001 is immutable. This migration is forward-only.
CREATE TABLE permission_catalog (
    code          TEXT PRIMARY KEY NOT NULL CHECK (length(trim(code)) BETWEEN 1 AND 120),
    label         TEXT NOT NULL CHECK (length(trim(label)) BETWEEN 1 AND 160),
    description   TEXT NOT NULL DEFAULT '',
    sensitive     INTEGER NOT NULL DEFAULT 0 CHECK (sensitive IN (0, 1))
) STRICT;

INSERT INTO permission_catalog (code, label, description, sensitive) VALUES
 ('employee.view', 'View employees', 'View employee directory and employment details.', 0),
 ('employee.create', 'Create employees', 'Create employee records.', 1),
 ('employee.update', 'Update employees', 'Edit employee details.', 1),
 ('employee.deactivate', 'Deactivate employees', 'Disable an employee and linked local account.', 1),
 ('employee.reactivate', 'Reactivate employees', 'Reactivate an employee and an eligible disabled account.', 1),
 ('role.view', 'View roles', 'View role definitions and permissions.', 0),
 ('role.create', 'Create roles', 'Create custom role definitions.', 1),
 ('role.manage', 'Manage role permissions', 'Change permissions on custom roles.', 1),
 ('role.assign', 'Assign roles', 'Grant or revoke roles for business users.', 1),
 ('audit.view', 'View audit history', 'View append-only business audit history.', 0);

CREATE TABLE employee (
    id                TEXT NOT NULL,
    business_id       TEXT NOT NULL,
    employee_number   TEXT NOT NULL CHECK (length(trim(employee_number)) BETWEEN 1 AND 40),
    full_name         TEXT NOT NULL CHECK (length(trim(full_name)) BETWEEN 1 AND 160),
    phone             TEXT CHECK (phone IS NULL OR length(trim(phone)) BETWEEN 1 AND 40),
    email             TEXT CHECK (email IS NULL OR length(trim(email)) BETWEEN 3 AND 254),
    job_title         TEXT CHECK (job_title IS NULL OR length(trim(job_title)) BETWEEN 1 AND 100),
    home_branch_id    TEXT,
    linked_user_id    TEXT,
    status            TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'inactive')),
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL,
    PRIMARY KEY (business_id, id),
    UNIQUE (business_id, employee_number),
    FOREIGN KEY (business_id) REFERENCES business(id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, home_branch_id)
      REFERENCES branch(business_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (business_id, linked_user_id)
      REFERENCES app_user(business_id, id) ON DELETE RESTRICT
) STRICT;

CREATE UNIQUE INDEX idx_employee_linked_user
  ON employee(business_id, linked_user_id)
  WHERE linked_user_id IS NOT NULL;
CREATE INDEX idx_employee_status_name
  ON employee(business_id, status, full_name);

CREATE TRIGGER employee_no_delete
BEFORE DELETE ON employee
BEGIN
    SELECT RAISE(ABORT, 'employee records are retained; deactivate instead');
END;

CREATE TRIGGER role_permission_known_code_insert
BEFORE INSERT ON role_permission
WHEN NOT EXISTS (
  SELECT 1 FROM permission_catalog WHERE code = NEW.permission_code
)
BEGIN
    SELECT RAISE(ABORT, 'unknown permission code');
END;

CREATE TRIGGER role_permission_known_code_update
BEFORE UPDATE OF permission_code ON role_permission
WHEN NOT EXISTS (
  SELECT 1 FROM permission_catalog WHERE code = NEW.permission_code
)
BEGIN
    SELECT RAISE(ABORT, 'unknown permission code');
END;

CREATE TRIGGER system_role_no_update
BEFORE UPDATE ON role
WHEN OLD.is_system = 1
BEGIN
    SELECT RAISE(ABORT, 'system roles are immutable');
END;

CREATE TRIGGER system_role_no_delete
BEFORE DELETE ON role
WHEN OLD.is_system = 1
BEGIN
    SELECT RAISE(ABORT, 'system roles are immutable');
END;

CREATE TRIGGER system_role_permissions_no_insert
BEFORE INSERT ON role_permission
WHEN EXISTS (
  SELECT 1 FROM role WHERE business_id = NEW.business_id AND id = NEW.role_id AND is_system = 1
)
BEGIN
    SELECT RAISE(ABORT, 'system role permissions are immutable');
END;

CREATE TRIGGER system_role_permissions_no_update
BEFORE UPDATE ON role_permission
WHEN EXISTS (
  SELECT 1 FROM role WHERE business_id = OLD.business_id AND id = OLD.role_id AND is_system = 1
)
BEGIN
    SELECT RAISE(ABORT, 'system role permissions are immutable');
END;

CREATE TRIGGER system_role_permissions_no_delete
BEFORE DELETE ON role_permission
WHEN EXISTS (
  SELECT 1 FROM role WHERE business_id = OLD.business_id AND id = OLD.role_id AND is_system = 1
)
BEGIN
    SELECT RAISE(ABORT, 'system role permissions are immutable');
END;
