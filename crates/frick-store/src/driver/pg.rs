//! The Postgres arm of the [`SqlDriver`](super::SqlDriver) seam (FR-242),
//! ported from `apps/server/src/storage/pg-sql-driver.ts`.
//!
//! Stores write SQLite-flavoured SQL with `?` positional placeholders; this
//! adapter [`rewrite_placeholders`] rewrites `?`→`$1, $2, …` and runs it on a
//! `deadpool_postgres` pool. Parameter normalization and result-shape mapping
//! are kept identical to the SQLite arm so the 20 stores behave the same on
//! both backends.
//!
//! Parameter + result conventions (TS `bindParams` / the BIGINT type parser):
//!   - Booleans already arrive as `Integer(1|0)` from the stores (flag columns
//!     are INTEGER/BIGINT on PG, never BOOLEAN), and `Null` → typed NULL.
//!   - `Blob` → BYTEA.
//!   - `int8`/`int4`/`int2` decode to [`SqlValue::Integer`] (mirroring the TS
//!     `pg.types.setTypeParser(20, Number)` so BIGINT round-trips like SQLite's
//!     numeric affinity), `float8`/`float4` → [`SqlValue::Real`],
//!     `text`/`varchar`/`bpchar` → [`SqlValue::Text`], `bytea` →
//!     [`SqlValue::Blob`], `bool` → `Integer(1|0)`, SQL NULL → [`SqlValue::Null`].

use deadpool_postgres::{Config, Object, Pool, Runtime};
use futures_util::TryStreamExt;
use tokio_postgres::NoTls;
use tokio_postgres::types::{IsNull, ToSql, Type, to_sql_checked};

use crate::error::StoreError;

use super::{RunResult, SqlRow, SqlValue};

/// Rewrite anonymous `?` placeholders to Postgres `$n` positionals, left to
/// right. `?` characters inside single-quoted string literals are left alone —
/// the Frick store SQL never embeds a literal `?`, but the guard keeps the
/// rewrite robust if one is ever added. `''` (an escaped quote inside a
/// literal) is handled implicitly by the double-toggle: the two quotes flip the
/// `in_string` flag off then back on, so the run stays "inside a string".
///
/// Pure and DB-free — unit-tested exhaustively below.
#[must_use]
pub fn rewrite_placeholders(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut n = 0u32;
    let mut in_string = false;
    for ch in sql.chars() {
        if ch == '\'' {
            in_string = !in_string;
            out.push(ch);
            continue;
        }
        if ch == '?' && !in_string {
            n += 1;
            out.push('$');
            // `n` is a positive integer; `itoa`-free formatting via `push_str`.
            out.push_str(&n.to_string());
            continue;
        }
        out.push(ch);
    }
    out
}

/// The Postgres driver: a `deadpool` connection pool. The pool connects lazily
/// (deadpool only opens a connection on first checkout), so construction stays
/// cheap and side-effect-free, like the TS `new Pool({connectionString})`.
pub struct PostgresDriver {
    pool: Pool,
}

impl PostgresDriver {
    /// Build the pool from a connection string. CI is localhost, so `NoTls`.
    pub fn connect(database_url: &str) -> Result<Self, StoreError> {
        let mut config = Config::new();
        config.url = Some(database_url.to_string());
        let pool = config
            .create_pool(Some(Runtime::Tokio1), NoTls)
            .map_err(|err| StoreError::driver(format!("postgres pool: {err}")))?;
        Ok(Self { pool })
    }

