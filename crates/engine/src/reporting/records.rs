//! One client account's runs as the records screens read them (brief ALG-8b E1, E2): their fills, paper and live
//! (brief ALG-9b E1), replayed into trades with the grouping the runs service keeps, which trade each fill belongs to,
//! and the spot when each step filled.

use std::collections::HashMap;

use domain::trades::{RunTrades, Trade};
use jiff::Timestamp;
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::brokers::paper::Fill;
use crate::platform::config::TradingMode;
use crate::runs::Published;
use crate::runs::trades::{self, Marks, Replayed};

/// A run of the account, as the screens name it (rule A6: its name opens it on Running strategies).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunName {
    pub run_id: Uuid,
    pub run_number: i32,
    pub label: String,
    pub instrument: String,
    pub stopped: bool,
    /// Its mode now (brief ALG-9 B1); each row keeps the mode it was made in (9b rule A3).
    pub mode: TradingMode,
}

/// The account's runs in the order of Running strategies (rule B1).
pub fn runs_of(published: &Published, account_id: Uuid) -> Vec<RunName> {
    published
        .runs
        .iter()
        .filter(|card| card.account_id == account_id)
        .map(|card| RunName {
            run_id: card.run_id,
            run_number: card.run_number,
            label: card.label.clone(),
            instrument: card.instrument.clone(),
            stopped: card.stopped_at.is_some(),
            mode: TradingMode::parse(card.mode).unwrap_or_default(),
        })
        .collect()
}

/// The Mode filter's SQL value (9b rule A2): `paper`, `live`, or none for All.
pub fn mode_text(mode: Option<TradingMode>) -> Option<&'static str> {
    mode.map(TradingMode::as_str)
}

/// The first live order on the account and its run (9b PICK 134: Trade history's default From), if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FirstLive {
    pub at: Timestamp,
    pub run_id: Uuid,
    pub run_label: String,
}

pub async fn first_live(pool: &PgPool, account_id: Uuid, runs: &[RunName]) -> Result<Option<FirstLive>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT written_at, run_id FROM live_order WHERE account_id = $1 ORDER BY written_at, created_at LIMIT 1",
    )
    .bind(account_id)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let run_id: Uuid = row.try_get("run_id")?;
    Ok(Some(FirstLive {
        at: row.try_get::<jiff_sqlx::Timestamp, _>("written_at")?.to_jiff(),
        run_id,
        run_label: label_of(runs, run_id),
    }))
}

/// The label of a run; a run the screens do not know (it cannot happen: runs are never deleted) by its number.
pub fn label_of(runs: &[RunName], run_id: Uuid) -> String {
    runs.iter()
        .find(|run| run.run_id == run_id)
        .map_or_else(|| format!("Run {}", run_id.simple()), |run| run.label.clone())
}

/// Every fill of some runs, replayed into their trades.
#[derive(Debug, Clone, Default)]
pub struct AccountRecords {
    /// Oldest first.
    pub fills: Vec<Fill>,
    pub replayed: Replayed,
    pub marks: Marks,
    trade_of_fill: HashMap<Uuid, u32>,
    trade_of_order: HashMap<Uuid, u32>,
    trades_of_decision: HashMap<(Uuid, i64), Vec<u32>>,
}

impl AccountRecords {
    /// Reads the runs' whole history, paper and live: a run numbers its trades from its first (PICK 53), on through a
    /// change of mode (9b PICK 132), as the runs service does.
    pub async fn read(pool: &PgPool, run_ids: &[Uuid]) -> Result<Self, sqlx::Error> {
        let fills = trades::read_all_fills(pool, run_ids).await?;
        let roles = trades::read_all_roles(pool, run_ids).await?;
        let marks = trades::read_marks(pool, run_ids).await?;
        let replayed = trades::replay(&fills, &roles, &marks);
        Ok(Self::from_replayed(fills, replayed, marks))
    }

    pub fn from_replayed(fills: Vec<Fill>, replayed: Replayed, marks: Marks) -> Self {
        let mut trade_of_fill = HashMap::new();
        let mut trade_of_order = HashMap::new();
        let mut trades_of_decision: HashMap<(Uuid, i64), Vec<u32>> = HashMap::new();
        for (run_id, run_trades) in &replayed.trades {
            let order = replayed.order.get(run_id);
            for trade in run_trades.trades() {
                for part in &trade.parts {
                    let numbers = trades_of_decision.entry((*run_id, part.decision_id)).or_default();
                    if !numbers.contains(&trade.number) {
                        numbers.push(trade.number);
                    }
                    for share in &part.fills {
                        if let Some(fill) = order.and_then(|order| order.get(share.fill)).and_then(|at| fills.get(*at))
                        {
                            trade_of_fill.entry(fill.fill_id).or_insert(trade.number);
                            if let Some(order_id) = fill.order_id {
                                trade_of_order.entry(order_id).or_insert(trade.number);
                            }
                        }
                    }
                }
            }
        }
        for numbers in trades_of_decision.values_mut() {
            numbers.sort_unstable();
        }
        Self { fills, replayed, marks, trade_of_fill, trade_of_order, trades_of_decision }
    }

    pub fn trades_of(&self, run_id: Uuid) -> Option<&RunTrades> {
        self.replayed.trades.get(&run_id)
    }

