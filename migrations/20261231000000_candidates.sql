-- The characters and groups a product's text may be about (plans/m3-candidates.md).

CREATE TABLE product_characters (
    product_id   uuid        NOT NULL REFERENCES products (id),
    character_id uuid        NOT NULL REFERENCES characters (id),
    -- The registered name that was found, its kind, and the text it was found in.
    term         text        NOT NULL,
    kind         text        NOT NULL CHECK (kind IN ('full_name', 'alias', 'given_name',
                             'family_name', 'group')),
    field        text        NOT NULL CHECK (field IN ('product_name', 'detail')),
    -- Only a person writes these two. A judged row is never changed or deleted by the worker.
    judgement    text        CHECK (judgement IN ('approved', 'rejected')),
    judged_at    timestamptz,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (product_id, character_id),
    CHECK ((judgement IS NULL) = (judged_at IS NULL))
);

CREATE INDEX product_characters_character_id ON product_characters (character_id);

CREATE TABLE product_groups (
    product_id uuid        NOT NULL REFERENCES products (id),
    group_id   uuid        NOT NULL REFERENCES character_groups (id),
    term       text        NOT NULL,
    kind       text        NOT NULL CHECK (kind = 'group'),
    field      text        NOT NULL CHECK (field IN ('product_name', 'detail')),
    judgement  text        CHECK (judgement IN ('approved', 'rejected')),
    judged_at  timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (product_id, group_id),
    CHECK ((judgement IS NULL) = (judged_at IS NULL))
);

CREATE INDEX product_groups_group_id ON product_groups (group_id);

-- The latest making of each product's candidates, also when it found none.
CREATE TABLE candidate_runs (
    product_id uuid        PRIMARY KEY REFERENCES products (id),
    -- `candidate_source` when the product was read.
    made_from  text        NOT NULL,
    -- How many characters and groups were found.
    found      integer     NOT NULL CHECK (found >= 0),
    made_at    timestamptz NOT NULL DEFAULT now()
);

-- What a product's candidates are made from, as one value that differs when any of it does: the
-- name, the text, the work, the import of the masters that committed last, and the version of the
-- rules. Both the choice of the products to make again and the making itself call this.
CREATE FUNCTION candidate_source(product uuid, rules integer) RETURNS text
LANGUAGE sql STABLE
AS $$
    SELECT encode(sha256(convert_to(jsonb_build_array(
        p.name,
        (SELECT o.detail_text FROM offers o
         WHERE o.product_id = p.id AND o.detail_text IS NOT NULL
         ORDER BY o.created_at, o.id LIMIT 1),
        p.work_id,
        (SELECT m.id FROM master_imports m
         WHERE m.committed ORDER BY m.finished_at DESC, m.id DESC LIMIT 1),
        rules
    )::text, 'UTF8')), 'hex')
    FROM products p WHERE p.id = product
$$;
