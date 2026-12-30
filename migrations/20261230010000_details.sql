-- What a product's own page says (plans/m2-details.md), and the tries at reading it.

ALTER TABLE offers
    -- The text about the product. Null until a page is read and saved.
    ADD COLUMN detail_text     text    CHECK (char_length(detail_text) BETWEEN 1 AND 20000),
    ADD COLUMN detail_tries    integer NOT NULL DEFAULT 0 CHECK (detail_tries >= 0),
    -- The day, in Japan, of the latest try.
    ADD COLUMN detail_tried_on date;

-- A run that read a product's page names the product; it isn't a run of the new arrivals.
ALTER TABLE crawl_runs
    ADD COLUMN product_id text,
    ADD CHECK (product_id IS NULL OR title_ids IS NULL);

DROP INDEX crawl_runs_latest;
CREATE INDEX crawl_runs_latest ON crawl_runs (site, started_at)
    WHERE title_ids IS NULL AND product_id IS NULL;
