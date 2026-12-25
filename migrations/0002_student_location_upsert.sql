WITH duplicate_locations AS (
    SELECT id,
           ROW_NUMBER() OVER (
               PARTITION BY entity_id
               ORDER BY timestamp DESC, id DESC
           ) AS row_number
    FROM live_locations
    WHERE entity_type = 'student'
)
DELETE FROM live_locations
WHERE id IN (
    SELECT id FROM duplicate_locations WHERE row_number > 1
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_live_student_entity
    ON live_locations(entity_id)
    WHERE entity_type = 'student';
