//! KI-Erkennung eines Erwartungshorizonts in beliebigem Format. Greift,
//! wenn der regelbasierte Import (godtest-Format) nichts oder nur Unsicheres
//! findet. Der Erwartungshorizont enthält keine personenbezogenen Daten.
//! Das Ergebnis prüft die Lehrkraft im Editor.

use serde::Deserialize;
use serde_json::{json, Value};

use super::anfragen::{be_modus, ModellParameter};
use super::aufruf::{self, Nutzung};
use super::prompts::fuellen;
use super::schema;
use crate::ewh::{Afb, AfbAnteil, Aufgabe, Element, ElementArt, Erwartungshorizont, Kopf, Stufe};
use crate::models::ModelInfo;
use crate::openrouter::{provider_prefs, OpenRouter};
use crate::slots::SlotConfig;
use crate::{Error, Result};

/// Mindestens so viele Ausgabe-Tokens: ein ganzer Erwartungshorizont ist lang.
const MIN_TOKENS: u32 = 16_000;
/// Längere Dokumente werden gekürzt (Material, Anhänge stehen meist hinten).
const MAX_ZEICHEN: usize = 120_000;

#[derive(Deserialize)]
struct Antwort {
    #[serde(default)]
    kopf: RohKopf,
    #[serde(default)]
    stufe: String,
    aufgaben: Vec<RohAufgabe>,
}

#[derive(Deserialize, Default)]
struct RohKopf {
    #[serde(default)]
    titel: String,
    #[serde(default)]
    thema: String,
    #[serde(default)]
    lerngruppe: String,
    #[serde(default)]
    datum: String,
    #[serde(default)]
    schuljahr: String,
}

#[derive(Deserialize)]
struct RohAufgabe {
    nr: String,
    #[serde(default)]
    text: String,
    max_be: f64,
    #[serde(default)]
    loesung: String,
    #[serde(default)]
    afb: String,
    #[serde(default)]
    raster: bool,
    #[serde(default)]
    elemente: Vec<RohElement>,
}

#[derive(Deserialize)]
struct RohElement {
    titel: String,
    #[serde(default)]
    text: String,
    max_be: f64,
    #[serde(default)]
    afb: String,
}

pub fn schema() -> Value {
    let afb = json!({ "type": "string", "enum": ["I", "II", "III", ""] });
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["kopf", "stufe", "aufgaben"],
        "properties": {
            "kopf": {
                "type": "object",
                "additionalProperties": false,
                "required": ["titel", "thema", "lerngruppe", "datum", "schuljahr"],
                "properties": {
                    "titel": { "type": "string" },
                    "thema": { "type": "string" },
                    "lerngruppe": { "type": "string" },
                    "datum": { "type": "string" },
                    "schuljahr": { "type": "string" }
                }
            },
            "stufe": { "type": "string", "enum": ["oberstufe", "sek1", "unbekannt"] },
            "aufgaben": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["nr", "text", "max_be", "loesung", "afb", "raster", "elemente"],
                    "properties": {
                        "nr": { "type": "string" },
                        "text": { "type": "string" },
                        "max_be": { "type": "number" },
                        "loesung": { "type": "string" },
                        "afb": afb,
                        "raster": { "type": "boolean" },
                        "elemente": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "additionalProperties": false,
                                "required": ["titel", "text", "max_be", "afb"],
                                "properties": {
                                    "titel": { "type": "string" },
                                    "text": { "type": "string" },
                                    "max_be": { "type": "number" },
                                    "afb": afb
                                }
                            }
                        }
                    }
                }
            }
        }
    })
}

