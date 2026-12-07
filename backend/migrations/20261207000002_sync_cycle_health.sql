CREATE TABLE dataman_cycle_health (
    singleton boolean PRIMARY KEY CHECK (singleton),
    status text NOT NULL CHECK (status IN ('ok', 'degraded', 'down')),
    completed_at timestamptz NOT NULL
);
