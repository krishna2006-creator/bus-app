CREATE TABLE IF NOT EXISTS users (
    id TEXT PRIMARY KEY,
    email TEXT NOT NULL UNIQUE,
    hashed_password TEXT NOT NULL,
    full_name TEXT,
    role TEXT NOT NULL DEFAULT 'student',
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    boarding_stop_id BIGINT,
    phone TEXT,
    assigned_bus_id BIGINT,
    bus_room_id BIGINT,
    custom_boarding_lat DOUBLE PRECISION,
    custom_boarding_lng DOUBLE PRECISION
);

CREATE TABLE IF NOT EXISTS buses (
    id BIGSERIAL PRIMARY KEY,
    bus_number TEXT UNIQUE,
    route_name TEXT,
    capacity BIGINT,
    driver_id TEXT,
    status TEXT DEFAULT 'active',
    is_active BOOLEAN DEFAULT TRUE,
    driver_phone TEXT,
    location_sharing_active BOOLEAN DEFAULT FALSE
);

CREATE TABLE IF NOT EXISTS bus_stops (
    id BIGSERIAL PRIMARY KEY,
    bus_id BIGINT,
    stop_name TEXT,
    latitude DOUBLE PRECISION,
    longitude DOUBLE PRECISION,
    stop_order BIGINT,
    scheduled_time TEXT
);