    pub(crate) async fn atomic_objects(
        &self,
        app: &str,
        mutations: &[crate::object_batch::PreparedMutation],
        now: i64,
    ) -> Result<Vec<crate::ObjectBatchResult>, StoreError> {
        use crate::object_batch::PreparedAction;
        let mut client = self.checkout().await?;
        let tx = client.transaction().await.map_err(pg_error)?;
        // A table write lock also protects absent-key predicates and excludes
        // legacy object writers. Conservative portable first implementation.
        tx.batch_execute("LOCK TABLE objects IN SHARE ROW EXCLUSIVE MODE")
            .await
            .map_err(pg_error)?;
        for m in mutations {
            let row = tx.query_opt("SELECT app_id,version::bigint FROM objects WHERE tenant_id=$1 AND object_type=$2 AND object_id=$3", &[&m.tenant,&m.kind,&m.id]).await.map_err(pg_error)?;
            let current = row
                .as_ref()
                .map(|r| (r.get::<_, String>(0), r.get::<_, i64>(1)));
            m.validate_current(app, current.as_ref().map(|(a, v)| (a.as_str(), *v)))?;
            if let Some(g) = &m.guard {
                let packed=tx.query_opt("SELECT packed FROM objects WHERE tenant_id=$1 AND object_type=$2 AND object_id=$3",&[&m.tenant,&m.kind,&m.id]).await.map_err(pg_error)?.map(|r|r.get::<_,Vec<u8>>(0));
                if packed != g.packed {
                    return Err(StoreError::ObjectAccessChanged);
                }
                if let Some((owner, user)) = &g.grant {
                    let grant=tx.query_opt("SELECT id FROM grants WHERE tenant_id=$1 AND record_type=$2 AND record_id=$3 AND owner_user_id=$4 AND grantee_user_id=$5 AND permission='write' AND revoked_at IS NULL LIMIT 1 FOR SHARE",&[&m.tenant,&m.kind,&m.id,owner,user]).await.map_err(pg_error)?;
                    if grant.is_none() {
                        return Err(StoreError::ObjectAccessChanged);
                    }
                }
            }
        }
        let now = crate::stores::blob_bytes::iso_from_epoch_ms(now);
        for m in mutations {
            match &m.action {
                PreparedAction::Check => {}
                PreparedAction::Delete => {
                    tx.execute("DELETE FROM objects WHERE app_id=$1 AND tenant_id=$2 AND object_type=$3 AND object_id=$4", &[&app,&m.tenant,&m.kind,&m.id]).await.map_err(pg_error)?;
                }
                PreparedAction::Upsert(packed) => {
                    let version = m.expected.unwrap_or(0) + 1;
                    tx.execute("INSERT INTO objects(app_id,tenant_id,object_type,object_id,version,packed,updated_at) VALUES($1,$2,$3,$4,$5::bigint,$6,$7) ON CONFLICT(tenant_id,object_type,object_id) DO UPDATE SET version=excluded.version,packed=excluded.packed,updated_at=excluded.updated_at", &[&app,&m.tenant,&m.kind,&m.id,&version,packed,&now]).await.map_err(pg_error)?;
                }
            }
        }
        tx.commit().await.map_err(pg_error)?;
        Ok(mutations
            .iter()
            .map(crate::object_batch::PreparedMutation::outcome)
            .collect())
    }

    /// Check out a pooled client (for the transaction path).
    pub(super) async fn checkout(&self) -> Result<Object, StoreError> {
        self.pool
            .get()
            .await
            .map_err(|err| StoreError::driver(format!("postgres checkout: {err}")))
    }

    pub(super) async fn get(
        &self,
        sql: &str,
        params: &[SqlValue],
    ) -> Result<Option<SqlRow>, StoreError> {
        let client = self.checkout().await?;
        query_one(&client, sql, params).await
    }

    pub(super) async fn all(
        &self,
        sql: &str,
        params: &[SqlValue],
    ) -> Result<Vec<SqlRow>, StoreError> {
        let client = self.checkout().await?;
        query_all(&client, sql, params).await
    }

    pub(super) async fn run(
        &self,
        sql: &str,
        params: &[SqlValue],
    ) -> Result<RunResult, StoreError> {
        let client = self.checkout().await?;
        run_query(&client, sql, params).await
    }

    pub(super) async fn exec(&self, sql: &str) -> Result<(), StoreError> {
        let client = self.checkout().await?;
        client_batch(&client, sql).await
    }
}

/// A transaction-scoped executor bound to a single checked-out client, exactly
/// like the TS `txClient`. Every statement runs on that one connection so the
/// open `BEGIN`/`COMMIT` wrap them; nested `transaction()` calls reuse it via
/// [`PostgresExec::reborrow`].
pub struct PostgresExec<'a> {
    client: &'a tokio_postgres::Client,
}

impl<'a> PostgresExec<'a> {
    pub(super) fn new(client: &'a tokio_postgres::Client) -> Self {
        Self { client }
    }

    /// Re-borrow the same client for a nested (reused) transaction scope.
    pub(super) fn reborrow(&self) -> PostgresExec<'a> {
        PostgresExec {
            client: self.client,
        }
    }

    pub(super) async fn get(
        &self,
        sql: &str,
        params: &[SqlValue],
    ) -> Result<Option<SqlRow>, StoreError> {
        query_one(self.client, sql, params).await
    }

    pub(super) async fn all(
        &self,
        sql: &str,
        params: &[SqlValue],
    ) -> Result<Vec<SqlRow>, StoreError> {
        query_all(self.client, sql, params).await
    }

    pub(super) async fn run(
        &self,
        sql: &str,
        params: &[SqlValue],
    ) -> Result<RunResult, StoreError> {
        run_query(self.client, sql, params).await
    }

    pub(super) async fn exec(&self, sql: &str) -> Result<(), StoreError> {
        client_batch(self.client, sql).await
    }
}

