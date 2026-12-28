CREATE TABLE IF NOT EXISTS reports (
    question_id UUID PRIMARY KEY REFERENCES research_questions(id) ON DELETE CASCADE,
    report_path TEXT NOT NULL,
    content_md TEXT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