CREATE TABLE IF NOT EXISTS pinned_buses (
    id BIGSERIAL PRIMARY KEY,
    user_id TEXT NOT NULL,
    bus_id BIGINT,
    bus_number TEXT,
    boarding_stop_id BIGINT,
    pinned_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS notification_settings (
    id BIGSERIAL PRIMARY KEY,
    user_id TEXT NOT NULL UNIQUE,
    push_enabled BOOLEAN DEFAULT TRUE,
    email_enabled BOOLEAN DEFAULT FALSE,
    sms_enabled BOOLEAN DEFAULT FALSE
);

CREATE TABLE IF NOT EXISTS device_tokens (
    id BIGSERIAL PRIMARY KEY,
    user_id TEXT,
    token TEXT NOT NULL UNIQUE,
    platform TEXT DEFAULT 'android',
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS tracking_sessions (
    id TEXT PRIMARY KEY,
    student_id TEXT,
    bus_id BIGINT,
    boarding_point_id BIGINT,
    start_time TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    end_time TIMESTAMP,
    status TEXT DEFAULT 'tracking_to_boarding',
    distance_to_bus DOUBLE PRECISION DEFAULT 0,
    distance_to_boarding DOUBLE PRECISION DEFAULT 0,
    total_distance_to_college DOUBLE PRECISION DEFAULT 0,
    estimated_minutes_to_bus BIGINT DEFAULT 0,
    estimated_minutes_to_college BIGINT DEFAULT 0
);

CREATE TABLE IF NOT EXISTS live_locations (
    id BIGSERIAL PRIMARY KEY,
    entity_id TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    latitude DOUBLE PRECISION NOT NULL,
    longitude DOUBLE PRECISION NOT NULL,
    speed DOUBLE PRECISION DEFAULT 0,
    bearing DOUBLE PRECISION DEFAULT 0,
    timestamp TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    accuracy DOUBLE PRECISION DEFAULT 0,
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS bus_routes (
    id BIGSERIAL PRIMARY KEY,
    bus_id BIGINT UNIQUE,
    total_distance_km DOUBLE PRECISION DEFAULT 0,
    total_duration_minutes BIGINT DEFAULT 0,
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS announcements (
    id BIGSERIAL PRIMARY KEY,
    title TEXT NOT NULL,
    message TEXT NOT NULL,
    target_role TEXT DEFAULT 'all',
    priority TEXT DEFAULT 'normal',
    expires_at TIMESTAMP,
    created_by_user_id TEXT,
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS requests (
    id BIGSERIAL PRIMARY KEY,
    user_id TEXT NOT NULL,
    bus_id BIGINT,
    request_type TEXT NOT NULL,
    description TEXT NOT NULL,
    status TEXT DEFAULT 'pending',
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    resolved_at TIMESTAMP
);

CREATE TABLE IF NOT EXISTS documents (
    id BIGSERIAL PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT,
    file_path TEXT NOT NULL,
    file_size BIGINT DEFAULT 0,
    file_type TEXT DEFAULT 'file',
    category TEXT DEFAULT 'general',
    uploaded_by_id TEXT,
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS feedback (
    id BIGSERIAL PRIMARY KEY,
    user_id TEXT NOT NULL,
    user_name TEXT,
    user_role TEXT,
    subject TEXT NOT NULL,
    message TEXT NOT NULL,
    reply TEXT,
    replied BOOLEAN DEFAULT FALSE,
    created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    replied_at TIMESTAMP
);

CREATE TABLE IF NOT EXISTS user_dismissed_items (
    id BIGSERIAL PRIMARY KEY,
    user_id TEXT NOT NULL,
    item_type TEXT NOT NULL,
    item_id BIGINT NOT NULL,
    dismissed_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    UNIQUE (user_id, item_type, item_id)
);

ALTER TABLE users ADD COLUMN IF NOT EXISTS bus_room_id BIGINT;
ALTER TABLE users ADD COLUMN IF NOT EXISTS custom_boarding_lat DOUBLE PRECISION;
ALTER TABLE users ADD COLUMN IF NOT EXISTS custom_boarding_lng DOUBLE PRECISION;
ALTER TABLE notification_settings ADD COLUMN IF NOT EXISTS push_enabled BOOLEAN DEFAULT TRUE;
ALTER TABLE notification_settings ADD COLUMN IF NOT EXISTS email_enabled BOOLEAN DEFAULT FALSE;
ALTER TABLE notification_settings ADD COLUMN IF NOT EXISTS sms_enabled BOOLEAN DEFAULT FALSE;
ALTER TABLE buses ADD COLUMN IF NOT EXISTS is_active BOOLEAN DEFAULT TRUE;
ALTER TABLE buses ADD COLUMN IF NOT EXISTS location_sharing_active BOOLEAN DEFAULT FALSE;
ALTER TABLE pinned_buses ADD COLUMN IF NOT EXISTS bus_number TEXT;
ALTER TABLE tracking_sessions ADD COLUMN IF NOT EXISTS distance_to_boarding DOUBLE PRECISION DEFAULT 0;
ALTER TABLE user_dismissed_items ADD COLUMN IF NOT EXISTS dismissed_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP;

DO $$
DECLARE
    foreign_key RECORD;
BEGIN
    FOR foreign_key IN
        SELECT conrelid::regclass AS table_name, conname
        FROM pg_constraint
        WHERE contype = 'f'
          AND conrelid = ANY (ARRAY[
              'users'::regclass, 'buses'::regclass, 'bus_stops'::regclass,
              'pinned_buses'::regclass, 'notification_settings'::regclass,
              'device_tokens'::regclass, 'tracking_sessions'::regclass,
              'bus_routes'::regclass, 'announcements'::regclass, 'requests'::regclass,
              'documents'::regclass, 'feedback'::regclass, 'user_dismissed_items'::regclass
          ])
    LOOP
        EXECUTE format('ALTER TABLE %s DROP CONSTRAINT %I', foreign_key.table_name, foreign_key.conname);
    END LOOP;
END $$;

ALTER TABLE users ALTER COLUMN boarding_stop_id TYPE BIGINT USING boarding_stop_id::BIGINT;
ALTER TABLE users ALTER COLUMN assigned_bus_id TYPE BIGINT USING assigned_bus_id::BIGINT;
ALTER TABLE users ALTER COLUMN bus_room_id TYPE BIGINT USING bus_room_id::BIGINT;
ALTER TABLE buses ALTER COLUMN id TYPE BIGINT USING id::BIGINT;
ALTER TABLE buses ALTER COLUMN capacity TYPE BIGINT USING capacity::BIGINT;
ALTER TABLE bus_stops ALTER COLUMN id TYPE BIGINT USING id::BIGINT;
ALTER TABLE bus_stops ALTER COLUMN bus_id TYPE BIGINT USING bus_id::BIGINT;
ALTER TABLE bus_stops ALTER COLUMN stop_order TYPE BIGINT USING stop_order::BIGINT;
ALTER TABLE pinned_buses ALTER COLUMN id TYPE BIGINT USING id::BIGINT;
ALTER TABLE pinned_buses ALTER COLUMN bus_id TYPE BIGINT USING bus_id::BIGINT;
ALTER TABLE pinned_buses ALTER COLUMN boarding_stop_id TYPE BIGINT USING boarding_stop_id::BIGINT;
ALTER TABLE notification_settings ALTER COLUMN id TYPE BIGINT USING id::BIGINT;
ALTER TABLE device_tokens ALTER COLUMN id TYPE BIGINT USING id::BIGINT;
ALTER TABLE tracking_sessions ALTER COLUMN bus_id TYPE BIGINT USING bus_id::BIGINT;
ALTER TABLE tracking_sessions ALTER COLUMN boarding_point_id TYPE BIGINT USING boarding_point_id::BIGINT;
ALTER TABLE tracking_sessions ALTER COLUMN estimated_minutes_to_bus TYPE BIGINT USING estimated_minutes_to_bus::BIGINT;
ALTER TABLE tracking_sessions ALTER COLUMN estimated_minutes_to_college TYPE BIGINT USING estimated_minutes_to_college::BIGINT;
ALTER TABLE live_locations ALTER COLUMN id TYPE BIGINT USING id::BIGINT;
ALTER TABLE bus_routes ALTER COLUMN id TYPE BIGINT USING id::BIGINT;
ALTER TABLE bus_routes ALTER COLUMN bus_id TYPE BIGINT USING bus_id::BIGINT;
ALTER TABLE bus_routes ALTER COLUMN total_duration_minutes TYPE BIGINT USING total_duration_minutes::BIGINT;
ALTER TABLE announcements ALTER COLUMN id TYPE BIGINT USING id::BIGINT;
ALTER TABLE requests ALTER COLUMN id TYPE BIGINT USING id::BIGINT;
ALTER TABLE requests ALTER COLUMN bus_id TYPE BIGINT USING bus_id::BIGINT;
ALTER TABLE documents ALTER COLUMN id TYPE BIGINT USING id::BIGINT;
ALTER TABLE documents ALTER COLUMN file_size TYPE BIGINT USING file_size::BIGINT;
ALTER TABLE feedback ALTER COLUMN id TYPE BIGINT USING id::BIGINT;
ALTER TABLE user_dismissed_items ALTER COLUMN id TYPE BIGINT USING id::BIGINT;
ALTER TABLE user_dismissed_items ALTER COLUMN item_id TYPE BIGINT USING item_id::BIGINT;

DO $$
DECLARE
    table_name TEXT;
    sequence_name TEXT;
BEGIN
    FOREACH table_name IN ARRAY ARRAY[
        'buses', 'bus_stops', 'pinned_buses', 'notification_settings',
        'device_tokens', 'live_locations', 'bus_routes', 'announcements',
        'requests', 'documents', 'feedback', 'user_dismissed_items'
    ]
    LOOP
        sequence_name := pg_get_serial_sequence(
            format('%I.%I', current_schema(), table_name), 'id'
        );
        IF sequence_name IS NOT NULL THEN
            EXECUTE format('ALTER SEQUENCE %s AS BIGINT', sequence_name::regclass);
        END IF;
    END LOOP;
END $$;

ALTER TABLE users ADD CONSTRAINT users_boarding_stop_id_fkey FOREIGN KEY (boarding_stop_id) REFERENCES bus_stops(id) NOT VALID;
ALTER TABLE users ADD CONSTRAINT users_assigned_bus_id_fkey FOREIGN KEY (assigned_bus_id) REFERENCES buses(id) NOT VALID;
ALTER TABLE users ADD CONSTRAINT users_bus_room_id_fkey FOREIGN KEY (bus_room_id) REFERENCES buses(id) NOT VALID;
ALTER TABLE buses ADD CONSTRAINT buses_driver_id_fkey FOREIGN KEY (driver_id) REFERENCES users(id) NOT VALID;
ALTER TABLE bus_stops ADD CONSTRAINT bus_stops_bus_id_fkey FOREIGN KEY (bus_id) REFERENCES buses(id) NOT VALID;
ALTER TABLE pinned_buses ADD CONSTRAINT pinned_buses_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id) NOT VALID;
ALTER TABLE pinned_buses ADD CONSTRAINT pinned_buses_bus_id_fkey FOREIGN KEY (bus_id) REFERENCES buses(id) NOT VALID;
ALTER TABLE pinned_buses ADD CONSTRAINT pinned_buses_boarding_stop_id_fkey FOREIGN KEY (boarding_stop_id) REFERENCES bus_stops(id) NOT VALID;
ALTER TABLE notification_settings ADD CONSTRAINT notification_settings_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id) NOT VALID;
ALTER TABLE device_tokens ADD CONSTRAINT device_tokens_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id) NOT VALID;
ALTER TABLE tracking_sessions ADD CONSTRAINT tracking_sessions_student_id_fkey FOREIGN KEY (student_id) REFERENCES users(id) NOT VALID;
ALTER TABLE tracking_sessions ADD CONSTRAINT tracking_sessions_bus_id_fkey FOREIGN KEY (bus_id) REFERENCES buses(id) NOT VALID;
ALTER TABLE tracking_sessions ADD CONSTRAINT tracking_sessions_boarding_point_id_fkey FOREIGN KEY (boarding_point_id) REFERENCES bus_stops(id) NOT VALID;
ALTER TABLE bus_routes ADD CONSTRAINT bus_routes_bus_id_fkey FOREIGN KEY (bus_id) REFERENCES buses(id) NOT VALID;
ALTER TABLE announcements ADD CONSTRAINT announcements_created_by_user_id_fkey FOREIGN KEY (created_by_user_id) REFERENCES users(id) NOT VALID;
ALTER TABLE requests ADD CONSTRAINT requests_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id) NOT VALID;
ALTER TABLE requests ADD CONSTRAINT requests_bus_id_fkey FOREIGN KEY (bus_id) REFERENCES buses(id) NOT VALID;
ALTER TABLE documents ADD CONSTRAINT documents_uploaded_by_id_fkey FOREIGN KEY (uploaded_by_id) REFERENCES users(id) NOT VALID;
ALTER TABLE feedback ADD CONSTRAINT feedback_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id) NOT VALID;
ALTER TABLE user_dismissed_items ADD CONSTRAINT user_dismissed_items_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id) NOT VALID;