/// Multi-statement SQL via the simple-query protocol (no params), mirroring the
/// TS `exec()` / the migration runner's `BEGIN`/`COMMIT`/`ROLLBACK` and DDL.
pub(super) async fn client_batch(
    client: &tokio_postgres::Client,
    sql: &str,
) -> Result<(), StoreError> {
    client.batch_execute(sql).await.map_err(pg_error)
}

async fn query_all(
    client: &tokio_postgres::Client,
    sql: &str,
    params: &[SqlValue],
) -> Result<Vec<SqlRow>, StoreError> {
    let rewritten = rewrite_placeholders(sql);
    let bound = bind_params(params);
    let refs = bound_refs(&bound);
    let rows = client.query(&rewritten, &refs).await.map_err(pg_error)?;
    rows.iter().map(decode_row).collect()
}

async fn query_one(
    client: &tokio_postgres::Client,
    sql: &str,
    params: &[SqlValue],
) -> Result<Option<SqlRow>, StoreError> {
    let mut rows = query_all(client, sql, params).await?;
    if rows.is_empty() {
        Ok(None)
    } else {
        Ok(Some(rows.swap_remove(0)))
    }
}

async fn run_query(
    client: &tokio_postgres::Client,
    sql: &str,
    params: &[SqlValue],
) -> Result<RunResult, StoreError> {
    let rewritten = rewrite_placeholders(sql);
    let bound = bind_params(params);
    let refs = bound_refs(&bound);
    // Run via `query` (not `execute`) so a `RETURNING id` row is available:
    // Postgres has no rowid, so a caller needing the generated key appends
    // `RETURNING id` and we surface it here; otherwise 0 (TS `run()`).
    let stream = client.query_raw(&rewritten, refs).await.map_err(pg_error)?;
    tokio::pin!(stream);
    let mut first_id = None;
    while let Some(row) = stream.try_next().await.map_err(pg_error)? {
        first_id.get_or_insert_with(|| row_id(&row));
    }
    let changes = stream.rows_affected().unwrap_or(0);
    let last_insert_rowid = first_id.unwrap_or(0);
    Ok(RunResult {
        changes,
        last_insert_rowid,
    })
}

/// The `id` column of a `RETURNING id` row, decoded as i64 (BIGINT or INTEGER),
/// or 0 when the row has no `id` column. Mirrors the TS `firstRow.id`.
fn row_id(row: &tokio_postgres::Row) -> i64 {
    let Some((index, _)) = row
        .columns()
        .iter()
        .enumerate()
        .find(|(_, column)| column.name() == "id")
    else {
        return 0;
    };
    match *row.columns()[index].type_() {
        Type::INT8 => row.try_get::<_, Option<i64>>(index).ok().flatten(),
        Type::INT4 => row
            .try_get::<_, Option<i32>>(index)
            .ok()
            .flatten()
            .map(i64::from),
        Type::INT2 => row
            .try_get::<_, Option<i16>>(index)
            .ok()
            .flatten()
            .map(i64::from),
        _ => None,
    }
    .unwrap_or(0)
}

/// Decode one `tokio_postgres::Row` into a [`SqlRow`] by column name and type.
fn decode_row(row: &tokio_postgres::Row) -> Result<SqlRow, StoreError> {
    let mut columns = Vec::with_capacity(row.columns().len());
    for (index, column) in row.columns().iter().enumerate() {
        let value = decode_value(row, index, column)?;
        columns.push((column.name().to_string(), value));
    }
    Ok(SqlRow::from_columns(columns))
}

