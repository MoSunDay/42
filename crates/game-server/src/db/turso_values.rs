//! Pure-Rust Turso parameter binding, typed row decoding, and transient error classification.

use std::borrow::Cow;

use turso::{Error as TursoError, Row as RawRow, Value as TursoValue};

/// Returns `true` for transient MVCC / lock errors that should be rolled back and retried.
pub fn is_retryable_turso_error(err: &TursoError) -> bool {
    match err {
        TursoError::Busy(_) | TursoError::BusySnapshot(_) => true,
        TursoError::Error(msg) => {
            let low = msg.to_ascii_lowercase();
            low.contains("conflict")
                || low.contains("busy")
                || low.contains("locked")
                || low.contains("write-write")
        }
        _ => false,
    }
}

pub trait ToTursoValue {
    fn to_turso_value(&self) -> TursoValue;
}

impl ToTursoValue for TursoValue {
    fn to_turso_value(&self) -> TursoValue {
        self.clone()
    }
}

macro_rules! impl_int_to_turso {
    ($($t:ty),+ $(,)?) => {
        $(impl ToTursoValue for $t {
            fn to_turso_value(&self) -> TursoValue {
                TursoValue::Integer(*self as i64)
            }
        })+
    };
}
impl_int_to_turso!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);

impl ToTursoValue for f32 {
    fn to_turso_value(&self) -> TursoValue {
        TursoValue::Real(f64::from(*self))
    }
}
impl ToTursoValue for f64 {
    fn to_turso_value(&self) -> TursoValue {
        TursoValue::Real(*self)
    }
}
impl ToTursoValue for bool {
    fn to_turso_value(&self) -> TursoValue {
        TursoValue::Integer(if *self { 1 } else { 0 })
    }
}
impl ToTursoValue for str {
    fn to_turso_value(&self) -> TursoValue {
        TursoValue::Text(self.to_string())
    }
}
impl ToTursoValue for String {
    fn to_turso_value(&self) -> TursoValue {
        TursoValue::Text(self.clone())
    }
}
impl ToTursoValue for Cow<'_, str> {
    fn to_turso_value(&self) -> TursoValue {
        TursoValue::Text(self.as_ref().to_string())
    }
}
impl ToTursoValue for [u8] {
    fn to_turso_value(&self) -> TursoValue {
        TursoValue::Blob(self.to_vec())
    }
}
impl ToTursoValue for Vec<u8> {
    fn to_turso_value(&self) -> TursoValue {
        TursoValue::Blob(self.clone())
    }
}
impl<T: ToTursoValue + ?Sized> ToTursoValue for &T {
    fn to_turso_value(&self) -> TursoValue {
        (**self).to_turso_value()
    }
}
impl<T: ToTursoValue> ToTursoValue for Option<T> {
    fn to_turso_value(&self) -> TursoValue {
        match self {
            Some(v) => v.to_turso_value(),
            None => TursoValue::Null,
        }
    }
}

pub trait SqlParams {
    fn into_turso_values(self) -> Vec<TursoValue>;
}

impl SqlParams for () {
    fn into_turso_values(self) -> Vec<TursoValue> {
        Vec::new()
    }
}
impl SqlParams for Vec<TursoValue> {
    fn into_turso_values(self) -> Vec<TursoValue> {
        self
    }
}
impl SqlParams for &[TursoValue] {
    fn into_turso_values(self) -> Vec<TursoValue> {
        self.to_vec()
    }
}
impl SqlParams for [TursoValue; 0] {
    fn into_turso_values(self) -> Vec<TursoValue> {
        Vec::new()
    }
}
impl SqlParams for &[TursoValue; 0] {
    fn into_turso_values(self) -> Vec<TursoValue> {
        Vec::new()
    }
}

macro_rules! impl_array_sql_params {
    ($($n:literal),+ $(,)?) => {
        $(
            impl<T: ToTursoValue> SqlParams for [T; $n] {
                fn into_turso_values(self) -> Vec<TursoValue> {
                    self.iter().map(ToTursoValue::to_turso_value).collect()
                }
            }
            impl<T: ToTursoValue> SqlParams for &[T; $n] {
                fn into_turso_values(self) -> Vec<TursoValue> {
                    self.iter().map(ToTursoValue::to_turso_value).collect()
                }
            }
        )+
    };
}
impl_array_sql_params!(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12);

