// SPDX-License-Identifier: GPL-3.0-or-later
//! The Agents tab's words and bars, from a usage summary.

use zeta_agents::{Provider, ProviderSummary, Summary, Totals};

#[derive(Debug, Clone, PartialEq)]
pub struct AgentCardView {
    pub name: String,
    pub model: String,
    /// Today's tokens at API list prices.
    pub cost: String,
    pub detail: String,
    /// The last 7 days, 0..=1, today last.
    pub bars: Vec<f32>,
    pub history: Vec<HistoryRow>,
    pub limit: String,
    /// 0..=1, or negative for none.
    pub limit_fill: f32,
    pub live: bool,
    /// Three or more cards share the row: shorter words, smaller numbers.
    pub compact: bool,
}

pub fn tokens(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => trim(n as f64 / 1e3, "K"),
        1_000_000..1_000_000_000 => trim(n as f64 / 1e6, "M"),
        _ => trim(n as f64 / 1e9, "B"),
    }
}

fn trim(value: f64, unit: &str) -> String {
    if value >= 100.0 {
        format!("{value:.0}{unit}")
    } else {
        format!("{value:.1}{unit}").replace(".0", "")
    }
}

pub fn dollars(value: f64) -> String {
    if value > 0.0 && value < 0.005 {
        "<$0.01".into()
    } else if value < 1000.0 {
        format!("${value:.2}")
    } else {
        let whole = value.round() as u64;
        let (thousands, rest) = (whole / 1000, whole % 1000);
        format!("${thousands},{rest:03}")
    }
}

/// "claude-opus-5-5-20261001" -> "Opus 5.5"; other names stay as they are.
pub fn model_name(id: &str) -> String {
    let Some(rest) = id.strip_prefix("claude-") else {
        return id.to_string();
    };
    let parts: Vec<&str> = rest
        .split('-')
        .filter(|p| !(p.len() == 8 && p.bytes().all(|b| b.is_ascii_digit())))
        .collect();
    let (words, numbers): (Vec<&str>, Vec<&str>) = parts
        .iter()
        .partition(|p| !p.bytes().all(|b| b.is_ascii_digit()));
    let mut name: String = words
        .iter()
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
        })
        .collect::<Vec<_>>()
        .join(" ");
    if !numbers.is_empty() {
        name.push(' ');
        name.push_str(&numbers.join("."));
    }
    name
}

pub fn until(seconds: i64) -> String {
    let minutes = (seconds.max(0) + 59) / 60;
    match minutes {
        0..60 => format!("{minutes} min"),
        60..2880 => format!("{} h", (minutes + 30) / 60),
        _ => format!("{} days", (minutes + 720) / 1440),
    }
}

fn estimate(totals: &Totals) -> String {
    if totals.unpriced {
        "No rate".into()
    } else {
        dollars(totals.cost)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct HistoryRow {
    pub label: String,
    pub requests: String,
    pub tokens: String,
    pub price: String,
}

fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut text = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i != 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(ch);
    }
    text
}

fn history(days: &[Totals; 7], today: i64, week: &Totals) -> Vec<HistoryRow> {
    let row = |label, usage: &Totals| HistoryRow {
        label,
        requests: grouped(u64::from(usage.requests)),
        tokens: grouped(usage.tokens),
        price: if usage.unpriced {
            "No rate".into()
        } else if usage.tokens == 0 && usage.cost == 0.0 {
            "—".into()
        } else if usage.cost >= 1000.0 {
            let cents = (usage.cost * 100.0).round() as u64;
            format!("${}.{:02}", grouped(cents / 100), cents % 100)
        } else {
            dollars(usage.cost)
        },
    };
    days.iter()
        .rev()
        .enumerate()
        .map(|(back, totals)| row(super::usage::day_title(today - back as i64, today), totals))
        .chain(std::iter::once(row("7 days".into(), week)))
        .collect()
}

