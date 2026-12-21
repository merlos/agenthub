use crate::model::{ApplicationProviderStats, ApplicationStats, TokenBucket, TokenSummary};
use chrono::{Datelike, Months, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;

const AGGREGATES: &str = "COUNT(*), COALESCE(SUM(tokens_in),0), COALESCE(SUM(tokens_out),0),
    COALESCE(AVG(CASE WHEN duration_ms > 0 THEN tokens_out * 1000.0 / duration_ms END),0)";

fn summary(row: &rusqlite::Row<'_>, offset: usize) -> rusqlite::Result<TokenSummary> {
    let requests: u64 = row.get(offset)?;
    let tokens_in: u64 = row.get(offset + 1)?;
    let tokens_out: u64 = row.get(offset + 2)?;
    let total_tokens = tokens_in + tokens_out;
    Ok(TokenSummary {
        requests,
        tokens_in,
        tokens_out,
        total_tokens,
        average_tokens: if requests == 0 {
            0.0
        } else {
            total_tokens as f64 / requests as f64
        },
        average_tokens_per_second: row.get(offset + 3)?,
    })
}

fn boundary(date: NaiveDate) -> String {
    format!("{date}T00:00:00")
}

fn buckets(
    connection: &Connection,
    id: &str,
    dates: Vec<NaiveDate>,
    monthly: bool,
    today: NaiveDate,
) -> anyhow::Result<Vec<TokenBucket>> {
    let length = if monthly { 7 } else { 10 };
    let mut query = connection.prepare(&format!(
        "SELECT substr(created_at,1,{length}),{AGGREGATES}
         FROM requests WHERE application_id=? AND created_at>=? AND created_at<? GROUP BY 1 ORDER BY 1"
    ))?;
    let values: HashMap<String, TokenSummary> = query
        .query_map(
            params![id, boundary(dates[0]), boundary(today.succ_opt().unwrap())],
            |row| Ok((row.get(0)?, summary(row, 1)?)),
        )?
        .collect::<Result<_, _>>()?;
    Ok(dates
        .into_iter()
        .map(|date| {
            let key = date.to_string()[..length].to_string();
            TokenBucket {
                date: key.clone(),
                usage: values.get(&key).cloned().unwrap_or_default(),
            }
        })
        .collect())
}

pub fn stats(
    connection: &Connection,
    id: &str,
    today: NaiveDate,
) -> anyhow::Result<ApplicationStats> {
    let name: String = connection
        .query_row("SELECT name FROM applications WHERE id=?", [id], |row| {
            row.get(0)
        })
        .optional()?
        .ok_or_else(|| anyhow::anyhow!("Application not found"))?;
    let historical = connection.query_row(
        &format!("SELECT {AGGREGATES} FROM requests WHERE application_id=?"),
        [id],
        |row| summary(row, 0),
    )?;
    let mut query = connection.prepare(&format!(
        "SELECT r.provider_id,COALESCE(p.name,'Unavailable'),{AGGREGATES}
         FROM requests r LEFT JOIN providers p ON p.id=r.provider_id
         WHERE r.application_id=? GROUP BY r.provider_id,p.name
         ORDER BY SUM(r.tokens_in+r.tokens_out) DESC,2"
    ))?;
    let providers = query
        .query_map([id], |row| {
            Ok(ApplicationProviderStats {
                provider_id: row.get(0)?,
                provider_name: row.get(1)?,
                usage: summary(row, 2)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    let daily = (0..30)
        .map(|offset| today - chrono::Duration::days(29 - offset))
        .collect();
    let month = today.with_day(1).unwrap();
    let monthly = (0..12)
        .map(|offset| month.checked_sub_months(Months::new(11 - offset)).unwrap())
        .collect();
    Ok(ApplicationStats {
        application_id: id.to_string(),
        application_name: name,
        historical,
        providers,
        daily: buckets(connection, id, daily, false, today)?,
        monthly: buckets(connection, id, monthly, true, today)?,
    })
}
