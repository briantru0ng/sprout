//! thin safe wrapper over the system's sqlcipher, which is sqlite with encrypted files.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use crate::crypto::{Key, to_hex};
use std::slice::from_raw_parts;
use std::ptr::null_mut;

const OK: c_int = 0;
const ROW: c_int = 100;
const DONE: c_int = 101;
const INTEGER: c_int = 1;
const NULL: c_int = 5;
/// tells sqlite to copy bound text before the call returns
const TRANSIENT: isize = -1;

#[link(name = "sqlcipher")]
unsafe extern "C" {
    fn sqlite3_open(path: *const c_char, db: *mut *mut c_void) -> c_int;
    fn sqlite3_key(db: *mut c_void, key: *const c_void, len: c_int) -> c_int;
    fn sqlite3_close(db: *mut c_void) -> c_int;
    fn sqlite3_errmsg(db: *mut c_void) -> *const c_char;
    fn sqlite3_exec(
        db: *mut c_void,
        sql: *const c_char,
        callback: *const c_void,
        arg: *mut c_void,
        error: *mut *mut c_char,
    ) -> c_int;
    fn sqlite3_prepare_v2(
        db: *mut c_void,
        sql: *const c_char,
        len: c_int,
        stmt: *mut *mut c_void,
        tail: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_finalize(stmt: *mut c_void) -> c_int;
    fn sqlite3_step(stmt: *mut c_void) -> c_int;
    fn sqlite3_changes(db: *mut c_void) -> c_int;
    fn sqlite3_bind_parameter_count(stmt: *mut c_void) -> c_int;
    fn sqlite3_bind_null(stmt: *mut c_void, index: c_int) -> c_int;
    fn sqlite3_bind_int64(stmt: *mut c_void, index: c_int, value: i64) -> c_int;
    fn sqlite3_bind_text(
        stmt: *mut c_void,
        index: c_int,
        text: *const c_char,
        len: c_int,
        destructor: isize,
    ) -> c_int;
    fn sqlite3_column_count(stmt: *mut c_void) -> c_int;
    fn sqlite3_column_type(stmt: *mut c_void, column: c_int) -> c_int;
    fn sqlite3_column_int64(stmt: *mut c_void, column: c_int) -> i64;
    fn sqlite3_column_text(stmt: *mut c_void, column: c_int) -> *const u8;
    fn sqlite3_column_bytes(stmt: *mut c_void, column: c_int) -> c_int;
}

/// a value going into or out of a query.
#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Null,
    Int(i64),
    Text(String),
}

impl From<i64> for Val {
    fn from(number: i64) -> Val {
        Val::Int(number)
    }
}

impl From<bool> for Val {
    fn from(flag: bool) -> Val {
        Val::Int(i64::from(flag))
    }
}

impl From<&str> for Val {
    fn from(text: &str) -> Val {
        Val::Text(text.to_string())
    }
}

impl From<String> for Val {
    fn from(text: String) -> Val {
        Val::Text(text)
    }
}

impl<T: Into<Val>> From<Option<T>> for Val {
    fn from(value: Option<T>) -> Val {
        value.map_or(Val::Null, Into::into)
    }
}

/// one result row.
#[derive(Debug)]
pub struct Row(Vec<Val>);

impl Row {
    /// an integer column, 0 when null.
    pub fn int(&self, column: usize) -> i64 {
        self.opt_int(column).unwrap_or(0)
    }

    /// an integer column that may be null.
    pub fn opt_int(&self, column: usize) -> Option<i64> {
        match self.0.get(column) {
            Some(Val::Int(number)) => Some(*number),
            _ => None,
        }
    }

    /// a text column, empty when null.
    pub fn text(&self, column: usize) -> String {
        self.opt_text(column).unwrap_or_default()
    }

    /// a text column that may be null.
    pub fn opt_text(&self, column: usize) -> Option<String> {
        match self.0.get(column) {
            Some(Val::Text(text)) => Some(text.clone()),
            _ => None,
        }
    }
}

