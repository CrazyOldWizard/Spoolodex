//! Answering spoken and typed questions about the inventory.

pub mod parser;

use crate::error::AppResult;
use crate::models::{Location, Spool};
use crate::repo;
use crate::voice::parser::{Intent, Query};
use sqlx::{QueryBuilder, SqlitePool};
use std::collections::HashMap;

/// More than this and the spoken answer becomes unlistenable.
const MAX_SPOKEN_ITEMS: usize = 5;

#[derive(Debug)]
pub struct QueryOutcome {
    pub intent: Intent,
    pub answer: String,
    pub spools: Vec<Spool>,
    pub locations: Vec<Location>,
    /// Set when the query actually moved a spool, so the caller can publish it.
    pub moved: Option<(i64, Option<i64>)>,
}

pub async fn answer(pool: &SqlitePool, text: &str) -> AppResult<QueryOutcome> {
    let query = parser::parse(text);

    match query.intent {
        Intent::Unknown => unknown_or_search(pool, text).await,
        Intent::Move => move_spool(pool, &query).await,
        Intent::WhatIsIn => what_is_in(pool, &query).await,
        Intent::WhatBinsHave => what_bins_have(pool, &query, text).await,
        Intent::WhereIs => where_is(pool, &query, text).await,
        Intent::HowMany => how_many(pool, &query).await,
        Intent::CountAll => count_all(pool).await,
        Intent::Unassigned => unassigned(pool).await,
        Intent::List => list(pool, &query, text).await,
    }
}

/// A question is only allowed to say nothing was found once both ways of
/// looking — the parsed slots and a plain search — have come up empty.
async fn matched_spools(pool: &SqlitePool, query: &Query, text: &str) -> AppResult<Vec<Spool>> {
    let found = matching_spools(pool, query).await?;
    if !found.is_empty() {
        return Ok(found);
    }

    search_spools(pool, text).await
}

/// Live spools matching a free-text search, in rank order. The question's own
/// framing is dropped first, so "where is the silk" searches for `silk`.
async fn search_spools(pool: &SqlitePool, text: &str) -> AppResult<Vec<Spool>> {
    let text = searchable(text);
    if text.is_empty() {
        return Ok(Vec::new());
    }

    let ids = repo::search_spool_ids(pool, &text).await?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }

    let mut builder: QueryBuilder<sqlx::Sqlite> =
        QueryBuilder::new("SELECT * FROM spools WHERE retired_at IS NULL AND id IN (");
    let mut separated = builder.separated(", ");
    for id in &ids {
        separated.push_bind(*id);
    }
    builder.push(")");

    let rows = builder.build_query_as::<Spool>().fetch_all(pool).await?;
    let mut by_id: HashMap<i64, Spool> = rows.into_iter().map(|spool| (spool.id, spool)).collect();

    Ok(ids.into_iter().filter_map(|id| by_id.remove(&id)).collect())
}

/// The words worth searching for: the question's framing ("where is the")
/// would otherwise have to appear on the spool itself, and FTS ANDs its terms.
fn searchable(text: &str) -> String {
    const STOP: [&str; 32] = [
        "a",
        "an",
        "and",
        "any",
        "are",
        "at",
        "bin",
        "bins",
        "do",
        "find",
        "for",
        "has",
        "have",
        "how",
        "i",
        "in",
        "is",
        "list",
        "location",
        "locations",
        "many",
        "me",
        "my",
        "of",
        "on",
        "shelf",
        "shelves",
        "show",
        "the",
        "to",
        "what",
        "where",
    ];

    text.split(|c: char| !c.is_alphanumeric() && c != '+' && c != '-')
        .filter(|word| !word.is_empty())
        .filter(|word| !STOP.contains(&word.to_ascii_lowercase().as_str()))
        .collect::<Vec<_>>()
        .join(" ")
}

fn outcome(intent: Intent, answer: String) -> QueryOutcome {
    QueryOutcome {
        intent,
        answer,
        spools: Vec::new(),
        locations: Vec::new(),
        moved: None,
    }
}

fn unknown_answer(text: &str) -> String {
    if text.trim().is_empty() {
        return "I didn't catch that. Try asking where a spool is.".to_string();
    }
    "I couldn't turn that into a question. Try \"what bins have red PLA\" or \"where is the PETG\"."
        .to_string()
}