fn card(p: &ProviderSummary, live: bool, now: i64, compact: bool, today: i64) -> AgentCardView {
    let week = Totals::combined(&p.days);
    let costs: Vec<f64> = p.days.iter().map(|d| d.cost).collect();
    let scale: Vec<f64> = if !week.unpriced && costs.iter().any(|c| *c > 0.0) {
        costs
    } else {
        p.days.iter().map(|d| d.tokens as f64).collect()
    };
    let top = scale.iter().cloned().fold(0.0, f64::max);
    let bars = scale
        .iter()
        .map(|v| if top > 0.0 { (v / top) as f32 } else { 0.0 })
        .collect();
    let (limit, limit_fill) = if let Some(l) = p
        .limits
        .iter()
        .max_by(|a, b| a.used_percent.total_cmp(&b.used_percent))
    {
        (
            if compact {
                format!("{:.0}% · {}", l.used_percent, until(l.resets_at - now))
            } else {
                format!(
                    "{} limit {:.0}% used · resets in {}",
                    l.label,
                    l.used_percent,
                    until(l.resets_at - now)
                )
            },
            (l.used_percent / 100.0).clamp(0.0, 1.0) as f32,
        )
    } else if let Some(b) = &p.block {
        (
            if compact {
                format!("≈{} left", until(b.end - now))
            } else {
                format!(
                    "5-hour window · {} so far · ≈{} left",
                    estimate(&b.totals),
                    until(b.end - now)
                )
            },
            ((now - b.start) as f32 / (b.end - b.start) as f32).clamp(0.0, 1.0),
        )
    } else if p.provider == Provider::Claude {
        ("No window open".to_string(), -1.0)
    } else {
        (
            if week.unpriced {
                format!("7d · {} tokens", tokens(week.tokens))
            } else if compact {
                format!("7d · {}", dollars(week.cost))
            } else {
                format!(
                    "7 days · {} · {} tokens",
                    dollars(week.cost),
                    tokens(week.tokens)
                )
            },
            -1.0,
        )
    };
    let detail = if p.today.requests == 0 && p.today.tokens == 0 {
        "No use today".to_owned()
    } else {
        let join = if compact { "\n" } else { " · " };
        let unit = if p.today.requests == 1 {
            "request"
        } else {
            "requests"
        };
        format!(
            "{} tokens{join}{} {unit}",
            tokens(p.today.tokens),
            p.today.requests
        )
    };
    AgentCardView {
        name: if compact {
            p.provider.short_name()
        } else {
            p.provider.name()
        }
        .to_string(),
        model: model_name(&p.top_model),
        cost: estimate(&p.today),
        detail,
        bars,
        history: history(&p.days, today, &week),
        limit,
        limit_fill,
        live,
        compact,
    }
}

/// One card for each agent whose logs were found.
pub fn cards(summary: &Summary, now: i64) -> Vec<AgentCardView> {
    let compact = summary.providers.iter().filter(|p| p.found).count() >= 3;
    summary
        .providers
        .iter()
        .filter(|p| p.found)
        .map(|p| {
            card(
                p,
                summary.live.iter().any(|l| l.provider == p.provider),
                now,
                compact,
                summary.local_day,
            )
        })
        .collect()
}

/// The line under the cards: what is working now, else the top project.
pub fn footer(summary: &Summary) -> String {
    if let Some(live) = summary.live.first() {
        let name = if live.project.is_empty() {
            live.provider.name().to_string()
        } else {
            format!("{} in {}", live.provider.name(), live.project)
        };
        let more = summary.live.len() - 1;
        return if more > 0 {
            format!("Working now: {name} and {more} more")
        } else {
            format!("Working now: {name}")
        };
    }
    match summary.projects.first() {
        Some((name, cost)) => format!("Most this week: {name} ({})", dollars(*cost)),
        None => String::new(),
    }
}

