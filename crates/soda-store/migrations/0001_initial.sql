-- The store's first schema. Amounts are decimal text, months "YYYY-MM",
-- dates "YYYY-MM-DD", times RFC 3339. Every table records who wrote a row and
-- when.

-- Contractors, by the company code that books for them; sales mappings name
-- a purchasing org, which leads here too.
CREATE TABLE contractor (
    company_code   TEXT PRIMARY KEY NOT NULL,
    name           TEXT NOT NULL,
    purchasing_org TEXT NOT NULL,
    created_by     TEXT NOT NULL,
    created_at     TEXT NOT NULL
) STRICT;

-- Which supplier a sales main supplier belongs to: by purchasing org or by
-- contractor, exactly one of them.
CREATE TABLE main_supplier_map (
    main_supplier  TEXT PRIMARY KEY NOT NULL,
    supplier       TEXT NOT NULL,
    purchasing_org TEXT,
    contractor     TEXT,
    created_by     TEXT NOT NULL,
    created_at     TEXT NOT NULL,
    CHECK ((purchasing_org IS NULL) <> (contractor IS NULL))
) STRICT;

-- One import: a later batch of the same source and scope replaces the months
-- it covers. The scope narrows sources imported per supplier (article tonnes).
CREATE TABLE import_batch (
    id         INTEGER PRIMARY KEY NOT NULL,
    source     TEXT NOT NULL CHECK (source IN
                   ('purchases', 'corrections', 'sales', 'autoship', 'article_tonnes', 'rates')),
    scope      TEXT NOT NULL,
    file       TEXT NOT NULL,
    sheet      TEXT NOT NULL,
    row_count  INTEGER NOT NULL,
    created_by TEXT NOT NULL,
    created_at TEXT NOT NULL
) STRICT;

CREATE TABLE batch_month (
    batch_id INTEGER NOT NULL REFERENCES import_batch (id),
    month    TEXT NOT NULL,
    PRIMARY KEY (batch_id, month)
) STRICT;

CREATE INDEX batch_month_by_month ON batch_month (month, batch_id);

CREATE TABLE purchase_row (
    id                INTEGER PRIMARY KEY NOT NULL,
    batch_id          INTEGER NOT NULL REFERENCES import_batch (id),
    sheet_row         INTEGER NOT NULL,
    month             TEXT NOT NULL,
    company_code      TEXT NOT NULL,
    vendor            TEXT NOT NULL,
    vendor_name       TEXT,
    supplier          TEXT NOT NULL,
    manufacturer      TEXT,
    purchasing_org    TEXT NOT NULL,
    document_currency TEXT NOT NULL,
    document_amount   TEXT NOT NULL,
    local_amount      TEXT NOT NULL
) STRICT;

CREATE INDEX purchase_row_by_month ON purchase_row (month, supplier);

CREATE TABLE correction_row (
    id                INTEGER PRIMARY KEY NOT NULL,
    batch_id          INTEGER NOT NULL REFERENCES import_batch (id),
    sheet_row         INTEGER NOT NULL,
    month             TEXT NOT NULL,
    company_code      TEXT NOT NULL,
    vendor            TEXT NOT NULL,
    document_currency TEXT NOT NULL,
    document_amount   TEXT NOT NULL,
    local_amount      TEXT NOT NULL,
    category          TEXT NOT NULL,
    account           TEXT,
    document_number   TEXT,
    text              TEXT
) STRICT;

CREATE INDEX correction_row_by_month ON correction_row (month);

-- Sales and autoship sales; the batch's source tells them apart.
CREATE TABLE sales_row (
    id                 INTEGER PRIMARY KEY NOT NULL,
    batch_id           INTEGER NOT NULL REFERENCES import_batch (id),
    sheet_row          INTEGER NOT NULL,
    month              TEXT NOT NULL,
    main_supplier      TEXT NOT NULL,
    main_supplier_name TEXT,
    country            TEXT NOT NULL,
    net_sales          TEXT NOT NULL,
    weight_kg          TEXT
) STRICT;

CREATE INDEX sales_row_by_month ON sales_row (month);

-- Tonnes sold per article over a date range; `month` is the range's first
-- month, by which a later batch replaces the row.
CREATE TABLE article_tonnes_row (
    id            INTEGER PRIMARY KEY NOT NULL,
    batch_id      INTEGER NOT NULL REFERENCES import_batch (id),
    sheet_row     INTEGER NOT NULL,
    month         TEXT NOT NULL,
    period_start  TEXT NOT NULL,
    period_end    TEXT NOT NULL,
    article       TEXT NOT NULL,
    name          TEXT,
    nominal_grams TEXT NOT NULL,
    quantity      TEXT NOT NULL,
    tonnes        TEXT NOT NULL
) STRICT;

CREATE TABLE fx_rate (
    id        INTEGER PRIMARY KEY NOT NULL,
    batch_id  INTEGER NOT NULL REFERENCES import_batch (id),
    sheet_row INTEGER NOT NULL,
    month     TEXT NOT NULL,
    currency  TEXT NOT NULL,
    rate      TEXT NOT NULL,
    status    TEXT NOT NULL CHECK (status IN ('provisional', 'final'))
) STRICT;

CREATE INDEX fx_rate_by_month ON fx_rate (month, currency);

-- Figures from supplier reports. A new figure for the same key and period
-- supersedes the old one, which stays for the record.
CREATE TABLE supplier_figure (
    id            INTEGER PRIMARY KEY NOT NULL,
    supplier      TEXT NOT NULL,
    contractor    TEXT NOT NULL,
    base          TEXT NOT NULL CHECK (base IN ('purchases', 'sales', 'autoship')),
    product_group TEXT,
    period_start  TEXT NOT NULL,
    period_end    TEXT NOT NULL,
    amount        TEXT,
    currency      TEXT,
    tonnes        TEXT,
    note          TEXT NOT NULL,
    superseded_by INTEGER REFERENCES supplier_figure (id),
    created_by    TEXT NOT NULL,
    created_at    TEXT NOT NULL,
    CHECK ((amount IS NULL) = (currency IS NULL)),
    CHECK (amount IS NOT NULL OR tonnes IS NOT NULL)
) STRICT;

-- Manual adjustments to an imported base, such as a correction SAP lacks. A
-- replacement supersedes the adjustment it names.
CREATE TABLE adjustment (
    id            INTEGER PRIMARY KEY NOT NULL,
    supplier      TEXT NOT NULL,
    contractor    TEXT NOT NULL,
    base          TEXT NOT NULL CHECK (base IN ('purchases', 'sales', 'autoship')),
    vendor        TEXT,
    month         TEXT NOT NULL,
    amount        TEXT NOT NULL,
    currency      TEXT NOT NULL,
    note          TEXT NOT NULL,
    superseded_by INTEGER REFERENCES adjustment (id),
    created_by    TEXT NOT NULL,
    created_at    TEXT NOT NULL
) STRICT;
