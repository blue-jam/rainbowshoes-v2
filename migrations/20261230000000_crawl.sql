-- What the crawler reads from the shops (plans/m2-crawler.md). A crawl never deletes a row.

CREATE TABLE products (
    id         uuid        PRIMARY KEY DEFAULT uuidv7(),
    name       text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    work_id    uuid        REFERENCES works (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX products_work_id ON products (work_id);

-- A product's page on one shop.
CREATE TABLE offers (
    id              uuid        PRIMARY KEY DEFAULT uuidv7(),
    product_id      uuid        NOT NULL REFERENCES products (id),
    site            text        NOT NULL CHECK (site <> ''),
    -- The shop's own ID of the product.
    site_product_id text        NOT NULL CHECK (site_product_id <> ''),
    url             text        NOT NULL UNIQUE,
    -- Tax included, in yen. Null when the listing shows none.
    price           integer     CHECK (price >= 0),
    status          text        NOT NULL CHECK (status IN ('on_sale', 'accepting_reservations',
                        'coming_soon', 'out_of_stock', 'reservations_closed', 'end_of_sale',
                        'unknown')),
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (site, site_product_id)
);

CREATE INDEX offers_product_id ON offers (product_id);

-- How politely each shop is being asked, kept here so that restarts and a second process
-- keep the same pace.
CREATE TABLE crawl_sites (
    site            text        PRIMARY KEY,
    next_request_at timestamptz NOT NULL DEFAULT now(),
    -- The day, in Japan, that `requests` counts.
    day             date,
    requests        integer     NOT NULL DEFAULT 0,
    -- Set when the shop refused. Cleared only by a person: `worker resume-crawl`.
    stopped_at      timestamptz,
    stopped_reason  text
);

INSERT INTO crawl_sites (site) VALUES ('amnibus');

-- The work listings to visit, learned from the new arrivals.
CREATE TABLE site_works (
    site             text        NOT NULL REFERENCES crawl_sites (site),
    -- One ID or a comma-separated list, as the listing's address takes it.
    title_ids        text        NOT NULL,
    title            text        NOT NULL,
    next_page        integer     NOT NULL DEFAULT 1 CHECK (next_page >= 1),
    -- When the latest visit of page 1 started. Null until the first.
    cycle_started_at timestamptz,
    PRIMARY KEY (site, title_ids)
);

CREATE TABLE crawl_runs (
    id          bigint      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    site        text        NOT NULL REFERENCES crawl_sites (site),
    -- Null for the new arrivals.
    title_ids   text,
    page        integer     NOT NULL,
    started_at  timestamptz NOT NULL DEFAULT now(),
    -- Null while the run is under way, and for good if it was killed.
    finished_at timestamptz,
    outcome     text,
    items       integer
);

CREATE INDEX crawl_runs_latest ON crawl_runs (site, started_at) WHERE title_ids IS NULL;