fn speak_label(spool: &Spool) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if let Some(brand) = spool.brand.as_deref().filter(|s| !s.is_empty()) {
        parts.push(brand);
    }
    if let Some(color) = spool.color_name.as_deref().filter(|s| !s.is_empty()) {
        parts.push(color);
    }
    parts.push(&spool.material);
    parts.join(" ")
}

fn location_phrase(location: Option<&Location>) -> String {
    match location {
        Some(location) => format!("{} ({})", location.name, location.short_code),
        None => "not in any bin".to_string(),
    }
}

/// Join items into a spoken list: "a, b and c".
fn spoken_list(items: &[String]) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        2 => format!("{} and {}", items[0], items[1]),
        _ => {
            let (last, rest) = items.split_last().expect("non-empty");
            format!("{} and {}", rest.join(", "), last)
        }
    }
}

async fn matching_spools(pool: &SqlitePool, query: &Query) -> AppResult<Vec<Spool>> {
    let mut builder: QueryBuilder<sqlx::Sqlite> =
        QueryBuilder::new("SELECT * FROM spools WHERE retired_at IS NULL");

    // A colour word is matched against the palette, so a spool that only has a
    // hex is found too; only an unrecognised word falls back to the column.
    let color_term = query.color.as_deref().and_then(crate::color::lookup);

    if let Some(code) = &query.code {
        builder.push(" AND short_code = ").push_bind(code);
    }
    if let Some(material) = &query.material {
        builder.push(" AND material = ").push_bind(material);
    }
    if let Some(color) = query.color.as_ref().filter(|_| color_term.is_none()) {
        builder
            .push(" AND lower(color_name) LIKE ")
            .push_bind(format!("%{color}%"));
    }
    if let Some(brand) = &query.brand {
        // Match any of the words, so "prusament galaxy" finds "Prusament".
        let word = brand.split_whitespace().next().unwrap_or(brand);
        builder
            .push(" AND (lower(brand) LIKE ")
            .push_bind(format!("%{word}%"))
            .push(" OR lower(color_name) LIKE ")
            .push_bind(format!("%{word}%"))
            .push(" OR lower(notes) LIKE ")
            .push_bind(format!("%{word}%"))
            .push(")");
    }
    if let Some(location) = &query.location {
        match resolve_location(pool, location).await? {
            Some(id) => {
                builder.push(" AND location_id = ").push_bind(id);
            }
            None => return Ok(Vec::new()),
        }
    }

    builder.push(" ORDER BY short_code");

    let mut spools = builder.build_query_as::<Spool>().fetch_all(pool).await?;

    if let Some(term) = color_term {
        spools.retain(|spool| {
            crate::color::matches(
                term,
                spool.color_name.as_deref(),
                spool.color_hex.as_deref(),
            )
        });
    }

    Ok(spools)
}

/// Accepts a short code or a spoken name fragment.
async fn resolve_location(pool: &SqlitePool, text: &str) -> AppResult<Option<i64>> {
    if let Ok(location) = repo::find_location(pool, text).await {
        return Ok(Some(location.id));
    }

    Ok(sqlx::query_scalar::<_, i64>(
        "SELECT id FROM locations WHERE lower(name) LIKE ? ORDER BY length(name) LIMIT 1",
    )
    .bind(format!("%{}%", text.to_lowercase()))
    .fetch_optional(pool)
    .await?)
}

async fn where_is(pool: &SqlitePool, query: &Query, text: &str) -> AppResult<QueryOutcome> {
    let spools = matched_spools(pool, query, text).await?;
    let locations = repo::location_map(pool).await?;

    let answer = if spools.is_empty() {
        "I couldn't find any spool matching that.".to_string()
    } else {
        let phrases: Vec<String> = spools
            .iter()
            .take(MAX_SPOKEN_ITEMS)
            .map(|spool| {
                let location = spool.location_id.and_then(|id| locations.get(&id));
                match location {
                    Some(location) => format!(
                        "{} is in {}",
                        speak_label(spool),
                        location_phrase(Some(location))
                    ),
                    None => format!("{} is not in any bin", speak_label(spool)),
                }
            })
            .collect();
        spoken_list(&phrases) + "."
    };

    let mut result = outcome(Intent::WhereIs, answer);
    result.spools = spools;
    result.locations = locations.into_values().collect();
    Ok(result)
}

