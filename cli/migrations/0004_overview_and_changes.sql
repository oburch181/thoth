ALTER TABLE research_questions
    ADD COLUMN IF NOT EXISTS is_overview BOOLEAN NOT NULL DEFAULT false;

CREATE TABLE IF NOT EXISTS topic_papers (
    topic_id UUID NOT NULL REFERENCES topics(id) ON DELETE CASCADE,
    paper_id UUID NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
    status TEXT NOT NULL DEFAULT 'discovered' CHECK (status IN ('discovered', 'selected', 'converted', 'analyzed', 'rejected')),
    note TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (topic_id, paper_id)
);

CREATE TABLE IF NOT EXISTS research_changes (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    topic_id UUID NOT NULL REFERENCES topics(id) ON DELETE CASCADE,
    question_id UUID REFERENCES research_questions(id) ON DELETE CASCADE,
    change_type TEXT NOT NULL DEFAULT 'refresh',
    summary TEXT NOT NULL,
    details JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS research_changes_topic_idx
    ON research_changes (topic_id, created_at DESC);

-- Ensure every existing topic has a default Overview prompt
INSERT INTO research_questions (topic_id, question, status, target_paper_count, is_overview)
SELECT t.id,
       'Overview: What are the core concepts, key findings, methods, and open questions in ' || t.name || '?',
       'open',
       5,
       true
FROM topics t
WHERE NOT EXISTS (
    SELECT 1 FROM research_questions rq WHERE rq.topic_id = t.id AND rq.is_overview = true
);
