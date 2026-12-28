ALTER TABLE reports
    ADD COLUMN IF NOT EXISTS id UUID NOT NULL DEFAULT gen_random_uuid(),
    ADD COLUMN IF NOT EXISTS version INT NOT NULL DEFAULT 1,
    ADD COLUMN IF NOT EXISTS created_at TIMESTAMPTZ NOT NULL DEFAULT now();

ALTER TABLE reports DROP CONSTRAINT IF EXISTS reports_pkey;
ALTER TABLE reports ADD PRIMARY KEY (id);
ALTER TABLE reports ADD CONSTRAINT reports_question_version_unique UNIQUE (question_id, version);

CREATE INDEX IF NOT EXISTS reports_question_version_idx
    ON reports (question_id, version DESC);
