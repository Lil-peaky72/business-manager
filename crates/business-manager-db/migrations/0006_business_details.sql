-- Contact details shown on the business profile. All optional, typed by the owner.
-- Forward-only. Do not edit after release; add a new numbered migration.
-- `tax_number` is a label to display. Nothing is calculated from it or sent anywhere.
ALTER TABLE business ADD COLUMN tax_number TEXT NOT NULL DEFAULT '';
ALTER TABLE business ADD COLUMN address TEXT NOT NULL DEFAULT '';
ALTER TABLE business ADD COLUMN phone TEXT NOT NULL DEFAULT '';
ALTER TABLE business ADD COLUMN email TEXT NOT NULL DEFAULT '';
