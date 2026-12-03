//! Namensfelder lesen lassen: Das Lesemodell bekommt **nur** die
//! ausgeschnittenen Namensfelder einer Klausur, keine Klassenliste und
//! keinen Klausurinhalt. Es gibt wörtlich wieder, was dort steht; der
//! Abgleich mit der Klassenliste passiert lokal (`crate::namen`).

use serde::Deserialize;
use serde_json::{json, Value};

use super::anfragen::ModellParameter;
use super::aufruf::{self, Nutzung};
use super::schema;
use crate::models::ModelInfo;
use crate::namen::{Ausschnitt, Fund};
use crate::openrouter::{provider_prefs, OpenRouter};
use crate::slots::SlotConfig;
use crate::{Error, Result};

const SYSTEM: &str = "Du liest handschriftliche Namen. Du bekommst Ausschnitte aus dem Kopf von Klausurseiten. \
Gib für jeden Ausschnitt wörtlich wieder, was dort als Name oder Namenskürzel geschrieben steht \
(Vorname, Nachname, Initialen oder Kürzel wie „MB“). Vorgedruckte Wörter wie „Name:“ oder „Klasse:“ \
und Klassenangaben lässt du weg. Nichts erfinden oder ergänzen. Ist nichts oder nichts Lesbares \
geschrieben, gib einen leeren Text zurück. Antworte nur mit JSON nach dem Schema.";

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "ausschnitte": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "nr": { "type": "integer" },
                        "text": { "type": "string" }
                    },
                    "required": ["nr", "text"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["ausschnitte"],
        "additionalProperties": false
    })
}

/// Anfrage: nur die Ausschnitte, durchnummeriert.
pub fn body(ausschnitte: &[Ausschnitt], p: &ModellParameter, provider: &Value) -> Value {
    let mut inhalt = vec![json!({
        "type": "text",
        "text": format!(
            "{} Ausschnitte. Antworte als {{\"ausschnitte\": [{{\"nr\": 1, \"text\": \"…\"}}, …]}}.",
            ausschnitte.len()
        )
    })];
    for (i, a) in ausschnitte.iter().enumerate() {
        inhalt.push(json!({ "type": "text", "text": format!("Ausschnitt {}", i + 1) }));
        inhalt.push(json!({
            "type": "image_url",
            "image_url": { "url": crate::scans::data_url_jpeg(&a.jpeg) }
        }));
    }
    let messages = json!([
        { "role": "system", "content": SYSTEM },
        { "role": "user", "content": inhalt },
    ]);
    let mut p = p.clone();
    // Namen lesen braucht kein langes Nachdenken
    if p.reasoning.is_some() {
        p.reasoning = Some("low");
    }
    p.temperature = p.temperature.map(|_| 0.0);
    p.body(messages, Some(("namen", schema())), provider)
}

#[derive(Deserialize)]
struct Antwort {
    ausschnitte: Vec<Roh>,
}

#[derive(Deserialize)]
struct Roh {
    nr: i64,
    #[serde(default)]
    text: String,
}

/// Ordnet die Antwort den Seiten zu. Mehrere Ausschnitte einer Seite
/// werden zu einem Text zusammengefasst.
pub fn antwort_lesen(text: &str, ausschnitte: &[Ausschnitt]) -> Result<Vec<Fund>> {
    let roh: Antwort = serde_json::from_value(schema::json_aus_text(text)?)
        .map_err(|e| Error::Ungueltig(format!("Antwort hat ein unerwartetes Format: {e}")))?;
    let mut funde: Vec<Fund> = Vec::new();
    for r in roh.ausschnitte {
        let Some(a) = usize::try_from(r.nr - 1)
            .ok()
            .and_then(|i| ausschnitte.get(i))
        else {
            continue;
        };
        let t = r.text.trim();
        match funde.iter_mut().find(|f| f.seite == a.seite) {
            Some(f) if !t.is_empty() => {
                if !f.text.is_empty() {
                    f.text.push_str(" / ");
                }
                f.text.push_str(t);
            }
            Some(_) => {}
            None => funde.push(Fund {
                seite: a.seite,
                text: t.to_string(),
            }),
        }
    }
    funde.sort_by_key(|f| f.seite);
    Ok(funde)
}

/// Liest die Namensfelder einer Klausur. Liefert Funde, Nutzung und Modell.
pub async fn lesen(
    client: &OpenRouter,
    slot: &SlotConfig,
    info: Option<&ModelInfo>,
    ausschnitte: &[Ausschnitt],
    zdr_only: bool,
) -> Result<(Vec<Fund>, Nutzung, String)> {
    if ausschnitte.is_empty() {
        return Ok((vec![], Nutzung::default(), String::new()));
    }
    let b = body(
        ausschnitte,
        &ModellParameter::aus(slot, info),
        &provider_prefs(zdr_only),
    );
    let a = aufruf::senden(client, &b, info).await?;
    let funde = antwort_lesen(&a.inhalt, ausschnitte)?;
    Ok((funde, a.nutzung, a.modell))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slots::{SlotConfig, SlotKind};

    fn aus(seite: u32) -> Ausschnitt {
        Ausschnitt {
            seite,
            jpeg: vec![1, 2, 3],
        }
    }

    #[test]
    fn nur_bilder_ohne_klassenliste() {
        let slot = SlotConfig::default_for(SlotKind::Abschreiben);
        let b = body(
            &[aus(1), aus(2)],
            &ModellParameter::aus(&slot, None),
            &json!({}),
        );
        let s = b.to_string();
        assert_eq!(s.matches("data:image/jpeg").count(), 2);
        assert!(s.contains("Ausschnitt 2"));
        assert_eq!(b["messages"][1]["content"].as_array().unwrap().len(), 5);
    }

    #[test]
    fn antwort_zu_seiten() {
        let a = [aus(1), aus(1), aus(2), aus(3)];
        let f = antwort_lesen(
            r#"{"ausschnitte":[{"nr":1,"text":"Maria"},{"nr":2,"text":"Butzert"},{"nr":3,"text":"MB"},{"nr":4,"text":""},{"nr":9,"text":"x"}]}"#,
            &a,
        )
        .unwrap();
        assert_eq!(
            f,
            vec![
                Fund {
                    seite: 1,
                    text: "Maria / Butzert".into()
                },
                Fund {
                    seite: 2,
                    text: "MB".into()
                },
                Fund {
                    seite: 3,
                    text: "".into()
                },
            ]
        );
    }
}
