ALTER TABLE live_locations
    ADD COLUMN IF NOT EXISTS bus_id BIGINT REFERENCES buses(id) ON DELETE SET NULL;

CREATE INDEX IF NOT EXISTS idx_live_student_bus_time
    ON live_locations(bus_id, timestamp DESC)
    WHERE entity_type = 'student' AND bus_id IS NOT NULL;