fn decode_value(
    row: &tokio_postgres::Row,
    index: usize,
    column: &tokio_postgres::Column,
) -> Result<SqlValue, StoreError> {
    let column_type = column.type_();
    let value = match *column_type {
        // int8 decodes as i64 — mirrors the TS BIGINT(OID 20)→Number parser, so
        // `expires_at`, identity ids, etc. round-trip the same as under SQLite.
        Type::INT8 => row
            .try_get::<_, Option<i64>>(index)
            .map_err(pg_error)?
            .map_or(SqlValue::Null, SqlValue::Integer),
        Type::INT4 => row
            .try_get::<_, Option<i32>>(index)
            .map_err(pg_error)?
            .map_or(SqlValue::Null, |value| SqlValue::Integer(i64::from(value))),
        Type::INT2 => row
            .try_get::<_, Option<i16>>(index)
            .map_err(pg_error)?
            .map_or(SqlValue::Null, |value| SqlValue::Integer(i64::from(value))),
        Type::FLOAT8 => row
            .try_get::<_, Option<f64>>(index)
            .map_err(pg_error)?
            .map_or(SqlValue::Null, SqlValue::Real),
        Type::FLOAT4 => row
            .try_get::<_, Option<f32>>(index)
            .map_err(pg_error)?
            .map_or(SqlValue::Null, |value| SqlValue::Real(f64::from(value))),
        Type::BOOL => row
            .try_get::<_, Option<bool>>(index)
            .map_err(pg_error)?
            .map_or(SqlValue::Null, SqlValue::from_bool),
        Type::BYTEA => row
            .try_get::<_, Option<Vec<u8>>>(index)
            .map_err(pg_error)?
            .map_or(SqlValue::Null, SqlValue::Blob),
        Type::TEXT | Type::VARCHAR | Type::BPCHAR | Type::NAME => row
            .try_get::<_, Option<String>>(index)
            .map_err(pg_error)?
            .map_or(SqlValue::Null, SqlValue::Text),
        ref other => {
            return Err(StoreError::driver(format!(
                "postgres column '{}' has unsupported type {} (oid {})",
                column.name(),
                other.name(),
                other.oid()
            )));
        }
    };
    Ok(value)
}

/// An owned, `tokio_postgres`-bindable copy of each parameter. Booleans already
/// arrive as `Integer(1|0)` from the stores (TS `bindParams`), so there is no
/// boolean case here.
enum Bound {
    Null,
    Integer(PgInt),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

fn bind_params(params: &[SqlValue]) -> Vec<Bound> {
    params
        .iter()
        .map(|value| match value {
            SqlValue::Null => Bound::Null,
            SqlValue::Integer(v) => Bound::Integer(PgInt(*v)),
            SqlValue::Real(v) => Bound::Real(*v),
            SqlValue::Text(v) => Bound::Text(v.clone()),
            SqlValue::Blob(v) => Bound::Blob(v.clone()),
        })
        .collect()
}

/// An integer parameter that serializes to whatever width the target column
/// expects (`int2`/`int4`/`int8`). `tokio_postgres` binds each parameter with
/// the column's inferred type and is strict about the Rust↔SQL width — unlike
/// node-postgres, which sent params as text for the server to coerce — so a
/// bare `i64` is rejected by an `INTEGER` (`int4`) column with "error
/// serializing parameter". The store binds every integer as `i64` (its only
/// integer kind); this wrapper narrows it to the column's width at bind time so
/// it works against the framework migrations' `INTEGER` columns unchanged.
#[derive(Debug)]
struct PgInt(i64);

impl ToSql for PgInt {
    fn to_sql(
        &self,
        ty: &Type,
        out: &mut bytes::BytesMut,
    ) -> Result<IsNull, Box<dyn std::error::Error + Sync + Send>> {
        match *ty {
            Type::INT8 => self.0.to_sql(ty, out),
            Type::INT4 => i32::try_from(self.0)
                .map_err(|_| pg_int_range_error(self.0, "int4"))?
                .to_sql(ty, out),
            Type::INT2 => i16::try_from(self.0)
                .map_err(|_| pg_int_range_error(self.0, "int2"))?
                .to_sql(ty, out),
            ref other => Err(format!(
                "integer parameter {} cannot bind to Postgres type {}",
                self.0,
                other.name()
            )
            .into()),
        }
    }

    fn accepts(ty: &Type) -> bool {
        matches!(*ty, Type::INT2 | Type::INT4 | Type::INT8)
    }

