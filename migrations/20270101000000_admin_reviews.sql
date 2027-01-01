-- Admin review state, manual evaluation bucket overrides, and manual character additions
-- (plans/m3-review.md).

CREATE TABLE product_reviews (
    product_id   uuid        PRIMARY KEY REFERENCES products (id),
    status       text        NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'completed')),
    completed_at timestamptz,
    completed_by text        CHECK (completed_by IS NULL OR completed_by <> ''),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    CHECK (
        (status = 'completed' AND completed_at IS NOT NULL AND completed_by IS NOT NULL)
        OR (status = 'pending' AND completed_at IS NULL AND completed_by IS NULL)
    )
);

CREATE INDEX product_reviews_status_product_id ON product_reviews (status, product_id);

CREATE TABLE evaluation_buckets (
    work_id    uuid        PRIMARY KEY REFERENCES works (id),
    bucket     text        NOT NULL CHECK (bucket IN ('popular', 'few_shot', 'exclude_from_training')),
    updated_by text        NOT NULL CHECK (updated_by <> ''),
    updated_at timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE product_characters
    ADD COLUMN added_manually boolean NOT NULL DEFAULT false;

ALTER TABLE product_characters
    ADD CONSTRAINT product_characters_added_manually_approved_check
    CHECK (NOT added_manually OR (judgement IS NOT NULL AND judgement = 'approved'));

-- Seed existing products as pending. Newly crawled products without a row are also treated as pending.
INSERT INTO product_reviews (product_id, status)
SELECT id, 'pending'
FROM products
ON CONFLICT (product_id) DO NOTHING;
