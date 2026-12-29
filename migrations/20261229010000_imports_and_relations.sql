-- Each run of the master import, recorded before it downloads anything, so that a restarted worker
-- knows what was already tried (plans/m1-masters.md).

CREATE TABLE master_imports (
    id           bigint      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    started_at   timestamptz NOT NULL DEFAULT now(),
    -- Null while the run is under way, and for good if it was killed.
    finished_at  timestamptz,
    committed    boolean     NOT NULL DEFAULT false,
    -- The ETag or modification time of the dump a committed run read.
    dump_version text,
    CHECK (NOT committed OR finished_at IS NOT NULL)
);

-- Two works that are works of their own where one is based on the other, such as a spin-off and
-- its original. Neither is the parent.
CREATE TABLE work_relations (
    work_id         uuid NOT NULL REFERENCES works (id) ON DELETE CASCADE,
    related_work_id uuid NOT NULL REFERENCES works (id) ON DELETE CASCADE,
    PRIMARY KEY (work_id, related_work_id),
    CHECK (work_id < related_work_id)
);

CREATE INDEX work_relations_related_work_id ON work_relations (related_work_id);