/// an open database.
pub struct Db(*mut c_void);

// safety: the handle is only ever used behind a mutex, one thread at a time
unsafe impl Send for Db {}

impl Drop for Db {
    fn drop(&mut self) {
        // safety: all statements are finalized before their function returns
        unsafe { sqlite3_close(self.0) };
    }
}

/// finalizes a prepared statement however the function ends.
struct Statement(*mut c_void);

impl Drop for Statement {
    fn drop(&mut self) {
        // safety: the pointer came from sqlite3_prepare_v2 and is finalized once
        unsafe { sqlite3_finalize(self.0) };
    }
}

impl Db {
    /// opens or creates an encrypted database file.
    pub fn open(path: &str, key: &Key) -> Result<Db, String> {
        let path = CString::new(path).map_err(|_| "bad database path")?;
        let mut handle = null_mut();
        // safety: the path is nul-terminated and the handle is closed by drop, even on error
        let code = unsafe { sqlite3_open(path.as_ptr(), &mut handle) };
        let db = Db(handle);
        if code != OK {
            return Err(db.error());
        }
        // this form means the key is used as it is, without stretching it like a password
        let key = format!("x'{}'", to_hex(key));
        // safety: the key is live for the length passed, and sqlcipher copies it
        let code = unsafe { sqlite3_key(db.0, key.as_ptr().cast(), key.len() as c_int) };
        if code != OK {
            return Err(db.error());
        }
        // plain sqlite knows no such setting and would quietly store everything readable
        if db.rows("PRAGMA cipher_version", &[])?.is_empty() {
            return Err("this build can't encrypt the database".into());
        }
        // the first read is where a wrong key shows
        db.rows("SELECT COUNT(*) FROM sqlite_master", &[])
            .map_err(|e| {
                format!(
                    "can't open the database. was SPROUT_KEY changed, or is it not encrypted? ({e})"
                )
            })?;
        // sorting must not spill readable rows into temporary files
        db.exec("PRAGMA temp_store = MEMORY")?;
        Ok(db)
    }

    /// sqlite's description of the last failure.
    fn error(&self) -> String {
        // safety: errmsg returns a nul-terminated string that we copy straight away
        let text = unsafe { CStr::from_ptr(sqlite3_errmsg(self.0)) };
        format!("database: {}", text.to_string_lossy())
    }

    /// runs one or more statements that take no values.
    pub fn exec(&self, sql: &str) -> Result<(), String> {
        let sql = CString::new(sql).map_err(|_| "sql contains a nul byte")?;
        // safety: the sql is nul-terminated, and null means no callback or error output
        let code =
            unsafe { sqlite3_exec(self.0, sql.as_ptr(), null_mut(), null_mut(), null_mut()) };
        if code == OK {
            Ok(())
        } else {
            Err(self.error())
        }
    }

    /// prepares one statement and binds its values.
    fn prepare(&self, sql: &str, values: &[Val]) -> Result<Statement, String> {
        let text = CString::new(sql).map_err(|_| "sql contains a nul byte")?;
        let mut handle = null_mut();
        // safety: the sql is nul-terminated, -1 means read up to that nul
        let code =
            unsafe { sqlite3_prepare_v2(self.0, text.as_ptr(), -1, &mut handle, null_mut()) };
        let statement = Statement(handle);
        if code != OK {
            return Err(self.error());
        }
        // safety: the statement is live for all of these calls
        if unsafe { sqlite3_bind_parameter_count(handle) } as usize != values.len() {
            return Err(format!("wrong number of values for: {sql}"));
        }
        for (i, value) in values.iter().enumerate() {
            let index = i as c_int + 1;
            // safety: text pointers are valid for the given length and sqlite copies them
            let code = unsafe {
                match value {
                    Val::Null => sqlite3_bind_null(handle, index),
                    Val::Int(number) => sqlite3_bind_int64(handle, index, *number),
                    Val::Text(text) => {
                        let len = c_int::try_from(text.len()).map_err(|_| "text too long")?;
                        sqlite3_bind_text(handle, index, text.as_ptr().cast(), len, TRANSIENT)
                    }
                }
            };
            if code != OK {
                return Err(self.error());
            }
        }
        Ok(statement)
    }