fn leer_zu_none(s: String) -> Option<String> {
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// Wandelt die Modellantwort in einen Erwartungshorizont.
/// `stufe_projekt` gilt, wenn das Modell die Stufe nicht erkennt.
pub fn auswerten(v: Value, stufe_projekt: Stufe) -> Result<Erwartungshorizont> {
    let roh: Antwort = serde_json::from_value(v)
        .map_err(|e| Error::Ungueltig(format!("Antwort hat ein unerwartetes Format: {e}")))?;
    let (stufe, erkannt) = match roh.stufe.as_str() {
        "oberstufe" => (Stufe::Oberstufe, true),
        "sek1" => (Stufe::Sek1, true),
        _ => (stufe_projekt, false),
    };
    let mut hinweise = Vec::new();
    let mut aufgaben = Vec::new();
    for a in roh.aufgaben {
        let nr =
            a.nr.trim()
                .trim_start_matches("Aufgabe")
                .trim()
                .trim_end_matches(['.', ')', ':'])
                .to_string();
        if nr.is_empty() || !a.max_be.is_finite() || a.max_be <= 0.0 {
            continue;
        }
        let afb_a = Afb::parse(&a.afb);
        let art = if a.raster {
            ElementArt::Raster
        } else {
            ElementArt::Element
        };
        let mut elemente: Vec<Element> = a
            .elemente
            .into_iter()
            .filter(|e| e.max_be.is_finite() && e.max_be > 0.0)
            .map(|e| Element {
                id: String::new(),
                titel: e.titel.trim().to_string(),
                text: e.text.trim().to_string(),
                max_be: e.max_be,
                art,
                afb: Afb::parse(&e.afb).or(afb_a),
            })
            .collect();
        if elemente.is_empty() {
            elemente.push(Element {
                id: String::new(),
                titel: "Gesamte Aufgabe".into(),
                text: a.loesung.trim().to_string(),
                max_be: a.max_be,
                art: ElementArt::Element,
                afb: afb_a,
            });
        }
        let summe: f64 = elemente.iter().map(|e| e.max_be).sum();
        if (summe - a.max_be).abs() > 1e-9 {
            hinweise.push(format!(
                "Aufgabe {nr}: Die Elemente ergeben {} BE, die Aufgabe hat {} BE. Bitte prüfen.",
                crate::ewh::be_text(summe),
                crate::ewh::be_text(a.max_be)
            ));
        }
        aufgaben.push(Aufgabe {
            nr,
            text: a.text.trim().to_string(),
            max_be: a.max_be,
            loesung: a.loesung.trim().to_string(),
            elemente,
            afb: afb_a
                .map(|afb| {
                    vec![AfbAnteil {
                        afb,
                        be: a.max_be,
                        zusatz: None,
                    }]
                })
                .unwrap_or_default(),
            hat_raster: a.raster,
        });
    }
    if aufgaben.is_empty() {
        return Err(Error::Ungueltig(
            "Auch die KI hat in der Datei keine Aufgaben mit BE gefunden. Ist es wirklich ein Erwartungshorizont?".into(),
        ));
    }
    hinweise.insert(
        0,
        "Mit KI erkannt: Bitte Aufgaben, BE und Elemente genau prüfen.".into(),
    );
    let mut e = Erwartungshorizont {
        kopf: Kopf {
            titel: roh.kopf.titel.trim().to_string(),
            schule: None,
            schuljahr: leer_zu_none(roh.kopf.schuljahr),
            thema: leer_zu_none(roh.kopf.thema),
            lerngruppe: leer_zu_none(roh.kopf.lerngruppe),
            datum: leer_zu_none(roh.kopf.datum),
            gleichwertig_hinweis: false,
        },
        stufe,
        aufgaben,
        gesamt_be_dokument: None,
        notenschluessel: None,
        import_hinweise: hinweise,
        stufe_erkannt: erkannt,
    };
    e.renumber();
    Ok(e)
}

/// Schickt das Dokument (als Markdown) an das Modell.
#[allow(clippy::too_many_arguments)]
pub async fn erkennen(
    client: &OpenRouter,
    slot: &SlotConfig,
    info: Option<&ModelInfo>,
    vorlage: &str,
    dokument: &str,
    stufe_projekt: Stufe,
    halbe_be: bool,
    zdr_only: bool,
) -> Result<(Erwartungshorizont, Nutzung)> {
    if dokument.trim().chars().count() < 20 {
        return Err(Error::Ungueltig(
            "In der Datei steht kein lesbarer Text. Ist es ein eingescanntes PDF? Dann bitte die Word-Datei oder ein PDF mit Text wählen.".into(),
        ));
    }
    let dokument: String = dokument.chars().take(MAX_ZEICHEN).collect();
    let system = fuellen(vorlage, &[("{BE_MODUS}", be_modus(halbe_be))]);
    let mut p = ModellParameter::aus(slot, info);
    p.max_tokens = Some(p.max_tokens.unwrap_or(MIN_TOKENS).max(MIN_TOKENS));
    let mut body = p.body(
        json!([
            { "role": "system", "content": system },
            { "role": "user", "content": format!("## Erwartungshorizont\n\n{dokument}") },
        ]),
        Some(("erwartungshorizont", schema())),
        &provider_prefs(zdr_only),
    );
    let mut kosten_vorher = 0.0;
    let a = loop {
        match aufruf::senden(client, &body, info).await {
            Err(Error::Abgeschnitten(k)) => {
                kosten_vorher += k;
                match aufruf::mehr_tokens(&body, info) {
                    Some(b) => body = b,
                    None => return Err(aufruf::noch_abgeschnitten(&body)),
                }
            }
            r => break r?,
        }
    };
    let mut nutzung = a.nutzung;
    nutzung.kosten += kosten_vorher;
    let e = auswerten(schema::json_aus_text(&a.inhalt)?, stufe_projekt)?;
    Ok((e, nutzung))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antwort_wird_uebernommen() {
        let v = json!({
            "kopf": { "titel": "Test", "thema": "", "lerngruppe": "9b", "datum": "", "schuljahr": "" },
            "stufe": "unbekannt",
            "aufgaben": [
                { "nr": "Aufgabe 1.", "text": "Nennen Sie …", "max_be": 3, "loesung": "a, b, c", "afb": "I", "raster": false,
                  "elemente": [
                    { "titel": "a", "text": "a", "max_be": 1, "afb": "" },
                    { "titel": "b", "text": "b", "max_be": 2, "afb": "" }
                  ] },
                { "nr": "2", "text": "Erörtern …", "max_be": 4, "loesung": "", "afb": "", "raster": true, "elemente": [] }
            ]
        });
        let e = auswerten(v, Stufe::Sek1).unwrap();
        assert_eq!(e.stufe, Stufe::Sek1);
        assert!(!e.stufe_erkannt);
        assert_eq!(e.aufgabennummern(), ["1", "2"]);
        assert_eq!(e.aufgaben[0].elemente[0].id, "1-1");
        assert_eq!(e.aufgaben[0].elemente[1].afb, Some(Afb::I));
        assert_eq!(e.aufgaben[1].elemente.len(), 1);
        assert_eq!(e.gesamt_be(), 7.0);
        assert_eq!(e.kopf.lerngruppe.as_deref(), Some("9b"));
    }

    #[test]
    fn ohne_aufgaben_fehler() {
        let v = json!({ "kopf": {}, "stufe": "sek1", "aufgaben": [] });
        assert!(auswerten(v, Stufe::Oberstufe).is_err());
    }
}
