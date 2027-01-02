//! The database's tables and their versions.

use anyhow::{Context, Result};
use rusqlite::{Connection, TransactionBehavior};

use crate::error::StoreError;

/// Where SQLite keeps the number of steps done.
const VERSION: &str = "user_version";

/// The steps from one format to the next. Never change one that was released:
/// add another.
pub(crate) const STEPS: [&str; 25] = [
    "
    CREATE TABLE setting (
        name TEXT PRIMARY KEY,
        value TEXT NOT NULL
    ) STRICT;
    CREATE TABLE autoship_rule (
        supplier_id TEXT NOT NULL,
        description TEXT NOT NULL,
        -- Neither name: the row is not filled.
        manufacturer TEXT,
        supplier TEXT,
        basis TEXT CHECK (basis IN ('sales', 'list', 'net1')),
        PRIMARY KEY (supplier_id, description),
        CHECK ((basis IS NULL) = (manufacturer IS NULL AND supplier IS NULL))
    ) STRICT;
",
    "
    CREATE TABLE report_supplier (
        format TEXT NOT NULL CHECK (format IN ('turnover', 'brands', 'countries')),
        reported_name TEXT NOT NULL,
        supplier_id TEXT NOT NULL,
        PRIMARY KEY (format, reported_name)
    ) STRICT;
    CREATE TABLE report_row (
        format TEXT NOT NULL CHECK (format IN ('turnover', 'brands', 'countries')),
        reported_name TEXT NOT NULL,
        product_group TEXT NOT NULL,
        row_name TEXT NOT NULL,
        PRIMARY KEY (format, reported_name, product_group)
    ) STRICT;
    CREATE TABLE report_rates (
        format TEXT NOT NULL CHECK (format IN ('turnover', 'brands', 'countries')),
        reported_name TEXT NOT NULL,
        rates_count INTEGER NOT NULL CHECK (rates_count IN (0, 1)),
        PRIMARY KEY (format, reported_name)
    ) STRICT;
    CREATE TABLE report_vat (
        supplier_id TEXT NOT NULL,
        row_name TEXT NOT NULL,
        country TEXT NOT NULL,
        -- 'unknown', 'domestic', 'cross-border' or a rate in percent.
        reported TEXT NOT NULL,
        kind TEXT NOT NULL CHECK (kind IN ('import', 'not charged', 'charged')),
        -- In percent.
        rate TEXT NOT NULL,
        PRIMARY KEY (supplier_id, row_name, country, reported)
    ) STRICT;
",
    "
    CREATE TABLE accepted_finding (
        year INTEGER NOT NULL,
        quarter INTEGER NOT NULL CHECK (quarter BETWEEN 1 AND 4),
        finding TEXT NOT NULL,
        reason TEXT NOT NULL,
        -- Days from 1970-01-01.
        accepted_on INTEGER NOT NULL,
        -- In euros.
        effect TEXT,
        PRIMARY KEY (year, quarter, finding)
    ) STRICT;
    CREATE TABLE accepted_member (
        year INTEGER NOT NULL,
        quarter INTEGER NOT NULL,
        finding TEXT NOT NULL,
        member TEXT NOT NULL,
        PRIMARY KEY (year, quarter, finding, member),
        FOREIGN KEY (year, quarter, finding) REFERENCES accepted_finding ON DELETE CASCADE
    ) STRICT;
",
    "
    CREATE TABLE checked_copy (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        file_name TEXT NOT NULL,
        -- Days from 1970-01-01.
        checked_on INTEGER NOT NULL,
        year INTEGER,
        quarter INTEGER CHECK (quarter BETWEEN 1 AND 4),
        CHECK ((year IS NULL) = (quarter IS NULL))
    ) STRICT;
    -- Amounts and shares are decimal numbers as text.
    CREATE TABLE copy_condition (
        copy INTEGER NOT NULL REFERENCES checked_copy ON DELETE CASCADE,
        condition TEXT NOT NULL,
        supplier TEXT NOT NULL,
        description TEXT NOT NULL,
        status TEXT NOT NULL,
        percent TEXT,
        base TEXT,
        value TEXT,
        PRIMARY KEY (copy, condition)
    ) STRICT;
    CREATE TABLE copy_figure (
        copy INTEGER NOT NULL REFERENCES checked_copy ON DELETE CASCADE,
        supplier TEXT NOT NULL,
        description TEXT NOT NULL,
        q1 TEXT,
        q2 TEXT,
        q3 TEXT,
        q4 TEXT,
        PRIMARY KEY (copy, supplier, description)
    ) STRICT;
",
    "
    CREATE TABLE source_file (
        sheet TEXT PRIMARY KEY,
        path TEXT NOT NULL
    ) STRICT;
",
    "
    CREATE TABLE level_group (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        currency TEXT NOT NULL
    ) STRICT;
    CREATE TABLE level_group_member (
        -- The levels of a condition can be shared only once.
        condition TEXT PRIMARY KEY,
        level_group INTEGER NOT NULL REFERENCES level_group ON DELETE CASCADE
    ) STRICT;
    CREATE TABLE level_group_level (
        level_group INTEGER NOT NULL REFERENCES level_group ON DELETE CASCADE,
        number INTEGER NOT NULL,
        -- A volume or a growth such as 0.05, as text.
        start TEXT NOT NULL,
        PRIMARY KEY (level_group, number)
    ) STRICT;
    CREATE TABLE maximum (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        currency TEXT NOT NULL,
        amount TEXT NOT NULL
    ) STRICT;
    CREATE TABLE maximum_member (
        maximum INTEGER NOT NULL REFERENCES maximum ON DELETE CASCADE,
        condition TEXT NOT NULL,
        PRIMARY KEY (maximum, condition)
    ) STRICT;
",
    "
    CREATE TABLE year_rate (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        year INTEGER NOT NULL,
        currency TEXT NOT NULL,
        -- Units of the currency per euro, as text.
        rate TEXT NOT NULL,
        UNIQUE (year, currency)
    ) STRICT;
",
    "
    CREATE TABLE output_layout (
        kind TEXT PRIMARY KEY CHECK (kind IN ('price', 'service')),
        sheet TEXT NOT NULL
    ) STRICT;
    CREATE TABLE output_header (
        kind TEXT NOT NULL REFERENCES output_layout ON DELETE CASCADE,
        row INTEGER NOT NULL,
        position INTEGER NOT NULL,
        header TEXT NOT NULL,
        PRIMARY KEY (kind, row, position)
    ) STRICT;
    CREATE TABLE output_file (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL,
        kind TEXT NOT NULL CHECK (kind IN ('price', 'service')),
        -- The quarter it was written for; it can have earlier ones, too.
        year INTEGER NOT NULL,
        quarter INTEGER NOT NULL CHECK (quarter BETWEEN 1 AND 4),
        -- Days from 1970-01-01.
        saved_on INTEGER NOT NULL,
        -- 0 if it never went to accounting.
        used INTEGER NOT NULL DEFAULT 1 CHECK (used IN (0, 1)),
        UNIQUE (kind, name)
    ) STRICT;
    -- Amounts and shares are decimal numbers as text.
    CREATE TABLE output_line (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        file INTEGER NOT NULL REFERENCES output_file ON DELETE CASCADE,
        condition TEXT NOT NULL,
        year INTEGER NOT NULL,
        quarter INTEGER NOT NULL CHECK (quarter BETWEEN 1 AND 4),
        amount TEXT NOT NULL,
        -- 1 if it cancels what was billed before.
        replaces INTEGER NOT NULL CHECK (replaces IN (0, 1)),
        -- What counted as invoiced and what SAP showed; NULL for older files.
        invoiced_before TEXT,
        sap_before TEXT,
        CHECK ((invoiced_before IS NULL) = (sap_before IS NULL)),
        UNIQUE (file, condition, year, quarter)
    ) STRICT;
    CREATE TABLE output_share (
        line INTEGER NOT NULL REFERENCES output_line ON DELETE CASCADE,
        position INTEGER NOT NULL,
        account TEXT NOT NULL,
        share TEXT NOT NULL,
        PRIMARY KEY (line, position)
    ) STRICT;
",
    "
    CREATE TABLE correction (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        condition TEXT NOT NULL,
        supplier TEXT NOT NULL,
        currency TEXT NOT NULL,
        year INTEGER NOT NULL,
        quarter INTEGER NOT NULL CHECK (quarter BETWEEN 1 AND 4),
        -- Decimal numbers as text, without zeros at the end.
        before_amount TEXT NOT NULL,
        after_amount TEXT NOT NULL,
        reason TEXT NOT NULL,
        -- Days from 1970-01-01.
        noted_on INTEGER NOT NULL,
        -- The file that bills it; NULL as long as there is none.
        file INTEGER REFERENCES output_file ON DELETE CASCADE
    ) STRICT;
",
    "
    -- What the user decided about drafts and estimates in a closing.
    CREATE TABLE accrual_decision (
        year INTEGER NOT NULL,
        month INTEGER NOT NULL CHECK (month BETWEEN 1 AND 12),
        key TEXT NOT NULL,
        ifrs INTEGER NOT NULL,
        hgb INTEGER NOT NULL,
        note TEXT NOT NULL,
        PRIMARY KEY (year, month, key)
    ) STRICT;

    CREATE TABLE accrual_adjustment (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        year INTEGER NOT NULL,
        month INTEGER NOT NULL CHECK (month BETWEEN 1 AND 12),
        company TEXT NOT NULL,
        service INTEGER NOT NULL,
        supplier TEXT NOT NULL,
        -- A decimal number as text.
        amount TEXT NOT NULL,
        ifrs INTEGER NOT NULL,
        hgb INTEGER NOT NULL,
        reason TEXT NOT NULL,
        -- 0 if it only says that the earlier one no longer applies.
        applies INTEGER NOT NULL,
        -- The one of an earlier closing that this one answers.
        earlier INTEGER REFERENCES accrual_adjustment ON DELETE SET NULL
    ) STRICT;

    CREATE TABLE accrual_file (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL,
        year INTEGER NOT NULL,
        month INTEGER NOT NULL CHECK (month BETWEEN 1 AND 12),
        -- Days from 1970-01-01.
        written_on INTEGER NOT NULL
    ) STRICT;

    CREATE TABLE accrual_line (
        file INTEGER NOT NULL REFERENCES accrual_file ON DELETE CASCADE,
        key TEXT NOT NULL,
        supplier TEXT NOT NULL,
        ifrs TEXT NOT NULL,
        hgb TEXT NOT NULL,
        PRIMARY KEY (file, key)
    ) STRICT, WITHOUT ROWID;
",
    "
    -- What SAP has posted, from the file that was loaded last.
    CREATE TABLE sap_file (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        name TEXT NOT NULL,
        -- The latest posting, in days from 1970-01-01.
        last_day INTEGER NOT NULL
    ) STRICT;

    CREATE TABLE sap_invoiced (
        condition TEXT NOT NULL,
        year INTEGER NOT NULL,
        quarter INTEGER NOT NULL CHECK (quarter BETWEEN 1 AND 4),
        currency TEXT NOT NULL,
        -- Decimal numbers as text.
        amount TEXT NOT NULL,
        euros TEXT NOT NULL,
        PRIMARY KEY (condition, year, quarter, currency)
    ) STRICT, WITHOUT ROWID;

    CREATE TABLE sap_accrual (
        year INTEGER NOT NULL,
        quarter INTEGER NOT NULL CHECK (quarter BETWEEN 1 AND 4),
        -- The month of posting.
        posted_year INTEGER NOT NULL,
        posted_month INTEGER NOT NULL CHECK (posted_month BETWEEN 1 AND 12),
        account TEXT NOT NULL,
        euros TEXT NOT NULL,
        PRIMARY KEY (year, quarter, posted_year, posted_month, account)
    ) STRICT, WITHOUT ROWID;

    CREATE TABLE sap_loose (
        text TEXT NOT NULL,
        account TEXT NOT NULL,
        count INTEGER NOT NULL,
        euros TEXT NOT NULL,
        PRIMARY KEY (text, account)
    ) STRICT, WITHOUT ROWID;

    -- Invoices that count for another condition than the one they name.
    CREATE TABLE split_link (
        invoiced_as TEXT NOT NULL,
        year INTEGER NOT NULL,
        quarter INTEGER NOT NULL CHECK (quarter BETWEEN 1 AND 4),
        counts_for TEXT NOT NULL,
        note TEXT NOT NULL,
        PRIMARY KEY (invoiced_as, year, quarter)
    ) STRICT, WITHOUT ROWID;
",
    "
    -- The discounts a condition was seen with; the largest id is the latest.
    CREATE TABLE known_discount (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        condition TEXT NOT NULL,
        percent TEXT NOT NULL,
        UNIQUE (condition, percent)
    ) STRICT;
",
    "
    -- The supplier a contract belongs to, by the name in the contract.
    CREATE TABLE contract_supplier (
        name TEXT PRIMARY KEY,
        supplier TEXT NOT NULL
    ) STRICT;
    -- The workbook rows that belong to a contract's condition.
    CREATE TABLE contract_row (
        condition TEXT NOT NULL,
        member TEXT NOT NULL,
        PRIMARY KEY (condition, member)
    ) STRICT;
    -- Differences to a contract that are fine.
    CREATE TABLE contract_note (
        finding TEXT PRIMARY KEY,
        note TEXT NOT NULL,
        day INTEGER NOT NULL
    ) STRICT;
",
    "
    -- New conditions until they are in the workbook.
    CREATE TABLE entry (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        -- The contract's condition, or ''.
        origin TEXT NOT NULL,
        confirmed INTEGER NOT NULL DEFAULT 0,
        -- Where and when it was written.
        file TEXT,
        day INTEGER
    ) STRICT;
    CREATE TABLE entry_field (
        entry INTEGER NOT NULL,
        field TEXT NOT NULL,
        value TEXT NOT NULL,
        PRIMARY KEY (entry, field)
    ) STRICT;
    -- Cells of the workbook that the user changes by hand.
    CREATE TABLE entry_change (
        condition TEXT NOT NULL,
        header TEXT NOT NULL,
        kind TEXT NOT NULL,
        value TEXT NOT NULL,
        PRIMARY KEY (condition, header)
    ) STRICT;
    -- Numbers of written conditions that are no longer listed.
    CREATE TABLE given_number (
        number TEXT PRIMARY KEY
    ) STRICT;
    -- The numbers that any posting's text names.
    CREATE TABLE sap_number (
        number TEXT PRIMARY KEY
    ) STRICT;
",
    "
    -- Drafts of the workbook that were signed.
    CREATE TABLE signed_draft (
        draft TEXT PRIMARY KEY,
        -- The signed row that takes over the terms, or else the draft's new
        -- number and the row it replaces.
        keeps TEXT,
        number TEXT,
        replaces TEXT,
        CHECK ((keeps IS NULL) <> (number IS NULL))
    ) STRICT;
    -- The files of contracts that are not signed yet.
    CREATE TABLE unsigned_contract (
        file TEXT PRIMARY KEY
    ) STRICT;
",
    // Findings about conditions are accepted for each condition. The effect of
    // a single one was not kept, so that of all is the limit.
    "
    CREATE TEMP TABLE whole AS
        SELECT * FROM accepted_finding
        WHERE finding IN ('no base', 'status', 'marker')
            OR finding LIKE 'no row|%' OR finding LIKE 'error|%'
            OR finding LIKE 'service|%' OR finding LIKE 'level order|%'
            OR finding LIKE 'same start|%';
    CREATE TEMP TABLE single AS
        SELECT whole.*, member FROM whole JOIN accepted_member USING (year, quarter, finding);
    DELETE FROM accepted_member WHERE finding IN (SELECT finding FROM whole);
    DELETE FROM accepted_finding WHERE finding IN (SELECT finding FROM whole);
    INSERT INTO accepted_finding
        SELECT year, quarter, finding || '|condition|' || member, reason, accepted_on, effect
        FROM single;
    INSERT INTO accepted_member
        SELECT year, quarter, finding || '|condition|' || member, member FROM single;
    DROP TABLE single;
    DROP TABLE whole;
",
    "
    -- Drafts can also be cancelled: then there is neither a row that takes
    -- over nor a number.
    ALTER TABLE signed_draft RENAME TO old_signed_draft;
    CREATE TABLE signed_draft (
        draft TEXT PRIMARY KEY,
        keeps TEXT,
        number TEXT,
        replaces TEXT,
        CHECK (keeps IS NULL OR number IS NULL)
    ) STRICT;
    INSERT INTO signed_draft SELECT * FROM old_signed_draft ORDER BY rowid;
    DROP TABLE old_signed_draft;
    -- The tickets that are tracked, with what was entered about them.
    CREATE TABLE ticket (
        key TEXT PRIMARY KEY,
        relevant INTEGER,
        cancelled INTEGER,
        entered INTEGER,
        comment TEXT NOT NULL DEFAULT '',
        response TEXT NOT NULL DEFAULT '',
        responded INTEGER,
        -- Whether the last workbook had rows for it.
        had_rows INTEGER
    ) STRICT;
    -- The colleagues' checks: 1 is the first colleague, 2 the second.
    CREATE TABLE ticket_check (
        ticket TEXT NOT NULL REFERENCES ticket (key),
        place INTEGER NOT NULL CHECK (place IN (1, 2)),
        day INTEGER,
        finding TEXT NOT NULL,
        PRIMARY KEY (ticket, place)
    ) STRICT;
    -- The last export of the ticket system.
    CREATE TABLE ticket_export (
        key TEXT PRIMARY KEY,
        summary TEXT NOT NULL,
        kind TEXT NOT NULL,
        status TEXT NOT NULL,
        supplier TEXT NOT NULL,
        post_process TEXT NOT NULL,
        step TEXT NOT NULL
    ) STRICT;
    CREATE TABLE purchaser (
        code TEXT PRIMARY KEY,
        name TEXT NOT NULL
    ) STRICT;
",
    "
    -- How often suppliers send reports; NULL if they do not.
    CREATE TABLE report_sender (
        supplier TEXT PRIMARY KEY,
        rhythm TEXT CHECK (rhythm IN ('monthly', 'quarterly', 'yearly'))
    ) STRICT;
    -- How far a supplier's report for some months of a year is.
    CREATE TABLE report_status (
        supplier TEXT NOT NULL,
        year INTEGER NOT NULL,
        first INTEGER NOT NULL,
        last INTEGER NOT NULL,
        requested INTEGER,
        arrived INTEGER,
        entered INTEGER,
        -- 1 if it is not entered although the workbook has figures.
        is_open INTEGER NOT NULL,
        note TEXT NOT NULL,
        PRIMARY KEY (supplier, year, first, last)
    ) STRICT;
",
    "
    -- Why a ticket has nothing to enter; NULL if it has or nobody said why.
    ALTER TABLE ticket ADD COLUMN no_entry TEXT
        CHECK (no_entry IN ('other contract', 'nothing'));
",
    "
    -- A signed draft now takes the number of the old row, whose terms were
    -- changed before. Those decisions are asked again.
    DELETE FROM entry_change
        WHERE condition IN (SELECT keeps FROM signed_draft WHERE keeps IS NOT NULL);
    DELETE FROM signed_draft WHERE keeps IS NOT NULL;
    -- Rows that do not count while there is a draft, with the draft's ticket.
    CREATE TABLE replaced_row (
        condition TEXT PRIMARY KEY,
        ticket TEXT NOT NULL
    ) STRICT;
    -- Rows that a new contract does not have and that have to be deleted.
    CREATE TABLE dropped_row (
        condition TEXT PRIMARY KEY
    ) STRICT;
",
    "
    -- The columns that the user chose for a value of a contract.
    CREATE TABLE contract_column (
        file TEXT NOT NULL,
        value TEXT NOT NULL,
        label TEXT NOT NULL,
        PRIMARY KEY (file, value, label)
    ) STRICT;
",
    // Each year has its own workbook. Everything before was for 2026.
    "
    ALTER TABLE entry ADD COLUMN year INTEGER NOT NULL DEFAULT 2026;
    ALTER TABLE entry_change RENAME TO old_entry_change;
    CREATE TABLE entry_change (
        year INTEGER NOT NULL,
        condition TEXT NOT NULL,
        header TEXT NOT NULL,
        kind TEXT NOT NULL,
        value TEXT NOT NULL,
        PRIMARY KEY (year, condition, header)
    ) STRICT;
    INSERT INTO entry_change SELECT 2026, condition, header, kind, value
        FROM old_entry_change ORDER BY rowid;
    DROP TABLE old_entry_change;
    ALTER TABLE signed_draft RENAME TO old_signed_draft;
    CREATE TABLE signed_draft (
        year INTEGER NOT NULL,
        draft TEXT NOT NULL,
        keeps TEXT,
        number TEXT,
        replaces TEXT,
        PRIMARY KEY (year, draft),
        CHECK (keeps IS NULL OR number IS NULL)
    ) STRICT;
    INSERT INTO signed_draft SELECT 2026, draft, keeps, number, replaces
        FROM old_signed_draft ORDER BY rowid;
    DROP TABLE old_signed_draft;
    ALTER TABLE replaced_row RENAME TO old_replaced_row;
    CREATE TABLE replaced_row (
        year INTEGER NOT NULL,
        condition TEXT NOT NULL,
        ticket TEXT NOT NULL,
        PRIMARY KEY (year, condition)
    ) STRICT;
    INSERT INTO replaced_row SELECT 2026, condition, ticket FROM old_replaced_row;
    DROP TABLE old_replaced_row;
    ALTER TABLE dropped_row RENAME TO old_dropped_row;
    CREATE TABLE dropped_row (
        year INTEGER NOT NULL,
        condition TEXT NOT NULL,
        PRIMARY KEY (year, condition)
    ) STRICT;
    INSERT INTO dropped_row SELECT 2026, condition FROM old_dropped_row;
    DROP TABLE old_dropped_row;
    ALTER TABLE contract_row RENAME TO old_contract_row;
    CREATE TABLE contract_row (
        year INTEGER NOT NULL,
        condition TEXT NOT NULL,
        member TEXT NOT NULL,
        PRIMARY KEY (year, condition, member)
    ) STRICT;
    INSERT INTO contract_row SELECT 2026, condition, member FROM old_contract_row;
    DROP TABLE old_contract_row;
    ALTER TABLE contract_note RENAME TO old_contract_note;
    CREATE TABLE contract_note (
        year INTEGER NOT NULL,
        finding TEXT NOT NULL,
        note TEXT NOT NULL,
        day INTEGER NOT NULL,
        PRIMARY KEY (year, finding)
    ) STRICT;
    INSERT INTO contract_note SELECT 2026, finding, note, day FROM old_contract_note;
    DROP TABLE old_contract_note;
    -- What is known about a ticket in the workbook of a year.
    CREATE TABLE ticket_year (
        ticket TEXT NOT NULL,
        year INTEGER NOT NULL,
        -- Whether the last workbook of the year had rows for it.
        had_rows INTEGER,
        entered INTEGER,
        -- 1 if the user or the contract says that the year needs rows.
        needed INTEGER NOT NULL,
        PRIMARY KEY (ticket, year)
    ) STRICT;
    INSERT INTO ticket_year
        SELECT key, 2026, had_rows, iif(had_rows = 1, entered, NULL), 0
        FROM ticket WHERE had_rows IS NOT NULL;
    ALTER TABLE ticket DROP COLUMN had_rows;
",
    "
    -- The cells of a written condition, to compare them once it is pasted.
    CREATE TABLE entry_cell (
        entry INTEGER NOT NULL,
        -- 0 for the conditions, 1 for the manual figures.
        sheet INTEGER NOT NULL,
        header TEXT NOT NULL,
        kind TEXT NOT NULL,
        value TEXT NOT NULL,
        -- What the workbook had there.
        old_kind TEXT NOT NULL,
        old_value TEXT NOT NULL,
        PRIMARY KEY (entry, sheet, header)
    ) STRICT;
    -- 1 once the workbook has the condition as it should be.
    ALTER TABLE entry ADD COLUMN done INTEGER NOT NULL DEFAULT 0;
",
    "
    -- The totals had no days, so the file has to be loaded again. Day 0 says so.
    UPDATE sap_file SET last_day = 0;
    DELETE FROM sap_accrual;
    DELETE FROM sap_loose;
    DELETE FROM sap_number;
    DROP TABLE sap_invoiced;
    CREATE TABLE sap_invoiced (
        condition TEXT NOT NULL,
        year INTEGER NOT NULL,
        quarter INTEGER NOT NULL CHECK (quarter BETWEEN 1 AND 4),
        currency TEXT NOT NULL,
        -- In days from 1970-01-01.
        posted_on INTEGER NOT NULL,
        -- Decimal numbers as text.
        amount TEXT NOT NULL,
        euros TEXT NOT NULL,
        PRIMARY KEY (condition, year, quarter, currency, posted_on)
    ) STRICT, WITHOUT ROWID;

    -- The last day whose postings count in a closing, if the user chose it.
    CREATE TABLE closing_cutoff (
        year INTEGER NOT NULL,
        month INTEGER NOT NULL CHECK (month BETWEEN 1 AND 12),
        day INTEGER NOT NULL,
        PRIMARY KEY (year, month)
    ) STRICT;
",
    "
    -- Shared levels and maximums of one year. Those recorded so far are about
    -- the only workbook there was. copied_from is the one of another year
    -- that was taken over.
    ALTER TABLE level_group ADD COLUMN year INTEGER NOT NULL DEFAULT 2026;
    ALTER TABLE level_group ADD COLUMN copied_from INTEGER;
    ALTER TABLE maximum ADD COLUMN year INTEGER NOT NULL DEFAULT 2026;
    ALTER TABLE maximum ADD COLUMN copied_from INTEGER;
    CREATE TABLE own_member (
        -- The levels of a condition can be shared only once a year.
        condition TEXT NOT NULL,
        year INTEGER NOT NULL,
        level_group INTEGER NOT NULL REFERENCES level_group ON DELETE CASCADE,
        PRIMARY KEY (condition, year)
    ) STRICT;
    INSERT INTO own_member SELECT condition, 2026, level_group FROM level_group_member;
    DROP TABLE level_group_member;
    ALTER TABLE own_member RENAME TO level_group_member;

    -- Those of another year that the user has decided about for a year.
    CREATE TABLE agreement_decision (
        is_maximum INTEGER NOT NULL,
        agreement INTEGER NOT NULL,
        year INTEGER NOT NULL,
        PRIMARY KEY (is_maximum, agreement, year)
    ) STRICT;
",
];