async fn what_bins_have(pool: &SqlitePool, query: &Query, text: &str) -> AppResult<QueryOutcome> {
    let spools = matched_spools(pool, query, text).await?;
    let locations = repo::location_map(pool).await?;

    let mut grouped: HashMap<Option<i64>, Vec<String>> = HashMap::new();
    for spool in &spools {
        grouped
            .entry(spool.location_id)
            .or_default()
            .push(speak_label(spool));
    }

    let answer = if spools.is_empty() {
        "No spools match that.".to_string()
    } else {
        let mut phrases = Vec::new();
        let mut ids: Vec<_> = grouped.keys().copied().collect();
        ids.sort_by_key(|id| id.unwrap_or(i64::MAX));

        for id in ids {
            let names = grouped.get(&id).cloned().unwrap_or_default();
            match id.and_then(|id| locations.get(&id)) {
                Some(location) => phrases.push(format!(
                    "{} has {}",
                    location_phrase(Some(location)),
                    spoken_list(&names)
                )),
                None => phrases.push(format!("not in any bin: {}", spoken_list(&names))),
            }
        }
        spoken_list(&phrases) + "."
    };

    let mut result = outcome(Intent::WhatBinsHave, answer);
    result.spools = spools;
    result.locations = locations.into_values().collect();
    Ok(result)
}

async fn what_is_in(pool: &SqlitePool, query: &Query) -> AppResult<QueryOutcome> {
    let Some(reference) = query.location.as_deref() else {
        return Ok(outcome(
            Intent::WhatIsIn,
            "Which location? Try \"what is in BIN-0001\".".to_string(),
        ));
    };

    let location = match repo::find_location(pool, reference).await {
        Ok(location) => location,
        Err(_) => match resolve_location(pool, reference).await? {
            Some(id) => repo::find_location(pool, &id.to_string()).await?,
            None => {
                return Ok(outcome(
                    Intent::WhatIsIn,
                    format!("I don't know a location called {reference}."),
                ))
            }
        },
    };

    let spools = sqlx::query_as::<_, Spool>(
        "SELECT * FROM spools WHERE location_id = ? AND retired_at IS NULL ORDER BY short_code",
    )
    .bind(location.id)
    .fetch_all(pool)
    .await?;

    let answer = if spools.is_empty() {
        format!("{} is empty.", location_phrase(Some(&location)))
    } else {
        let names: Vec<String> = spools.iter().map(speak_label).collect();
        format!(
            "{} has {}: {}.",
            location_phrase(Some(&location)),
            plural(spools.len(), "spool", "spools"),
            spoken_list(&names)
        )
    };

    let mut result = outcome(Intent::WhatIsIn, answer);
    result.spools = spools;
    result.locations = vec![location];
    Ok(result)
}

async fn how_many(pool: &SqlitePool, query: &Query) -> AppResult<QueryOutcome> {
    let spools = matching_spools(pool, query).await?;
    let what = describe_filter(query);

    let answer = if what.is_empty() {
        format!("You have {}.", plural(spools.len(), "spool", "spools"))
    } else {
        format!(
            "You have {} {} {}.",
            spools.len(),
            what,
            if spools.len() == 1 { "spool" } else { "spools" }
        )
    };

    let mut result = outcome(Intent::HowMany, answer);
    result.spools = spools;
    Ok(result)
}

async fn count_all(pool: &SqlitePool) -> AppResult<QueryOutcome> {
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM spools WHERE retired_at IS NULL")
        .fetch_one(pool)
        .await?;
    let unassigned: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM spools WHERE location_id IS NULL AND retired_at IS NULL",
    )
    .fetch_one(pool)
    .await?;

    Ok(outcome(
        Intent::CountAll,
        format!(
            "You have {}, {} of them not in a bin.",
            plural(total as usize, "spool", "spools"),
            unassigned
        ),
    ))
}

