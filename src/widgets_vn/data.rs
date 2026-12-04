use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashMap, time::Duration};

pub const GOLD_TTL: Duration = Duration::from_secs(15 * 60);
pub const FUEL_TTL: Duration = Duration::from_secs(60 * 60);
pub const FX_TTL: Duration = Duration::from_secs(45 * 60);
pub const STOCKS_OPEN_TTL: Duration = Duration::from_secs(60);
pub const STOCKS_CLOSED_TTL: Duration = Duration::from_secs(30 * 60);
pub const MAX_GOLD_AGE: Duration = Duration::from_secs(12 * 60 * 60);
pub const MAX_FUEL_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
pub const MAX_FX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
pub const MAX_STOCKS_AGE: Duration = Duration::from_secs(24 * 60 * 60);

pub fn stock_ttl(now: u64) -> Duration {
    use time::{OffsetDateTime, UtcOffset, Weekday};
    let timestamp = i64::try_from(now).unwrap_or(i64::MAX);
    let local = OffsetDateTime::from_unix_timestamp(timestamp)
        .unwrap_or(OffsetDateTime::UNIX_EPOCH)
        .to_offset(UtcOffset::from_hms(7, 0, 0).unwrap());
    let minute = u16::from(local.hour()) * 60 + u16::from(local.minute());
    let weekday = !matches!(local.weekday(), Weekday::Saturday | Weekday::Sunday);
    if weekday && ((540..=690).contains(&minute) || (780..=900).contains(&minute)) {
        STOCKS_OPEN_TTL
    } else {
        STOCKS_CLOSED_TTL
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Freshness {
    #[default]
    Loading,
    Fresh,
    Stale,
    Error,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GoldPrice {
    pub name: String,
    pub buy_vnd: Option<f64>,
    pub sell_vnd: Option<f64>,
    pub unit: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FuelPrice {
    pub name: String,
    pub price_vnd: f64,
    #[serde(default)]
    pub region2_price_vnd: Option<f64>,
    pub effective_date: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FxRate {
    pub code: String,
    pub name: String,
    pub buy: Option<f64>,
    pub transfer: Option<f64>,
    pub sell: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StockQuote {
    pub symbol: String,
    pub price: f64,
    pub change_pct: f64,
    pub currency: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cached<T> {
    pub value: T,
    pub fetched_at: u64,
    pub source: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot<T> {
    pub cached: Option<Cached<T>>,
    pub loading: bool,
    pub error: Option<String>,
}

impl<T> Snapshot<T> {
    pub fn freshness(&self, now: u64, ttl: Duration, max_age: Duration) -> Freshness {
        let Some(cached) = &self.cached else {
            return if self.loading {
                Freshness::Loading
            } else if self.error.is_some() {
                Freshness::Error
            } else {
                Freshness::Loading
            };
        };
        let age = now.saturating_sub(cached.fetched_at);
        if age <= ttl.as_secs() {
            Freshness::Fresh
        } else if age <= max_age.as_secs() {
            Freshness::Stale
        } else if self.loading {
            Freshness::Loading
        } else {
            Freshness::Error
        }
    }

    pub fn age_seconds(&self, now: u64) -> Option<u64> {
        self.cached
            .as_ref()
            .map(|cached| now.saturating_sub(cached.fetched_at))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Data {
    pub gold: Snapshot<Vec<GoldPrice>>,
    pub fuel: Snapshot<Vec<FuelPrice>>,
    pub fx: Snapshot<Vec<FxRate>>,
    pub stocks: Snapshot<Vec<StockQuote>>,
    pub feeds: HashMap<String, Snapshot<Vec<super::rss::Item>>>,
}

pub fn parse_gold(value: &Value) -> Result<Vec<GoldPrice>, String> {
    let rows = find_rows(value).ok_or("Gold service returned an unsupported response")?;
    let prices: Vec<_> = rows
        .iter()
        .filter_map(|row| {
            let name = string_at(row, &["name", "type", "brand", "product", "label"])?;
            let buy = number_at(row, &["buy", "buy_price", "buyPrice", "buying"]);
            let sell = number_at(row, &["sell", "sell_price", "sellPrice", "selling"]);
            (buy.is_some() || sell.is_some()).then(|| GoldPrice {
                name,
                buy_vnd: buy,
                sell_vnd: sell,
                unit: string_at(row, &["unit", "currency"]).unwrap_or_else(|| "VND/lượng".into()),
            })
        })
        .take(20)
        .collect();
    if prices.is_empty() {
        Err("Gold service returned no usable prices".into())
    } else {
        Ok(prices)
    }
}

pub fn parse_fuel(value: &Value) -> Result<Vec<FuelPrice>, String> {
    if value.get("success").and_then(Value::as_bool) == Some(false) {
        return Err("Fuel service reported an unsuccessful response".into());
    }
    let rows = find_rows(value).ok_or("Fuel service returned an unsupported response")?;
    let prices: Vec<_> = rows
        .iter()
        .filter_map(|row| {
            let name = string_at(row, &["name", "product", "fuel", "type", "label"])?;
            let region1 = number_at(row, &["region1", "region_1"]);
            let region2 = number_at(row, &["region2", "region_2"]);
            let price_vnd = region1
                .or_else(|| number_at(row, &["price", "price_vnd", "retailPrice", "sell"]))
                .or(region2)?;
            (price_vnd > 0.).then(|| FuelPrice {
                name,
                price_vnd,
                region2_price_vnd: region2.filter(|_| region1.is_some()),
                effective_date: string_at(row, &["effective_date", "effectiveDate", "date"])
                    .or_else(|| {
                        value
                            .get("meta")
                            .and_then(|meta| string_at(meta, &["priceDate"]))
                    }),
            })
        })
        .take(12)
        .collect();
    if prices.is_empty() {
        Err("Fuel service returned no usable prices".into())
    } else {
        Ok(prices)
    }
}

pub fn parse_fx_xml(xml: &str) -> Result<Vec<FxRate>, String> {
    use quick_xml::{Reader, events::Event};

    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut rates = Vec::new();
    let mut current: Option<FxRate> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) if element.local_name().as_ref() == b"Exrate" => {
                let mut rate = FxRate::default();
                for attribute in element.attributes().flatten() {
                    let value = attribute
                        .decode_and_unescape_value(reader.decoder())
                        .map_err(|_| "Exchange-rate XML has invalid attributes")?
                        .into_owned();
                    match attribute.key.local_name().as_ref() {
                        b"CurrencyCode" => rate.code = value,
                        b"CurrencyName" => rate.name = value,
                        b"Buy" => rate.buy = parse_number(&value),
                        b"Transfer" => rate.transfer = parse_number(&value),
                        b"Sell" => rate.sell = parse_number(&value),
                        _ => {}
                    }
                }
                current = Some(rate);
            }
            Ok(Event::Empty(element)) if element.local_name().as_ref() == b"Exrate" => {
                let mut rate = FxRate::default();
                for attribute in element.attributes().flatten() {
                    let value = attribute
                        .decode_and_unescape_value(reader.decoder())
                        .map_err(|_| "Exchange-rate XML has invalid attributes")?
                        .into_owned();
                    match attribute.key.local_name().as_ref() {
                        b"CurrencyCode" => rate.code = value,
                        b"CurrencyName" => rate.name = value,
                        b"Buy" => rate.buy = parse_number(&value),
                        b"Transfer" => rate.transfer = parse_number(&value),
                        b"Sell" => rate.sell = parse_number(&value),
                        _ => {}
                    }
                }
                if !rate.code.is_empty() && (rate.buy.is_some() || rate.sell.is_some()) {
                    rates.push(rate);
                }
            }
            Ok(Event::End(element)) if element.local_name().as_ref() == b"Exrate" => {
                if let Some(rate) = current.take()
                    && !rate.code.is_empty()
                    && (rate.buy.is_some() || rate.sell.is_some())
                {
                    rates.push(rate);
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => return Err("Exchange-rate service returned invalid XML".into()),
            _ => {}
        }
    }
    if rates.is_empty() {
        Err("Exchange-rate service returned no usable rates".into())
    } else {
        Ok(rates)
    }
}

pub fn parse_fx_fallback(value: &Value) -> Result<Vec<FxRate>, String> {
    let rates = value
        .get("rates")
        .and_then(Value::as_object)
        .ok_or("Fallback exchange-rate service returned an unsupported response")?;
    let vnd = rates
        .get("VND")
        .and_then(number)
        .filter(|value| *value > 0.)
        .ok_or("Fallback exchange-rate service has no VND rate")?;
    let mut out = Vec::new();
    for code in ["USD", "EUR", "JPY", "GBP", "CNY", "THB", "KRW"] {
        if let Some(base_per_unit) = rates.get(code).and_then(number).filter(|v| *v > 0.) {
            out.push(FxRate {
                code: code.into(),
                name: code.into(),
                buy: Some(vnd / base_per_unit),
                transfer: Some(vnd / base_per_unit),
                sell: Some(vnd / base_per_unit),
            });
        }
    }
    if out.is_empty() {
        Err("Fallback exchange-rate service returned no usable rates".into())
    } else {
        Ok(out)
    }
}

pub fn parse_yahoo_stock(symbol: &str, value: &Value) -> Result<StockQuote, String> {
    let result = value
        .pointer("/chart/result/0")
        .ok_or("Stock service returned an unsupported response")?;
    let meta = result
        .get("meta")
        .ok_or("Stock service returned no quote metadata")?;
    let price = meta
        .get("regularMarketPrice")
        .and_then(number)
        .or_else(|| {
            result
                .pointer("/indicators/quote/0/close")
                .and_then(Value::as_array)
                .and_then(|values| values.iter().rev().find_map(number))
        })
        .filter(|value| *value > 0.)
        .ok_or("Stock service returned no current price")?;
    let previous = meta
        .get("chartPreviousClose")
        .and_then(number)
        .or_else(|| meta.get("previousClose").and_then(number))
        .filter(|value| *value > 0.);
    let change_pct = previous.map_or(0., |previous| (price - previous) / previous * 100.);
    Ok(StockQuote {
        symbol: symbol.to_ascii_uppercase(),
        price,
        change_pct,
        currency: meta
            .get("currency")
            .and_then(Value::as_str)
            .unwrap_or("VND")
            .to_owned(),
    })
}

pub fn parse_number(value: &str) -> Option<f64> {
    let cleaned: String = value
        .trim()
        .chars()
        .filter(|ch| ch.is_ascii_digit() || matches!(ch, '.' | ',' | '-'))
        .collect();
    if cleaned.is_empty() {
        return None;
    }
    let normalized = if cleaned.contains(',') && !cleaned.contains('.') {
        let digits_after_separator = cleaned
            .split_once(',')
            .map_or(0, |(_, fraction)| fraction.len());
        if digits_after_separator == 3 {
            cleaned.replace(',', "")
        } else {
            cleaned.replace(',', ".")
        }
    } else {
        cleaned.replace(',', "")
    };
    normalized.parse::<f64>().ok().filter(|n| n.is_finite())
}

fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(parse_number))
        .filter(|number| number.is_finite())
}

fn number_at(value: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|key| value.get(*key).and_then(number))
}

fn string_at(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_str))
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn find_rows(value: &Value) -> Option<Vec<&Value>> {
    if let Some(rows) = value.as_array() {
        return Some(rows.iter().collect());
    }
    for key in ["data", "prices", "results", "items", "result"] {
        if let Some(rows) = value.get(key).and_then(Value::as_array) {
            return Some(rows.iter().collect());
        }
        if let Some(rows) = value.get(key).and_then(Value::as_object) {
            return Some(rows.values().collect());
        }
        if let Some(rows) = value.get(key).and_then(|nested| find_rows(nested)) {
            return Some(rows);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuel_api_parses_regional_prices_and_price_date() {
        let response = serde_json::json!({
            "success": true,
            "status": "ok",
            "meta": { "priceDate": "2026-12-03" },
            "data": [
                {
                    "name": "Dầu hỏa 2-K",
                    "unit": "VND/lít",
                    "region1": 24300,
                    "region2": 24780,
                    "sources": [
                        { "source": "petrolimex", "region1": 24300, "region2": 24780, "price": null }
                    ]
                },
                {
                    "name": "DO 0,001S Mức 5",
                    "unit": "VND/lít",
                    "region1": null,
                    "region2": 27060,
                    "sources": [
                        { "source": "comeco", "region1": null, "region2": null, "price": 27060 }
                    ]
                },
                {
                    "name": "Không có giá",
                    "unit": "VND/lít",
                    "region1": null,
                    "region2": null
                }
            ]
        });

        let prices = parse_fuel(&response).unwrap();
        assert_eq!(prices.len(), 2);
        assert_eq!(prices[0].name, "Dầu hỏa 2-K");
        assert_eq!(prices[0].price_vnd, 24300.);
        assert_eq!(prices[0].region2_price_vnd, Some(24780.));
        assert_eq!(prices[0].effective_date.as_deref(), Some("2026-12-03"));
        assert_eq!(prices[1].price_vnd, 27060.);
        assert_eq!(prices[1].region2_price_vnd, None);
    }

    #[test]
    fn fuel_api_rejects_unsuccessful_response() {
        let response = serde_json::json!({
            "success": false,
            "status": "error",
            "data": [{ "name": "E5 RON 92", "region1": 17840, "region2": 18190 }]
        });

        assert!(parse_fuel(&response).is_err());
    }

    #[test]
    fn snapshot_recovers_through_fresh_stale_error_and_fresh_states() {
        let ttl = Duration::from_secs(10);
        let max_age = Duration::from_secs(30);
        let mut snapshot = Snapshot {
            cached: Some(Cached {
                value: vec![1],
                fetched_at: 100,
                source: "test".into(),
            }),
            loading: false,
            error: None,
        };
        assert_eq!(snapshot.freshness(110, ttl, max_age), Freshness::Fresh);

        snapshot.error = Some("offline".into());
        assert_eq!(snapshot.freshness(111, ttl, max_age), Freshness::Stale);
        assert_eq!(snapshot.freshness(131, ttl, max_age), Freshness::Error);

        snapshot.loading = true;
        assert_eq!(snapshot.freshness(131, ttl, max_age), Freshness::Loading);
        snapshot.cached = Some(Cached {
            value: vec![2],
            fetched_at: 131,
            source: "test".into(),
        });
        snapshot.loading = false;
        snapshot.error = None;
        assert_eq!(snapshot.freshness(131, ttl, max_age), Freshness::Fresh);
        assert_eq!(
            snapshot.cached.as_ref().map(|cached| cached.value[0]),
            Some(2)
        );
    }
}
