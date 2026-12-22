//! Quest lines from the game client's data tables, as published by wago.tools.
//!
//! `QuestLine` names the quest lines, `QuestLineXQuest` maps them to quests with an order.
//! Columns are found by header name, because their position changes between game builds.

use std::collections::BTreeMap;

use crate::{Error, Result, check_status, send};

const API: &str = "wago.tools";
const BASE: &str = "https://wago.tools/db2";

/// A quest line with its quests in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestLine {
    pub id: u32,
    pub name: String,
    pub quests: Vec<u32>,
}

/// All quest lines that have at least one quest, by id.
#[derive(Debug, Clone, Default)]
pub struct QuestLines {
    pub lines: BTreeMap<u32, QuestLine>,
}

impl QuestLines {
    pub fn get(&self, id: u32) -> Option<&QuestLine> {
        self.lines.get(&id)
    }

    /// Quest lines whose name contains `query` (case-insensitive) or whose id starts with it.
    pub fn search<'a>(&'a self, query: &str) -> impl Iterator<Item = &'a QuestLine> {
        let query = query.trim().to_lowercase();
        self.lines.values().filter(move |l| {
            query.is_empty()
                || l.name.to_lowercase().contains(&query)
                || l.id.to_string().starts_with(&query)
        })
    }

    /// Build from the two CSV exports.
    pub fn from_csv(quest_line_csv: &str, quest_line_x_quest_csv: &str) -> Result<Self> {
        let names = parse_names(quest_line_csv)?;
        let mut quests: BTreeMap<u32, Vec<(u32, u32)>> = BTreeMap::new();
        let mut reader = csv::Reader::from_reader(quest_line_x_quest_csv.as_bytes());
        let header = reader.headers().map_err(data_err)?.clone();
        let line_col = column(&header, "QuestLineID")?;
        let quest_col = column(&header, "QuestID")?;
        let order_col = column(&header, "OrderIndex")?;
        for record in reader.records() {
            let record = record.map_err(data_err)?;
            let (Some(line), Some(quest), Some(order)) = (
                number(&record, line_col),
                number(&record, quest_col),
                number(&record, order_col),
            ) else {
                continue;
            };
            if quest > 0 {
                quests.entry(line).or_default().push((order, quest));
            }
        }
        let lines = quests
            .into_iter()
            .map(|(id, mut entries)| {
                entries.sort_unstable();
                let mut ordered: Vec<u32> = Vec::with_capacity(entries.len());
                for (_, q) in entries {
                    if !ordered.contains(&q) {
                        ordered.push(q);
                    }
                }
                let name = names
                    .get(&id)
                    .filter(|n| !n.is_empty())
                    .cloned()
                    .unwrap_or_else(|| format!("Quest line {id}"));
                (
                    id,
                    QuestLine {
                        id,
                        name,
                        quests: ordered,
                    },
                )
            })
            .collect();
        Ok(QuestLines { lines })
    }
}

fn parse_names(csv_text: &str) -> Result<BTreeMap<u32, String>> {
    let mut reader = csv::Reader::from_reader(csv_text.as_bytes());
    let header = reader.headers().map_err(data_err)?.clone();
    let id_col = column(&header, "ID")?;
    let name_col = column(&header, "Name_lang")?;
    let mut out = BTreeMap::new();
    for record in reader.records() {
        let record = record.map_err(data_err)?;
        if let Some(id) = number(&record, id_col) {
            out.insert(id, record.get(name_col).unwrap_or("").trim().to_owned());
        }
    }
    Ok(out)
}

fn column(header: &csv::StringRecord, name: &str) -> Result<usize> {
    header
        .iter()
        .position(|h| h == name)
        .ok_or_else(|| Error::Data {
            api: API,
            message: format!("column {name} missing"),
        })
}

fn number(record: &csv::StringRecord, col: usize) -> Option<u32> {
    record.get(col)?.trim().parse().ok()
}

fn data_err(e: csv::Error) -> Error {
    Error::Data {
        api: API,
        message: e.to_string(),
    }
}

/// Download both tables and build the index.
pub async fn fetch_quest_lines(http: &reqwest::Client) -> Result<QuestLines> {
    let get = |table: &'static str| async move {
        let resp = send(http.get(format!("{BASE}/{table}/csv"))).await?;
        check_status(API, resp, &[])?
            .text()
            .await
            .map_err(Error::from)
    };
    let names = get("QuestLine").await?;
    let quests = get("QuestLineXQuest").await?;
    QuestLines::from_csv(&names, &quests)
}
