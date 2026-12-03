//! Ein Chat-Aufruf mit Auswertung von Inhalt, Tokens und Kosten.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::models::ModelInfo;
use crate::openrouter::OpenRouter;
use crate::{Error, Result};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Nutzung {
    pub tokens_ein: u64,
    pub tokens_aus: u64,
    /// US-Dollar laut OpenRouter, sonst aus den Modellpreisen berechnet.
    pub kosten: f64,
    /// Kosten stammen aus den Modellpreisen (Schätzung).
    pub geschaetzt: bool,
}

#[derive(Debug, Clone)]
pub struct Antwort {
    pub inhalt: String,
    pub nutzung: Nutzung,
    /// Tatsächlich verwendetes Modell.
    pub modell: String,
}

/// Kosten aus Tokens und Modellpreisen.
pub fn kosten_aus_preisen(info: Option<&ModelInfo>, ein: u64, aus: u64) -> f64 {
    let Some(m) = info else { return 0.0 };
    let pe = m.price_in_per_m.unwrap_or(0.0);
    let pa = m.price_out_per_m.unwrap_or(0.0);
    (ein as f64 * pe + aus as f64 * pa) / 1_000_000.0
}

fn inhalt_text(msg: &Value) -> String {
    match msg.get("content") {
        Some(Value::String(s)) => s.clone(),
        // Manche Anbieter liefern Teile als Liste
        Some(Value::Array(teile)) => teile
            .iter()
            .filter_map(|t| t.get("text").and_then(|x| x.as_str()))
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    }
}

/// Wertet eine Antwort von `chat/completions` aus.
pub fn auswerten(v: &Value, info: Option<&ModelInfo>) -> Result<Antwort> {
    if let Some(e) = v.get("error") {
        let m = e
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("unbekannter Fehler");
        return Err(Error::Ungueltig(format!("Fehler vom Modell: {m}")));
    }
    let usage = v.get("usage");
    let ein = usage
        .and_then(|u| u.get("prompt_tokens"))
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let aus = usage
        .and_then(|u| u.get("completion_tokens"))
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let (kosten, geschaetzt) = match usage.and_then(|u| u.get("cost")).and_then(|c| c.as_f64()) {
        Some(c) => (c, false),
        None => (kosten_aus_preisen(info, ein, aus), true),
    };
    let nutzung = Nutzung {
        tokens_ein: ein,
        tokens_aus: aus,
        kosten,
        geschaetzt,
    };
    let wahl = v.pointer("/choices/0");
    let inhalt = wahl
        .and_then(|c| c.get("message"))
        .map(inhalt_text)
        .unwrap_or_default();
    let ende = wahl
        .and_then(|c| c.get("finish_reason"))
        .and_then(|f| f.as_str())
        .unwrap_or("");
    let modell = v
        .get("model")
        .and_then(|m| m.as_str())
        .unwrap_or_default()
        .to_string();
    let antwort = Antwort {
        inhalt,
        nutzung,
        modell,
    };
    if ende == "length" {
        return Err(Error::Abgeschnitten(antwort.nutzung.kosten));
    }
    if antwort.inhalt.trim().is_empty() {
        return Err(Error::Ungueltig(
            "Das Modell hat eine leere Antwort geliefert.".into(),
        ));
    }
    Ok(antwort)
}

/// Obergrenze für „max. Tokens“ beim automatischen Erhöhen, wenn die
/// Modellbibliothek für das Modell keine eigene Grenze nennt.
pub const MAX_TOKENS_OBERGRENZE: u64 = 65_536;

/// Für einen neuen Versuch nach abgeschnittener Antwort: dieselbe Anfrage mit
/// doppelt so vielen „max. Tokens“, höchstens bis zur Grenze des Modells.
/// `None`, wenn kein Limit gesetzt ist oder es nicht weiter geht.
pub fn mehr_tokens(body: &Value, info: Option<&ModelInfo>) -> Option<Value> {
    let jetzt = body.get("max_tokens")?.as_u64()?;
    let grenze = info
        .and_then(|m| m.max_completion_tokens)
        .unwrap_or(MAX_TOKENS_OBERGRENZE);
    let neu = jetzt.saturating_mul(2).min(grenze);
    // Kleine Schritte bringen nichts, kosten aber einen ganzen Aufruf
    if neu < jetzt + jetzt / 4 {
        return None;
    }
    let mut b = body.clone();
    b["max_tokens"] = serde_json::json!(neu);
    Some(b)
}

