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
    long_context: Option<LongContext>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LongContext {
    above: u64,
    input_multiplier: f64,
    output_multiplier: f64,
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
    pub(crate) fn standard() -> &'static Self {
        static TABLE: std::sync::OnceLock<Prices> = std::sync::OnceLock::new();
        TABLE.get_or_init(Self::bundled)
    }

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
                    .filter(|p| model.strip_prefix(&p.id).is_some_and(dated_variant))
                    .max_by_key(|p| p.id.len())
            })
        })
    }

    /// Standard USD list price for a single request.
    pub fn cost(&self, provider: Provider, model: &str, tokens: &Tokens) -> Option<f64> {
        let price = self.find(provider, model)?;
        Some(price.quote(tokens, price.is_long(tokens)))
    }
}

fn dated_variant(suffix: &str) -> bool {
    let Some(date) = suffix.strip_prefix('-') else {
        return false;
    };
    let digits = date.replace('-', "");
    (digits.len() == 8 || digits.len() == 4) && digits.bytes().all(|b| b.is_ascii_digit())
}

impl Price {
    pub(crate) fn is_long(&self, tokens: &Tokens) -> bool {
        self.long_context
            .as_ref()
            .is_some_and(|rule| tokens.total() - tokens.output > rule.above)
    }

    pub(crate) fn quote(&self, tokens: &Tokens, long: bool) -> f64 {
        let (input, output) = self
            .long_context
            .as_ref()
            .filter(|_| long)
            .map_or((1.0, 1.0), |rule| {
                (rule.input_multiplier, rule.output_multiplier)
            });
        let prompt = tokens.input as f64 * self.input
            + tokens.cache_read as f64 * self.cache_read
            + tokens.cache_write as f64 * self.cache_write
            + tokens.cache_write_long as f64 * self.cache_write_long.unwrap_or(self.cache_write);
        (prompt * input + tokens.output as f64 * self.output * output) / 1_000_000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn astra_prices_include_cached_prompt_tokens_in_the_context_threshold() {
        let prices = Prices::bundled();
        let cost = |input| {
            prices
                .cost(
                    Provider::Codex,
                    "gpt-6.3-astra-2026-12-24",
                    &Tokens {
                        input,
                        cache_read: 270_000,
                        output: 500,
                        ..Tokens::default()
                    },
                )
                .unwrap()
        };
        assert!((cost(2000) - 0.144).abs() < 1e-9);
        assert!((cost(2001) - 0.278016).abs() < 1e-9);
        assert!(prices.find(Provider::Codex, "gpt-5.99").is_none());
        assert!(prices.find(Provider::Codex, "gpt-6.3-astra-mini").is_none());
    }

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