    to_sql_checked!();
}

fn pg_int_range_error(value: i64, target: &str) -> Box<dyn std::error::Error + Sync + Send> {
    format!("integer {value} out of range for Postgres {target}").into()
}

fn bound_refs(bound: &[Bound]) -> Vec<&(dyn ToSql + Sync)> {
    bound
        .iter()
        .map(|value| match value {
            // A typed NULL: `Option::<i64>::None` binds NULL with a concrete
            // type the server can coerce to any column type at the planner.
            Bound::Null => &NULL_PARAM as &(dyn ToSql + Sync),
            Bound::Integer(v) => v as &(dyn ToSql + Sync),
            Bound::Real(v) => v as &(dyn ToSql + Sync),
            Bound::Text(v) => v as &(dyn ToSql + Sync),
            Bound::Blob(v) => v as &(dyn ToSql + Sync),
        })
        .collect()
}

/// An untyped SQL NULL that binds to a column of any type. `tokio_postgres`
/// checks `ToSql::accepts` client-side before sending, so a *typed* NULL (e.g.
/// `Option::<i64>::None`, which only accepts `int8`) is rejected for a TEXT or
/// BYTEA column with "error serializing parameter". This NULL accepts every
/// type and serializes as SQL NULL, so a single shared instance suffices for
/// every `Null` parameter regardless of the target column.
#[derive(Debug)]
struct PgNull;

impl ToSql for PgNull {
    fn to_sql(
        &self,
        _ty: &Type,
        _out: &mut bytes::BytesMut,
    ) -> Result<IsNull, Box<dyn std::error::Error + Sync + Send>> {
        Ok(IsNull::Yes)
    }

    fn accepts(_ty: &Type) -> bool {
        true
    }

    to_sql_checked!();
}

static NULL_PARAM: PgNull = PgNull;

// Takes the error by value so it can be used directly as `.map_err(pg_error)`,
// matching the `StoreError::sqlite` pattern.
#[allow(clippy::needless_pass_by_value)]
fn pg_error(err: tokio_postgres::Error) -> StoreError {
    StoreError::driver(err.to_string())
}

#[cfg(test)]
mod tests {
    use super::rewrite_placeholders;

    #[test]
    fn rewrites_no_params_unchanged() {
        assert_eq!(rewrite_placeholders("SELECT 1"), "SELECT 1");
        assert_eq!(
            rewrite_placeholders("SELECT * FROM t WHERE n = 5"),
            "SELECT * FROM t WHERE n = 5"
        );
    }

    #[test]
    fn rewrites_single_param() {
        assert_eq!(
            rewrite_placeholders("SELECT * FROM t WHERE id = ?"),
            "SELECT * FROM t WHERE id = $1"
        );
    }

    #[test]
    fn rewrites_multiple_params_left_to_right() {
        assert_eq!(
            rewrite_placeholders("INSERT INTO t (a, b, c) VALUES (?, ?, ?)"),
            "INSERT INTO t (a, b, c) VALUES ($1, $2, $3)"
        );
        assert_eq!(
            rewrite_placeholders("UPDATE t SET a = ?, b = ? WHERE id = ?"),
            "UPDATE t SET a = $1, b = $2 WHERE id = $3"
        );
    }

    #[test]
    fn skips_question_mark_inside_string_literal() {
        // A `?` inside a single-quoted literal is left alone; the real param
        // after it still numbers from $1.
        assert_eq!(
            rewrite_placeholders("SELECT * FROM t WHERE label = 'why?' AND id = ?"),
            "SELECT * FROM t WHERE label = 'why?' AND id = $1"
        );
        // A literal that is only a `?`.
        assert_eq!(
            rewrite_placeholders("INSERT INTO t (q) VALUES ('?')"),
            "INSERT INTO t (q) VALUES ('?')"
        );
    }

    #[test]
    fn handles_escaped_quote_double_toggle() {
        // `''` is an escaped quote inside the literal: the run stays "in
        // string", so the `?` between the escaped quotes is NOT rewritten, and
        // the trailing `?` outside is $1.
        assert_eq!(
            rewrite_placeholders("SELECT 'it''s a ?' AS x WHERE id = ?"),
            "SELECT 'it''s a ?' AS x WHERE id = $1"
        );
        // Two adjacent literals separated by a param.
        assert_eq!(
            rewrite_placeholders("SELECT 'a' || ? || 'b''c'"),
            "SELECT 'a' || $1 || 'b''c'"
        );
    }

    #[test]
    fn params_before_and_after_literals_number_continuously() {
        assert_eq!(
            rewrite_placeholders("SELECT ? , 'lit?lit' , ? , 'x' , ?"),
            "SELECT $1 , 'lit?lit' , $2 , 'x' , $3"
        );
    }

    #[test]
    fn empty_string_is_unchanged() {
        assert_eq!(rewrite_placeholders(""), "");
    }

    #[test]
    fn double_digit_param_indices() {
        let sql = std::iter::repeat_n("?", 12).collect::<Vec<_>>().join(",");
        let rewritten = rewrite_placeholders(&sql);
        assert_eq!(
            rewritten, "$1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12",
            "params past 9 keep numbering"
        );
    }
}
