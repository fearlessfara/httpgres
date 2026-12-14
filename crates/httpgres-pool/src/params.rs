//! Text-format parameters that accept any PostgreSQL type (Neon-compatible).

use bytes::BytesMut;
use std::error::Error;
use tokio_postgres::types::{to_sql_checked, Format, IsNull, ToSql, Type};

/// Bind a JSON/text parameter the way Neon does: always text format, any PG type.
///
/// Borrows the parameter text so hot paths do not clone `String`s into a second
/// owned buffer before Bind.
#[derive(Debug, Clone, Copy)]
pub struct AnyTextParam<'a>(pub Option<&'a str>);

impl<'a> ToSql for AnyTextParam<'a> {
    fn to_sql(
        &self,
        _ty: &Type,
        out: &mut BytesMut,
    ) -> Result<IsNull, Box<dyn Error + Sync + Send>> {
        match self.0 {
            None => Ok(IsNull::Yes),
            Some(s) => {
                out.extend_from_slice(s.as_bytes());
                Ok(IsNull::No)
            }
        }
    }

    fn accepts(_ty: &Type) -> bool {
        true
    }

    fn encode_format(&self, _ty: &Type) -> Format {
        Format::Text
    }

    to_sql_checked!();
}