    /// The trade a fill belongs to: the one its units opened or closed (the first, when a square-off of Check
    /// positions closed units of two).
    pub fn trade_of_fill(&self, fill_id: Uuid) -> Option<u32> {
        self.trade_of_fill.get(&fill_id).copied()
    }

    /// The trade an order's fills belong to (a live order filled in parts names it once per execution).
    pub fn trade_of_order(&self, order_id: Uuid) -> Option<u32> {
        self.trade_of_order.get(&order_id).copied()
    }

    /// The trade an order belongs to when it did not fill (rule C1): the trade of its decision; of a reverse's two
    /// trades, the new one for its opening and the old one for its close.
    pub fn trade_of_decision(&self, run_id: Uuid, decision_id: i64, is_opening: bool) -> Option<u32> {
        let numbers = self.trades_of_decision.get(&(run_id, decision_id))?;
        if is_opening { numbers.last().copied() } else { numbers.first().copied() }
    }

    /// The fill behind a part's share (`FillShare::fill`).
    pub fn fill(&self, run_id: Uuid, number: usize) -> Option<&Fill> {
        let at = *self.replayed.order.get(&run_id)?.get(number)?;
        self.fills.get(at)
    }

    /// A trade's mode (9b rule E1): all its fills have one, because Modify squares off before a run's mode changes;
    /// `None` for a trade with no fill yet (a position just taken by Check positions).
    pub fn trade_mode(&self, run_id: Uuid, trade: &Trade) -> Option<TradingMode> {
        trade.parts.iter().flat_map(|part| &part.fills).find_map(|share| self.fill(run_id, share.fill)).map(Fill::mode)
    }
}

/// The spot when each step's fills came in (brief ALG-8b E4, E7), by run, decision and step (`Step::as_str`): from the
/// step's event, which names it from part 8b on, else from the opening's order intent (spot when it was priced).
pub async fn read_spots(
    pool: &PgPool,
    run_ids: &[Uuid],
    decision_ids: &[i64],
) -> Result<HashMap<(Uuid, i64, String), Decimal>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT run_id, decision_id, details->>'step' AS step, details->>'spot' AS spot, 1 AS rank FROM run_event \
          WHERE decision_id = ANY($1) AND run_id = ANY($2) AND details->>'step' IS NOT NULL \
            AND details->>'spot' IS NOT NULL \
         UNION ALL \
         SELECT run_id, decision_id, step, spot::text AS spot, 2 AS rank FROM order_intent \
          WHERE decision_id = ANY($1) AND run_id = ANY($2) AND spot IS NOT NULL \
         ORDER BY rank",
    )
    .bind(decision_ids)
    .bind(run_ids)
    .fetch_all(pool)
    .await?;
    let mut spots = HashMap::new();
    for row in rows {
        let spot: String = row.try_get("spot")?;
        let Ok(spot) = spot.parse::<Decimal>() else {
            continue;
        };
        let key = (row.try_get("run_id")?, row.try_get("decision_id")?, row.try_get::<String, _>("step")?);
        spots.entry(key).or_insert(spot);
    }
    Ok(spots)
}

/// A numeric column read as text (the codebase reads every numeric this way).
pub fn decimal(row: &sqlx::postgres::PgRow, name: &str) -> Result<Decimal, sqlx::Error> {
    let text: String = row.try_get(name)?;
    text.parse().map_err(|e: rust_decimal::Error| sqlx::Error::Decode(Box::new(e)))
}

pub fn optional_decimal(row: &sqlx::postgres::PgRow, name: &str) -> Result<Option<Decimal>, sqlx::Error> {
    let text: Option<String> = row.try_get(name)?;
    text.map(|text| text.parse().map_err(|e: rust_decimal::Error| sqlx::Error::Decode(Box::new(e)))).transpose()
}

/// How far a live limit stood from the best price it came from, in % to one place (9b C1: "best ask 182.45 + 1%"),
/// worked out from the two prices the order stored (rule A5): the order keeps no copy of the run's room, which Modify
/// can change later. The tick's rounding can put it a little above the run's room on a cheap contract.
pub fn room_percent(limit: Option<Decimal>, best: Option<Decimal>) -> Option<Decimal> {
    let (limit, best) = (limit?, best?);
    if best <= Decimal::ZERO {
        return None;
    }
    Some(((limit - best).abs() * Decimal::ONE_HUNDRED / best).round_dp(1).normalize())
}

#[cfg(test)]
mod tests {
    use rust_decimal::Decimal;

    use super::room_percent;

    fn price(text: &str) -> Option<Decimal> {
        Some(text.parse().expect("a price"))
    }

    #[test]
    fn u_c1_a_limits_room_is_worked_out_from_its_two_stored_prices() {
        assert_eq!(room_percent(price("184.30"), price("182.45")), price("1"), "a buy: the best ask + 1%");
        assert_eq!(room_percent(price("168.35"), price("170.10")), price("1"), "a sell: the best bid − 1%");
        assert_eq!(room_percent(price("7.50"), price("7.40")), price("1.4"), "the tick's rounding on a cheap contract");
        assert_eq!(room_percent(price("182.45"), price("182.45")), price("0"), "a room of 0%");
        assert_eq!(room_percent(None, price("182.45")), None, "a market order has no limit");
    }
}