async fn unassigned(pool: &SqlitePool) -> AppResult<QueryOutcome> {
    let spools = sqlx::query_as::<_, Spool>(
        "SELECT * FROM spools WHERE location_id IS NULL AND retired_at IS NULL ORDER BY short_code",
    )
    .fetch_all(pool)
    .await?;

    let answer = if spools.is_empty() {
        "Every spool is in a bin.".to_string()
    } else {
        let names: Vec<String> = spools
            .iter()
            .take(MAX_SPOKEN_ITEMS)
            .map(speak_label)
            .collect();
        format!(
            "{} not in a bin: {}.",
            plural(spools.len(), "spool is", "spools are"),
            spoken_list(&names)
        )
    };

    let mut result = outcome(Intent::Unassigned, answer);
    result.spools = spools;
    Ok(result)
}

async fn list(pool: &SqlitePool, query: &Query, text: &str) -> AppResult<QueryOutcome> {
    let spools = matched_spools(pool, query, text).await?;
    let locations = repo::location_map(pool).await?;

    Ok(list_outcome(spools, locations))
}

/// The answer for "here is a set of spools", shared by a plain list and by a
/// question that only made sense once it was treated as a search.
fn list_outcome(spools: Vec<Spool>, locations: HashMap<i64, Location>) -> QueryOutcome {
    let answer = if spools.is_empty() {
        "Nothing matches that.".to_string()
    } else {
        let names: Vec<String> = spools
            .iter()
            .take(MAX_SPOKEN_ITEMS)
            .map(|spool| {
                let location = spool.location_id.and_then(|id| locations.get(&id));
                format!("{} in {}", speak_label(spool), location_phrase(location))
            })
            .collect();
        format!(
            "Found {}: {}.",
            plural(spools.len(), "spool", "spools"),
            spoken_list(&names)
        )
    };

    let mut result = outcome(Intent::List, answer);
    result.spools = spools;
    result.locations = locations.into_values().collect();
    result
}

/// A question the parser could not classify still becomes a search. Only when
/// that search is empty too does the guidance message come back.
async fn unknown_or_search(pool: &SqlitePool, text: &str) -> AppResult<QueryOutcome> {
    let spools = search_spools(pool, text).await?;
    if spools.is_empty() {
        return Ok(outcome(Intent::Unknown, unknown_answer(text)));
    }

    let locations = repo::location_map(pool).await?;
    Ok(list_outcome(spools, locations))
}

async fn move_spool(pool: &SqlitePool, query: &Query) -> AppResult<QueryOutcome> {
    let (Some(code), Some(target_ref)) = (query.code.as_deref(), query.location.as_deref()) else {
        return Ok(outcome(
            Intent::Move,
            "Say it as \"move SP-0001 to BIN-0002\".".to_string(),
        ));
    };

    let spool = repo::find_spool(pool, code).await?;
    let target = match repo::find_location(pool, target_ref).await {
        Ok(location) => location,
        Err(_) => match resolve_location(pool, target_ref).await? {
            Some(id) => repo::find_location(pool, &id.to_string()).await?,
            None => {
                return Ok(outcome(
                    Intent::Move,
                    format!("I don't know a location called {target_ref}."),
                ))
            }
        },
    };

    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE spools SET location_id = ?, updated_at = datetime('now') WHERE id = ?")
        .bind(target.id)
        .bind(spool.id)
        .execute(&mut *tx)
        .await?;
    repo::record_move(
        &mut tx,
        spool.id,
        spool.location_id,
        Some(target.id),
        "voice",
    )
    .await?;
    tx.commit().await?;

    let answer = format!(
        "Moved {} to {}.",
        speak_label(&spool),
        location_phrase(Some(&target))
    );

    let mut result = outcome(Intent::Move, answer);
    result.moved = Some((spool.id, Some(target.id)));
    result.spools = vec![spool];
    result.locations = vec![target];
    Ok(result)
}

fn plural(count: usize, one: &str, many: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {many}")
    }
}

fn describe_filter(query: &Query) -> String {
    let mut parts = Vec::new();
    if let Some(color) = &query.color {
        parts.push(color.clone());
    }
    if let Some(material) = &query.material {
        parts.push(material.clone());
    }
    if let Some(brand) = &query.brand {
        parts.push(brand.clone());
    }
    if parts.is_empty() {
        String::new()
    } else {
        parts.join(" ")
    }
}
