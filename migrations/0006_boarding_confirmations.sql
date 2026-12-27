CREATE TABLE IF NOT EXISTS boarding_confirmations (
    id BIGSERIAL PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    bus_id BIGINT NOT NULL REFERENCES buses(id) ON DELETE CASCADE,
    service_date DATE NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'boarded', 'missed')),
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    confirmed_at TIMESTAMP,
    UNIQUE (user_id, bus_id, service_date)
);

CREATE INDEX IF NOT EXISTS idx_boarding_confirmations_user_date
    ON boarding_confirmations(user_id, service_date);