WITH duplicate_dismissals AS (
    SELECT id, ROW_NUMBER() OVER (PARTITION BY user_id, item_type, item_id ORDER BY id) AS row_number
    FROM user_dismissed_items
)
DELETE FROM user_dismissed_items
WHERE id IN (SELECT id FROM duplicate_dismissals WHERE row_number > 1);

CREATE INDEX IF NOT EXISTS idx_pinned_user_bus ON pinned_buses(user_id, bus_id);
CREATE INDEX IF NOT EXISTS idx_tracking_bus_time ON tracking_sessions(bus_id, start_time);
CREATE INDEX IF NOT EXISTS idx_live_entity_time ON live_locations(entity_id, timestamp);
CREATE INDEX IF NOT EXISTS idx_live_timestamp ON live_locations(timestamp);
CREATE INDEX IF NOT EXISTS idx_users_email ON users(email);
CREATE INDEX IF NOT EXISTS idx_users_role ON users(role);
CREATE INDEX IF NOT EXISTS idx_bus_stops_bus_order ON bus_stops(bus_id, stop_order);
CREATE INDEX IF NOT EXISTS idx_device_tokens_user ON device_tokens(user_id);
CREATE UNIQUE INDEX IF NOT EXISTS uq_user_dismissed_items_key
    ON user_dismissed_items(user_id, item_type, item_id);
