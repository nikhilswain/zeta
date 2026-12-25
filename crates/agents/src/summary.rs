// SPDX-License-Identifier: GPL-3.0-or-later
use super::{BLOCK_HOURS, Book, LIVE_SECS, Limit, Prices, Provider, Tokens};
use std::collections::BTreeMap;

// ---- What the island shows ----

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Totals {
    pub tokens: u64,
    pub requests: u32,
    pub cost: f64,
    pub unpriced: bool,
}

impl Totals {
    pub fn combined<'a>(periods: impl IntoIterator<Item = &'a Self>) -> Self {
        periods
            .into_iter()
            .fold(Self::default(), |mut total, item| {
                total.tokens += item.tokens;
                total.requests += item.requests;
                total.cost += item.cost;
                total.unpriced |= item.unpriced;
                total
            })
    }

    fn add(&mut self, tokens: &Tokens, requests: u32, cost: Option<f64>) {
        self.tokens += tokens.total();
        self.requests += requests;
        self.unpriced |= cost.is_none();
        self.cost += cost.unwrap_or_default();
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub start: i64,
    pub end: i64,
    pub totals: Totals,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProviderSummary {
    pub provider: Provider,
    /// Any log of it was found.
    pub found: bool,
    pub today: Totals,
    /// The last 7 days, oldest first; today last.
    pub days: [Totals; 7],
    pub top_model: String,
    /// Claude's current 5-hour window, from the logs.
    pub block: Option<Block>,
    pub limits: Vec<Limit>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Live {
    pub provider: Provider,
    pub project: String,
    pub last_at: i64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Summary {
    pub local_day: i64,
    pub providers: Vec<ProviderSummary>,
    pub live: Vec<Live>,
    /// The projects with the most cost in the last 7 days.
    pub projects: Vec<(String, f64)>,
}

pub(super) fn summarize(book: &Book, now: i64, offset: i64, prices: &Prices) -> Summary {
    let day_of = |unix: i64| (unix + offset).div_euclid(86_400);
    let today = day_of(now);
    let mut summary = Summary {
        local_day: today,
        ..Summary::default()
    };
    let mut projects: BTreeMap<String, f64> = BTreeMap::new();
    for provider in Provider::ALL {
        let mut s = ProviderSummary {
            provider,
            ..ProviderSummary::default()
        };
        let mut models: BTreeMap<&str, u64> = BTreeMap::new();
        let mut hours: BTreeMap<i64, Totals> = BTreeMap::new();
        let mut limits: Option<(i64, &Vec<Limit>)> = None;
        for file in book.files.values().filter(|f| f.provider == provider) {
            s.found = true;
            if !file.limits.is_empty() && limits.is_none_or(|(at, _)| file.last_at > at) {
                limits = Some((file.last_at, &file.limits));
            }
            for b in &file.buckets {
                // What the agent recorded wins; else the list price.
                let cost = if b.reported > 0.0 {
                    Some(b.reported)
                } else {
                    prices
                        .find(provider, &b.model)
                        .map(|p| p.quote(&b.tokens, b.long_context))
                };
                let age =
                    today - day_of(b.hour * 3600 + i64::from(b.quarter.unwrap_or_default()) * 900);
                if (0..7).contains(&age) {
                    s.days[6 - age as usize].add(&b.tokens, b.requests, cost);
                    if let Some(cost) = cost {
                        *projects.entry(b.project.clone()).or_default() += cost;
                    }
                }
                if age == 0 {
                    s.today.add(&b.tokens, b.requests, cost);
                    *models.entry(&b.model).or_default() += b.tokens.total();
                }
                hours
                    .entry(b.hour)
                    .or_default()
                    .add(&b.tokens, b.requests, cost);
            }
            if now - file.modified <= LIVE_SECS && now - file.last_at <= LIVE_SECS {
                summary.live.push(Live {
                    provider,
                    project: file.project.clone(),
                    last_at: file.last_at,
                });
            }
        }
        s.top_model = models
            .iter()
            .max_by_key(|(_, count)| *count)
            .map(|(m, _)| m.to_string())
            .unwrap_or_default();
        if provider == Provider::Claude {
            s.block = current_block(&hours, now);
        }
        if let Some((_, list)) = limits {
            s.limits = list.iter().filter(|l| l.resets_at > now).cloned().collect();
        }
        summary.providers.push(s);
    }
    let mut ranked: Vec<(String, f64)> = projects
        .into_iter()
        .filter(|(name, cost)| !name.is_empty() && *cost > 0.0)
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    ranked.truncate(5);
    if !summary
        .providers
        .iter()
        .any(|p| p.days.iter().any(|d| d.unpriced))
    {
        summary.projects = ranked;
    }
    summary.live.sort_by_key(|l| std::cmp::Reverse(l.last_at));
    summary
}

/// The 5-hour window now under way: windows start at the hour of the first
/// request after the last one ended.
fn current_block(hours: &BTreeMap<i64, Totals>, now: i64) -> Option<Block> {
    let mut start: Option<i64> = None;
    for &hour in hours.keys() {
        if start.is_none_or(|s| hour >= s + BLOCK_HOURS) {
            start = Some(hour);
        }
    }
    let start = start?;
    let end = (start + BLOCK_HOURS) * 3600;
    if now >= end {
        return None;
    }
    let totals = Totals::combined(
        hours
            .range(start..start + BLOCK_HOURS)
            .map(|(_, totals)| totals),
    );
    Some(Block {
        start: start * 3600,
        end,
        totals,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(file: &mut crate::FileBook, at: i64, model: &str, input: u64) {
        file.add(
            crate::Usage {
                at,
                model: model.into(),
                project: "test".into(),
                tokens: Tokens {
                    input,
                    ..Tokens::default()
                },
                requests: 1,
                reported: 0.0,
            },
            0,
        );
    }

    #[test]
    fn codex_prices_each_request_before_adding_it_to_the_local_day() {
        let mut book = Book::default();
        let file = book.files.entry("session".into()).or_default();
        file.provider = Provider::Codex;
        let now = crate::parse_time("2026-12-24T18:40:00Z").unwrap();
        for (age, input) in [(660, 500), (600, 200_000), (120, 200_000), (0, 300_000)] {
            add(file, now - age, "gpt-6.3-astra", input);
        }
        let summary = book.summary(now, 19800, &Prices::bundled());
        let p = &summary.providers[1];
        assert_eq!(p.days[5].tokens, 500);
        assert_eq!(p.today.tokens, 700_000);
        assert_eq!(p.today.requests, 3);
        assert!((p.today.cost - 8.0).abs() < 1e-9);
        assert!(!p.today.unpriced);
    }

    #[test]
    fn new_model_keeps_counts_without_claiming_an_exact_price() {
        let mut book = Book::default();
        let file = book.files.entry("session".into()).or_default();
        file.provider = Provider::Codex;
        add(file, 123, "gpt-6.3-astra", 100);
        add(file, 130, "gpt-99", 500);
        let summary = book.summary(150, 0, &Prices::bundled());
        let p = &summary.providers[1];
        assert!(p.today.unpriced);
        assert_eq!(p.today.tokens, 600);
        assert_eq!(p.top_model, "gpt-99");
        assert!(summary.projects.is_empty());
    }

    #[test]
    fn blocks_follow_five_hour_windows() {
        let mut hours = BTreeMap::new();
        let t = |cost| Totals {
            tokens: 1,
            requests: 1,
            cost,
            ..Totals::default()
        };
        hours.insert(100, t(1.0));
        hours.insert(103, t(1.0));
        hours.insert(106, t(2.0));
        hours.insert(107, t(3.0));
        let block = current_block(&hours, 108 * 3600).unwrap();
        assert_eq!((block.start, block.end), (106 * 3600, 111 * 3600));
        assert_eq!(block.totals.cost, 5.0);
        assert!(current_block(&hours, 111 * 3600).is_none());
    }
}