/// Fehlertext, wenn die Antwort auch nach dem Erhöhen abgeschnitten war.
pub fn noch_abgeschnitten(body: &Value) -> Error {
    let n = body.get("max_tokens").and_then(Value::as_u64).unwrap_or(0);
    Error::Ungueltig(format!(
        "Die Antwort des Modells wurde auch mit {} Tokens noch abgeschnitten. Bitte unter „Modelle“ den Denkaufwand senken oder ein anderes Modell wählen.",
        tausender(n)
    ))
}

fn tausender(n: u64) -> String {
    let s = n.to_string();
    let mut aus = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            aus.push('.');
        }
        aus.push(c);
    }
    aus
}

/// Sendet die Anfrage und wertet sie aus.
pub async fn senden(
    client: &OpenRouter,
    body: &Value,
    info: Option<&ModelInfo>,
) -> Result<Antwort> {
    let v = client.chat_raw(body).await?;
    auswerten(&v, info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn kosten_aus_usage_oder_preisen() {
        let v = json!({
            "model": "x/y",
            "choices": [{ "message": { "content": "{}" }, "finish_reason": "stop" }],
            "usage": { "prompt_tokens": 1000, "completion_tokens": 500, "cost": 0.0123 }
        });
        let a = auswerten(&v, None).unwrap();
        assert_eq!(a.nutzung.kosten, 0.0123);
        assert!(!a.nutzung.geschaetzt);

        let v = json!({
            "choices": [{ "message": { "content": [{ "type": "text", "text": "{\"a\":1}" }] } }],
            "usage": { "prompt_tokens": 1_000_000, "completion_tokens": 100_000 }
        });
        let info = ModelInfo {
            id: "x/y".into(),
            name: "Y".into(),
            provider: "x".into(),
            created: 0,
            context_length: None,
            price_in_per_m: Some(2.0),
            price_out_per_m: Some(10.0),
            reads_images: true,
            supports_reasoning: true,
            supports_structured: true,
            supports_temperature: true,
            max_completion_tokens: None,
        };
        let a = auswerten(&v, Some(&info)).unwrap();
        assert!((a.nutzung.kosten - 3.0).abs() < 1e-9);
        assert!(a.nutzung.geschaetzt);
        assert_eq!(a.inhalt, "{\"a\":1}");
    }

    #[test]
    fn mehr_tokens_verdoppelt_bis_zur_grenze() {
        let b = json!({ "model": "x", "max_tokens": 16000 });
        let b2 = mehr_tokens(&b, None).unwrap();
        assert_eq!(b2["max_tokens"], 32000);
        assert_eq!(b2["model"], "x");
        let b3 = mehr_tokens(&b2, None).unwrap();
        assert_eq!(b3["max_tokens"], 64000);
        // 64.000 → 65.536 wäre nur ein kleiner Schritt
        assert!(mehr_tokens(&b3, None).is_none());
        // Grenze des Modells aus der Bibliothek
        let info = ModelInfo {
            id: "x".into(),
            name: "x".into(),
            provider: "x".into(),
            created: 0,
            context_length: None,
            price_in_per_m: None,
            price_out_per_m: None,
            reads_images: true,
            supports_reasoning: true,
            supports_structured: true,
            supports_temperature: true,
            max_completion_tokens: Some(20000),
        };
        assert_eq!(mehr_tokens(&b, Some(&info)).unwrap()["max_tokens"], 20000);
        // Ohne Limit lässt sich nichts erhöhen
        assert!(mehr_tokens(&json!({ "model": "x" }), None).is_none());
        assert!(noch_abgeschnitten(&b3)
            .to_string()
            .contains("64.000 Tokens"));
    }

    #[test]
    fn abgeschnitten() {
        let v = json!({
            "choices": [{ "message": { "content": "{\"a\":" }, "finish_reason": "length" }],
            "usage": { "prompt_tokens": 10, "completion_tokens": 10, "cost": 0.5 }
        });
        assert!(matches!(auswerten(&v, None), Err(Error::Abgeschnitten(c)) if c == 0.5));
    }
}