/// The current format.
#[expect(clippy::cast_possible_wrap, reason = "there are only some steps")]
pub(crate) const LATEST: i64 = STEPS.len() as i64;

/// The format of a database; 0 for an empty one.
pub(crate) fn format(connection: &Connection) -> rusqlite::Result<i64> {
    connection.pragma_query_value(None, VERSION, |row| row.get(0))
}

/// Gives an empty database an old format.
#[cfg(test)]
pub(crate) fn build(connection: &Connection, format: usize) -> Result<()> {
    for step in STEPS.iter().take(format) {
        connection.execute_batch(step)?;
    }
    connection.pragma_update(None, VERSION, i64::try_from(format)?)?;
    Ok(())
}

/// Brings the database to the current format, or leaves it as it is.
pub(crate) fn migrate(connection: &mut Connection) -> Result<()> {
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .context("the database is in use")?;
    let format = format(&transaction).context("cannot read the database's format")?;
    let done = usize::try_from(format)
        .ok()
        .filter(|done| *done <= STEPS.len())
        .ok_or(StoreError::Newer(format))?;
    for (format, step) in (1_i64..).zip(STEPS).skip(done) {
        transaction
            .execute_batch(step)
            .and_then(|()| transaction.pragma_update(None, VERSION, format))
            .with_context(|| format!("cannot change the database to format {format}"))?;
    }
    transaction.commit().context("cannot save the new format")
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::*;
    use crate::Store;

    #[test]
    fn test_database_survives_reopening() -> Result<()> {
        let folder = env::temp_dir().join(format!("soda-store-{}", process::id()));
        let path = folder.join("new").join("soda.db");
        let result = (|| {
            Store::open(&path)?.save_query("SELECT 1")?;
            Store::open(&path)?.query()
        })();
        fs::remove_dir_all(&folder).context("cannot remove the test folder")?;
        assert_eq!(result?.as_deref(), Some("SELECT 1"));
        Ok(())
    }

    #[test]
    fn test_migrate_keeps_what_an_older_version_saved() -> Result<()> {
        let mut connection = Connection::open_in_memory()?;
        connection.execute_batch(STEPS.first().context("no first step")?)?;
        connection.execute_batch(
            "INSERT INTO setting VALUES ('autoship-query', 'SELECT 1');
             PRAGMA user_version = 1;",
        )?;
        migrate(&mut connection)?;
        let query: String =
            connection.query_row("SELECT value FROM setting", [], |row| row.get(0))?;
        assert_eq!(query, "SELECT 1");
        let choices: i64 =
            connection.query_row("SELECT count(*) FROM report_supplier", [], |row| row.get(0))?;
        assert_eq!(choices, 0);
        Ok(())
    }

    #[test]
    fn test_migrate_keeps_a_reason_for_each_condition() -> Result<()> {
        const BEFORE: usize = 15;
        let mut connection = Connection::open_in_memory()?;
        for step in STEPS.iter().take(BEFORE) {
            connection.execute_batch(step)?;
        }
        connection.execute_batch(
            "INSERT INTO accepted_finding VALUES
                 (2026, 3, 'no base', 'no sales', 7, NULL),
                 (2026, 3, 'period', 'known', 8, NULL),
                 (2026, 2, 'service|acme', 'agreed', 9, '10.5');
             INSERT INTO accepted_member VALUES
                 (2026, 3, 'no base', 'W-1'), (2026, 3, 'no base', 'W-2'),
                 (2026, 3, 'period', 'Info'), (2026, 2, 'service|acme', 'W-1');
             PRAGMA user_version = 15;",
        )?;
        migrate(&mut connection)?;
        let mut statement = connection.prepare(
            "SELECT quarter || ' ' || finding || ' ' || reason || ' ' || accepted_on || ' '
                 || ifnull(effect, '-') || ' ' || member
             FROM accepted_finding JOIN accepted_member USING (year, quarter, finding)
             ORDER BY 1",
        )?;
        let rows = statement.query_map([], |row| row.get(0))?;
        assert_eq!(
            rows.collect::<rusqlite::Result<Vec<String>>>()?,
            [
                "2 service|acme|condition|W-1 agreed 9 10.5 W-1",
                "3 no base|condition|W-1 no sales 7 - W-1",
                "3 no base|condition|W-2 no sales 7 - W-2",
                "3 period known 8 - Info",
            ]
        );
        Ok(())
    }

    #[test]
    fn test_migrate_asks_again_about_drafts_with_an_old_number() -> Result<()> {
        const BEFORE: usize = 19;
        let mut connection = Connection::open_in_memory()?;
        for step in STEPS.iter().take(BEFORE) {
            connection.execute_batch(step)?;
        }
        connection.execute_batch(
            "INSERT INTO signed_draft VALUES
                 ('T-2', 'W-1', NULL, NULL), ('T-1', NULL, 'W-2', NULL), ('T-3', NULL, NULL, NULL);
             INSERT INTO entry_change (condition, header, kind, value)
                 VALUES ('W-1', 'a', 'empty', ''), ('T-1', 'a', 'empty', '');
             PRAGMA user_version = 19;",
        )?;
        migrate(&mut connection)?;
        let read = |query: &str| -> Result<Vec<String>> {
            let mut statement = connection.prepare(query)?;
            let rows = statement.query_map([], |row| row.get(0))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        };
        assert_eq!(
            read("SELECT draft FROM signed_draft ORDER BY draft")?,
            ["T-1", "T-3"]
        );
        assert_eq!(read("SELECT condition FROM entry_change")?, ["T-1"]);
        Ok(())
    }

    #[test]
    fn test_migrate_keeps_signed_drafts() -> Result<()> {
        const BEFORE: usize = 16;
        let mut connection = Connection::open_in_memory()?;
        for step in STEPS.iter().take(BEFORE) {
            connection.execute_batch(step)?;
        }
        connection.execute_batch(
            "INSERT INTO signed_draft VALUES
                 ('T-2', 'W-1', NULL, NULL), ('T-1', NULL, 'W-2', 'W-3');
             PRAGMA user_version = 16;",
        )?;
        migrate(&mut connection)?;
        let mut statement = connection.prepare(
            "SELECT draft || ifnull(keeps, '-') || ifnull(number, '-') || ifnull(replaces, '-')
             FROM signed_draft ORDER BY rowid",
        )?;
        let rows = statement.query_map([], |row| row.get(0))?;
        let rows = rows.collect::<rusqlite::Result<Vec<String>>>()?;
        // Those that keep a number are asked again.
        assert_eq!(rows, ["T-1-W-2W-3"]);
        Ok(())
    }

    #[test]
    fn test_migrate_keeps_tickets_without_a_reason() -> Result<()> {
        const BEFORE: usize = 18;
        let mut connection = Connection::open_in_memory()?;
        for step in STEPS.iter().take(BEFORE) {
            connection.execute_batch(step)?;
        }
        connection.execute_batch(
            "INSERT INTO ticket (key, relevant, comment) VALUES ('ABC-1', 0, 'legal');
             INSERT INTO ticket_check VALUES ('ABC-1', 1, 7, 'good');
             PRAGMA user_version = 18;",
        )?;
        migrate(&mut connection)?;
        let kept: String = connection.query_row(
            "SELECT relevant || comment || finding || ifnull(no_entry, '-')
             FROM ticket JOIN ticket_check ON ticket = key",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(kept, "0legalgood-");
        Ok(())
    }

    #[test]
    fn test_migrate_refuses_a_newer_format() -> Result<()> {
        let mut connection = Connection::open_in_memory()?;
        connection.pragma_update(None, "user_version", 99)?;
        let error = migrate(&mut connection).err().context("it was accepted")?;
        assert_eq!(error.downcast_ref(), Some(&StoreError::Newer(99)));
        Ok(())
    }

    #[test]
    fn test_migrate_asks_for_postings_without_days_again() -> Result<()> {
        const BEFORE: usize = 23;
        let mut connection = Connection::open_in_memory()?;
        for step in STEPS.iter().take(BEFORE) {
            connection.execute_batch(step)?;
        }
        connection.execute_batch(
            "INSERT INTO sap_file VALUES (1, 'sap.xlsx', 20000);
             INSERT INTO sap_invoiced VALUES ('W-1', 2026, 3, 'EUR', '5', '5');
             INSERT INTO sap_number VALUES ('WKZ-9001');
             PRAGMA user_version = 23;",
        )?;
        migrate(&mut connection)?;
        let store = Store { connection };
        assert_eq!(store.sap()?, None);
        assert!(store.is_sap_outdated()?);
        Ok(())
    }

    #[test]
    fn test_migrate_puts_shared_levels_into_2026() -> Result<()> {
        const BEFORE: usize = 24;
        let mut connection = Connection::open_in_memory()?;
        for step in STEPS.iter().take(BEFORE) {
            connection.execute_batch(step)?;
        }
        connection.execute_batch(
            "INSERT INTO level_group VALUES (4, 'EUR');
             INSERT INTO level_group_member VALUES ('W-1', 4), ('W-2', 4);
             INSERT INTO level_group_level VALUES (4, 1, '100');
             INSERT INTO maximum VALUES (7, 'EUR', '50');
             INSERT INTO maximum_member VALUES (7, 'W-1');
             PRAGMA user_version = 24;",
        )?;
        migrate(&mut connection)?;
        let store = Store { connection };
        let recorded = store.recorded(2026)?;
        let (id, group) = recorded.groups.first().context("no group")?;
        assert_eq!((*id, group.members.len(), group.levels.len()), (4, 2, 1));
        assert_eq!(recorded.maximums.len(), 1);
        let other = store.recorded(2027)?;
        assert!(other.groups.is_empty() && other.maximums.is_empty());
        Ok(())
    }

    #[test]
    fn test_migrate_puts_what_was_listed_into_2026() -> Result<()> {
        const BEFORE: usize = 21;
        let mut connection = Connection::open_in_memory()?;
        for step in STEPS.iter().take(BEFORE) {
            connection.execute_batch(step)?;
        }
        connection.execute_batch(
            "INSERT INTO entry (origin) VALUES ('a');
             INSERT INTO entry_change VALUES ('W-2', 'a', 'empty', ''), ('W-1', 'a', 'empty', '');
             INSERT INTO signed_draft VALUES ('T-1', 'W-1', NULL, NULL);
             INSERT INTO replaced_row VALUES ('W-3', 'ABC-1');
             INSERT INTO dropped_row VALUES ('W-4');
             INSERT INTO contract_row VALUES ('bonus', 'W-1');
             INSERT INTO contract_note VALUES ('b', 'agreed', 7);
             INSERT INTO ticket (key, entered, had_rows)
                 VALUES ('ABC-1', 5, 1), ('ABC-2', 6, 0), ('ABC-3', NULL, NULL);
             PRAGMA user_version = 21;",
        )?;
        migrate(&mut connection)?;
        let store = Store { connection };
        let saved = store.entries(2026)?;
        let changes: Vec<_> = saved.changes.iter().map(|own| own.id.as_str()).collect();
        assert_eq!(changes, ["W-2", "W-1"], "in the same order");
        assert_eq!((saved.entries.len(), saved.signed.len()), (1, 1));
        assert_eq!((saved.replaced.len(), saved.dropped.len()), (1, 1));
        let decisions = store.contract_decisions(2026)?;
        assert_eq!((decisions.choices.len(), decisions.notes.len()), (1, 1));
        let tickets = store.tickets()?.tickets;
        let years = |key: &str| {
            let own = tickets.get(key).and_then(|own| own.years.get(&2026));
            own.map(|own| (own.had_rows, own.entered, own.is_needed))
        };
        assert_eq!(years("ABC-1"), Some((Some(true), Some(5), false)));
        assert_eq!(years("ABC-2"), Some((Some(false), None, false)));
        assert_eq!(years("ABC-3"), None);
        Ok(())
    }
}
