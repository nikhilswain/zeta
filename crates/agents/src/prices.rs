// SPDX-License-Identifier: GPL-3.0-or-later
//! List prices per million tokens, from the bundled table (upstream's
//! `agent-prices.json`). Cost is what the tokens would cost at API prices,
//! not what a subscription charges.

use serde::Deserialize;

use crate::{Provider, Tokens};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Price {
    pub id: String,
    pub input: f64,
    pub output: f64,
    #[serde(default)]
    pub cache_read: f64,
    #[serde(default)]
    pub cache_write: f64,
    /// 1-hour cache writes (Claude); the 5-minute price when absent.
    #[serde(default)]
    pub cache_write_long: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct Section {
    models: Vec<Price>,
}

#[derive(Debug, Deserialize)]
struct Table {
    claude: Section,
    codex: Section,
}

#[derive(Debug, Clone)]
pub struct Prices {
    claude: Vec<Price>,
    codex: Vec<Price>,
}

impl Prices {
    pub fn bundled() -> Self {
        Self::parse(include_str!("agent-prices.json")).unwrap_or(Prices {
            claude: Vec::new(),
            codex: Vec::new(),
        })
    }

    pub fn parse(json: &str) -> Option<Self> {
        let table: Table = serde_json::from_str(json).ok()?;
        Some(Prices {
            claude: table.claude.models,
            codex: table.codex.models,
        })
    }

    /// The price for `model`: an exact id, else the longest id it starts
    /// with (dated variants like `claude-opus-5-5-20261001`). Copilot and
    /// OpenCode run either family's models, named their own way
    /// (`claude-opus-5.5`, `anthropic/claude-opus-5-5`).
    pub fn find(&self, provider: Provider, model: &str) -> Option<&Price> {
        let model = model.trim().to_ascii_lowercase();
        let model = model.rsplit('/').next().unwrap_or(&model).to_string();
        let lists: &[&Vec<Price>] = match provider {
            Provider::Claude => &[&self.claude],
            Provider::Codex => &[&self.codex],
            Provider::Copilot | Provider::OpenCode => &[&self.claude, &self.codex],
        };
        let model = if model.starts_with("claude") && provider != Provider::Claude {
            model.replace('.', "-")
        } else {
            model
        };
        lists.iter().find_map(|list| {
            list.iter().find(|p| p.id == model).or_else(|| {
                list.iter()
                    .filter(|p| model.starts_with(&p.id))
                    .max_by_key(|p| p.id.len())
            })
        })
    }

    /// US dollars at list price; `None` for a model the table lacks.
    pub fn cost(&self, provider: Provider, model: &str, tokens: &Tokens) -> Option<f64> {
        let p = self.find(provider, model)?;
        let per = |n: u64, price: f64| n as f64 * price / 1_000_000.0;
        Some(
            per(tokens.input, p.input)
                + per(tokens.output, p.output)
                + per(tokens.cache_read, p.cache_read)
                + per(tokens.cache_write, p.cache_write)
                + per(
                    tokens.cache_write_long,
                    p.cache_write_long.unwrap_or(p.cache_write),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_table_prices_known_models() {
        let prices = Prices::bundled();
        let opus = prices
            .find(Provider::Claude, "claude-opus-5-5")
            .expect("opus 5.5");
        assert_eq!((opus.input, opus.output), (4.0, 20.0));
        assert_eq!(
            prices
                .find(Provider::Claude, "claude-opus-5-5-20261001")
                .map(|p| p.id.as_str()),
            Some("claude-opus-5-5")
        );
        let tokens = Tokens {
            input: 1_000_000,
            output: 100_000,
            cache_read: 1_000_000,
            cache_write: 0,
            cache_write_long: 1_000_000,
        };
        // 4 + 2 + 0.2 + 8
        let cost = prices
            .cost(Provider::Claude, "claude-opus-5-5", &tokens)
            .unwrap();
        assert!((cost - 14.2).abs() < 1e-9, "{cost}");
        assert!(prices.find(Provider::Codex, "gpt-6.1-sol").is_some());
        assert_eq!(prices.cost(Provider::Codex, "mystery", &tokens), None);
    }
}
