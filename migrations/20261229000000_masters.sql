-- Works, characters and groups brought in from Wikidata and Japanese Wikipedia
-- (plans/m1-masters.md). An import never deletes a row.

CREATE TABLE works (
    id          uuid        PRIMARY KEY DEFAULT uuidv7(),
    wikidata_id text        NOT NULL UNIQUE CHECK (wikidata_id <> ''),
    name        text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    source_url  text        NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE work_nicknames (
    work_id uuid NOT NULL REFERENCES works (id) ON DELETE CASCADE,
    name    text NOT NULL,
    PRIMARY KEY (work_id, name)
);

CREATE TABLE characters (
    id              uuid        PRIMARY KEY DEFAULT uuidv7(),
    -- The primary work.
    work_id         uuid        NOT NULL REFERENCES works (id),
    normalized_name text        NOT NULL CHECK (normalized_name <> ''),
    name            text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    family_name     text,
    given_name      text,
    reading         text,
    source_url      text        NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (work_id, normalized_name)
);

CREATE TABLE character_aliases (
    character_id uuid NOT NULL REFERENCES characters (id) ON DELETE CASCADE,
    name         text NOT NULL,
    PRIMARY KEY (character_id, name)
);

CREATE TABLE character_works (
    character_id uuid NOT NULL REFERENCES characters (id) ON DELETE CASCADE,
    work_id      uuid NOT NULL REFERENCES works (id) ON DELETE CASCADE,
    PRIMARY KEY (character_id, work_id)
);

CREATE INDEX character_works_work_id ON character_works (work_id);

CREATE TABLE character_groups (
    id              uuid        PRIMARY KEY DEFAULT uuidv7(),
    work_id         uuid        NOT NULL REFERENCES works (id),
    normalized_name text        NOT NULL CHECK (normalized_name <> ''),
    name            text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    source_url      text        NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (work_id, normalized_name)
);

CREATE TABLE group_members (
    group_id     uuid NOT NULL REFERENCES character_groups (id) ON DELETE CASCADE,
    character_id uuid NOT NULL REFERENCES characters (id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, character_id)
);

CREATE INDEX group_members_character_id ON group_members (character_id);