    /// runs a statement and returns how many rows it changed.
    pub fn run(&self, sql: &str, values: &[Val]) -> Result<usize, String> {
        let statement = self.prepare(sql, values)?;
        // safety: the statement and handle are live
        match unsafe { sqlite3_step(statement.0) } {
            DONE | ROW => Ok(unsafe { sqlite3_changes(self.0) } as usize),
            _ => Err(self.error()),
        }
    }

    /// runs a query and collects every row.
    pub fn rows(&self, sql: &str, values: &[Val]) -> Result<Vec<Row>, String> {
        let statement = self.prepare(sql, values)?;
        let mut rows = Vec::new();
        loop {
            // safety: the statement is live
            match unsafe { sqlite3_step(statement.0) } {
                ROW => rows.push(read_row(&statement)),
                DONE => return Ok(rows),
                _ => return Err(self.error()),
            }
        }
    }

    /// runs the work in a transaction: all of it lands, or none of it.
    pub fn atomic<T>(&self, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        self.exec("BEGIN IMMEDIATE")?;
        let result = work().and_then(|value| self.exec("COMMIT").map(|()| value));
        if result.is_err() {
            // the original error is the useful one, so a failed rollback stays quiet
            let _ = self.exec("ROLLBACK");
        }
        result
    }
}

/// copies the current row out of sqlite's memory.
fn read_row(statement: &Statement) -> Row {
    let handle = statement.0;
    // safety: the statement is on a row, columns are in range, and text is copied
    // before the next step could invalidate it
    unsafe {
        let count = sqlite3_column_count(handle);
        Row((0..count)
            .map(|column| match sqlite3_column_type(handle, column) {
                NULL => Val::Null,
                INTEGER => Val::Int(sqlite3_column_int64(handle, column)),
                _ => {
                    let start = sqlite3_column_text(handle, column);
                    let len = sqlite3_column_bytes(handle, column) as usize;
                    if start.is_null() {
                        return Val::Null;
                    }
                    Val::Text(String::from_utf8_lossy(from_raw_parts(start, len)).into_owned())
                }
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::{Db, Val};

    #[test]
    fn stores_and_reads_values() {
        let db = Db::open(":memory:", &[7; 32]).expect("opens");
        db.exec("CREATE TABLE t (a, b, c)").expect("creates");
        let tricky = "x'); DROP TABLE t; --🍕";
        let values = [Val::Int(-5), tricky.into(), Val::Null];
        assert_eq!(db.run("INSERT INTO t VALUES (?, ?, ?)", &values), Ok(1));
        let rows = db.rows("SELECT a, b, c FROM t", &[]).expect("reads");
        assert_eq!((rows[0].int(0), rows[0].text(1)), (-5, tricky.to_string()));
        assert_eq!(rows[0].opt_text(2), None);
    }

    #[test]
    fn failed_work_leaves_nothing_behind() {
        let db = Db::open(":memory:", &[7; 32]).expect("opens");
        db.exec("CREATE TABLE t (a)").expect("creates");
        let result: Result<(), String> = db.atomic(|| {
            db.run("INSERT INTO t VALUES (1)", &[])?;
            Err("stop".into())
        });
        assert_eq!(result, Err("stop".into()));
        assert_eq!(db.rows("SELECT * FROM t", &[]).expect("reads").len(), 0);
        assert!(db.run("INSERT INTO t VALUES (?)", &[]).is_err());
        assert!(db.rows("SELECT * FROM missing", &[]).is_err());
    }
}