/// Heterogeneous positional SQL parameter macro (drop-in replacement for `rusqlite::params!`).
#[macro_export]
macro_rules! sql_params {
    () => {
        Vec::<::turso::Value>::new()
    };
    ($($param:expr),+ $(,)?) => {
        vec![$($crate::db::ToTursoValue::to_turso_value(&$param)),+]
    };
}

pub trait FromTursoValue: Sized {
    fn from_turso_value(val: &TursoValue) -> Result<Self, TursoError>;
}

impl FromTursoValue for i64 {
    fn from_turso_value(val: &TursoValue) -> Result<Self, TursoError> {
        match val {
            TursoValue::Integer(i) => Ok(*i),
            TursoValue::Real(f) => Ok(*f as i64),
            other => Err(TursoError::ConversionFailure(format!("expected i64, got {other:?}"))),
        }
    }
}

macro_rules! impl_int_from_turso {
    ($($t:ty),+ $(,)?) => {
        $(impl FromTursoValue for $t {
            fn from_turso_value(val: &TursoValue) -> Result<Self, TursoError> {
                Ok(i64::from_turso_value(val)? as $t)
            }
        })+
    };
}
impl_int_from_turso!(i32, u64, u32, u16, u8);

impl FromTursoValue for f64 {
    fn from_turso_value(val: &TursoValue) -> Result<Self, TursoError> {
        match val {
            TursoValue::Real(f) => Ok(*f),
            TursoValue::Integer(i) => Ok(*i as f64),
            other => Err(TursoError::ConversionFailure(format!("expected f64, got {other:?}"))),
        }
    }
}
impl FromTursoValue for bool {
    fn from_turso_value(val: &TursoValue) -> Result<Self, TursoError> {
        Ok(i64::from_turso_value(val)? != 0)
    }
}
impl FromTursoValue for String {
    fn from_turso_value(val: &TursoValue) -> Result<Self, TursoError> {
        match val {
            TursoValue::Text(s) => Ok(s.clone()),
            TursoValue::Integer(i) => Ok(i.to_string()),
            other => Err(TursoError::ConversionFailure(format!("expected String, got {other:?}"))),
        }
    }
}
impl FromTursoValue for Vec<u8> {
    fn from_turso_value(val: &TursoValue) -> Result<Self, TursoError> {
        match val {
            TursoValue::Blob(b) => Ok(b.clone()),
            other => Err(TursoError::ConversionFailure(format!("expected Blob, got {other:?}"))),
        }
    }
}
impl<T: FromTursoValue> FromTursoValue for Option<T> {
    fn from_turso_value(val: &TursoValue) -> Result<Self, TursoError> {
        match val {
            TursoValue::Null => Ok(None),
            other => T::from_turso_value(other).map(Some),
        }
    }
}

/// Column index marker allowing both `r.get(0)` and `r.get::<_, i64>(0)`.
pub trait ColIndex {
    #[allow(clippy::wrong_self_convention)]
    fn as_usize(self) -> usize;
}

impl ColIndex for usize {
    fn as_usize(self) -> usize {
        self
    }
}

/// Materialized row returned by `TursoConn` / `TursoStmt`.
#[derive(Debug, Clone)]
pub struct TursoRow {
    values: Vec<TursoValue>,
}

impl TursoRow {
    pub(crate) fn from_raw(row: &RawRow) -> Result<Self, TursoError> {
        let count = row.column_count();
        let mut values = Vec::with_capacity(count);
        for i in 0..count {
            values.push(row.get_value(i)?);
        }
        Ok(Self { values })
    }

    pub fn get<I: ColIndex, T: FromTursoValue>(&self, idx: I) -> Result<T, TursoError> {
        let i = idx.as_usize();
        let val = self.values.get(i).ok_or_else(|| {
            TursoError::Misuse(format!("column {i} out of bounds ({})", self.values.len()))
        })?;
        T::from_turso_value(val)
    }
}

/// Ergonomic `.optional()` adapter turning `TursoError::QueryReturnedNoRows` into `Ok(None)`.
pub trait OptionalExtension<T> {
    fn optional(self) -> Result<Option<T>, TursoError>;
}

impl<T> OptionalExtension<T> for Result<T, TursoError> {
    fn optional(self) -> Result<Option<T>, TursoError> {
        match self {
            Ok(v) => Ok(Some(v)),
            Err(TursoError::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e),
        }
    }
}
