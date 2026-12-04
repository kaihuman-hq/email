-- 016: To do (docs/plans/v14-d-todos.md). The Gmail label `To do` is the truth; `todo_prev` is
-- the container a to-do returns to when it is put back.
ALTER TABLE threads ADD COLUMN todo_prev TEXT;
