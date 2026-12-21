-- The @handles a comment mentions (lower-case, space separated), read from the
-- full body when it is stored, because `body_preview` is cut short. NULL when
-- the comment mentions nobody, or was stored before this column existed.
ALTER TABLE comment ADD COLUMN mentions TEXT;