/// Whether any agent's logs exist at all.
pub fn any_found(summary: &Summary) -> bool {
    Provider::ALL.iter().any(|p| {
        summary
            .providers
            .iter()
            .any(|s| s.provider == *p && s.found)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use zeta_agents::{Block, Limit, Live};

    #[test]
    fn numbers_read_well() {
        assert_eq!(tokens(999), "999");
        assert_eq!(tokens(12_345), "12.3K");
        assert_eq!(tokens(2_000_000), "2M");
        assert_eq!(tokens(180_321_859), "180M");
        assert_eq!(dollars(6.349), "$6.35");
        assert_eq!(dollars(1234.4), "$1,234");
        assert_eq!(model_name("claude-opus-5-5-20261001"), "Opus 5.5");
        assert_eq!(model_name("claude-haiku-5-5"), "Haiku 5.5");
        assert_eq!(model_name("gpt-6.1-sol"), "gpt-6.1-sol");
        assert_eq!(until(3598), "1 h");
        assert_eq!(until(1700), "29 min");
        assert_eq!(until(3 * 86_400), "3 days");
    }

    #[test]
    fn daily_rows_keep_exact_counts_and_flag_incomplete_weeks() {
        let mut days = [Totals::default(); 7];
        days[6] = Totals {
            requests: 1000,
            tokens: 12_345_678,
            cost: 1200.45,
            unpriced: false,
        };
        days[5] = Totals {
            requests: 2,
            tokens: 10,
            unpriced: true,
            ..Totals::default()
        };
        let rows = history(&days, 20_000, &Totals::combined(&days));
        assert_eq!(rows[0].label, "Today");
        assert_eq!(rows[0].price, "$1,200.45");
        assert_eq!(rows[1].label, "Yesterday");
        assert_eq!(rows[1].price, "No rate");
        assert_eq!(rows[2].price, "—");
        assert_eq!(rows[7].tokens, "12,345,688");
        assert_eq!(rows[7].requests, "1,002");
        assert_eq!(rows[7].price, "No rate");
    }

    #[test]
    fn compact_cards_keep_counts_even_if_a_model_is_unpriced() {
        let mut p = ProviderSummary {
            provider: Provider::Codex,
            found: true,
            ..Default::default()
        };
        p.today = Totals {
            tokens: 12_500_000,
            requests: 123,
            cost: 23.456,
            unpriced: false,
        };
        p.days[6] = p.today;
        let view = card(&p, true, 0, true, 0);
        assert_eq!(view.detail, "12.5M tokens\n123 requests");
        assert_eq!(view.cost, "$23.46");
        p.today.unpriced = true;
        p.days[6] = p.today;
        p.days[5].cost = 120.0;
        let view = card(&p, true, 0, true, 0);
        assert_eq!(view.cost, "No rate");
        assert_eq!(view.bars[6], 1.0);
        assert!(!view.limit.contains('$'));
    }

    #[test]
    fn cards_show_found_agents_with_their_limits() {
        let now = 1_000_000;
        let mut claude = ProviderSummary {
            provider: Provider::Claude,
            found: true,
            top_model: "claude-opus-5-5".into(),
            block: Some(Block {
                start: now - 3600,
                end: now + 4 * 3600,
                totals: Totals {
                    tokens: 1,
                    requests: 1,
                    cost: 28.0,
                    ..Totals::default()
                },
            }),
            ..ProviderSummary::default()
        };
        claude.today = Totals {
            tokens: 2_000_000,
            requests: 12,
            cost: 68.15,
            ..Totals::default()
        };
        claude.days[6] = claude.today;
        claude.days[5].cost = 136.3;
        let codex = ProviderSummary {
            provider: Provider::Codex,
            found: true,
            limits: vec![Limit {
                label: "Weekly".into(),
                used_percent: 42.0,
                resets_at: now + 2 * 86_400,
                plan: "pro".into(),
            }],
            ..ProviderSummary::default()
        };
        let summary = Summary {
            local_day: 0,
            providers: vec![claude, codex, ProviderSummary::default()],
            live: vec![Live {
                provider: Provider::Claude,
                project: "zeta".into(),
                last_at: now,
            }],
            projects: vec![("zeta".into(), 300.0)],
        };
        let cards = cards(&summary, now);
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].cost, "$68.15");
        assert_eq!(cards[0].detail, "2M tokens · 12 requests");
        assert_eq!(cards[0].model, "Opus 5.5");
        assert!(cards[0].live && !cards[1].live);
        assert_eq!(cards[0].bars[5], 1.0);
        assert_eq!(cards[0].bars[6], 0.5);
        assert_eq!(cards[0].limit, "5-hour window · $28.00 so far · ≈4 h left");
        assert!((cards[0].limit_fill - 0.2).abs() < 1e-6);
        assert_eq!(cards[1].limit, "Weekly limit 42% used · resets in 2 days");
        assert_eq!(cards[1].detail, "No use today");
        assert_eq!(footer(&summary), "Working now: Claude Code in zeta");
        let quiet = Summary {
            live: vec![],
            ..summary
        };
        assert_eq!(footer(&quiet), "Most this week: zeta ($300.00)");
    }
}
