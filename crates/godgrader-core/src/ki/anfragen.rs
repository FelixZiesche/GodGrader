//! Anfragen an die Modelle, **strikt getrennt**:
//!
//! - [`AbschreibAnfrage`] kann nur aus Seitenbildern und der Liste der
//!   Aufgabennummern entstehen. Sie hat kein Feld, in das Aufgabentexte,
//!   Lösungen oder Bewertungselemente passen würden.
//! - [`BewertAnfrage`] enthält nur Text. Der Nachrichteninhalt ist ein
//!   einfacher String, Bilder sind damit technisch ausgeschlossen.
//!
//! Tests prüfen beides am fertigen JSON (siehe unten und
//! `tests/pipeline_fake.rs`).

use serde_json::{json, Value};

use super::prompts::fuellen;
use super::schema;
use super::speicher::MassstabBeispiel;
use super::strenge::{self, Strenge};
use crate::ewh::{be_text, Afb, Aufgabe, ElementArt, Erwartungshorizont, Stufe};
use crate::models::ModelInfo;
use crate::slots::SlotConfig;

/// Modellparameter für einen Aufruf, aus Slot und Modellbibliothek.
#[derive(Debug, Clone)]
pub struct ModellParameter {
    pub model: String,
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
    pub reasoning: Option<&'static str>,
    pub structured: bool,
}

impl ModellParameter {
    /// Unbekannte Modelle (nicht in der Bibliothek) bekommen alle Felder;
    /// OpenRouter ignoriert, was ein Modell nicht kann.
    pub fn aus(slot: &SlotConfig, info: Option<&ModelInfo>) -> Self {
        let temp_ok = info.map(|m| m.supports_temperature).unwrap_or(true);
        let reas_ok = info.map(|m| m.supports_reasoning).unwrap_or(true);
        ModellParameter {
            model: slot.model.clone(),
            temperature: temp_ok.then_some(slot.temperature),
            max_tokens: slot.max_tokens,
            reasoning: if reas_ok {
                slot.reasoning.api_value()
            } else {
                None
            },
            structured: info.map(|m| m.supports_structured).unwrap_or(false),
        }
    }

    pub(crate) fn body(
        &self,
        messages: Value,
        schema: Option<(&str, Value)>,
        provider: &Value,
    ) -> Value {
        let mut b = json!({
            "model": self.model,
            "messages": messages,
            "provider": provider,
            "usage": { "include": true },
        });
        if let Some(t) = self.temperature {
            b["temperature"] = json!(t);
        }
        if let Some(m) = self.max_tokens {
            b["max_tokens"] = json!(m);
        }
        if let Some(r) = self.reasoning {
            b["reasoning"] = json!({ "effort": r });
        }
        if let (true, Some((name, s))) = (self.structured, schema) {
            b["response_format"] = json!({
                "type": "json_schema",
                "json_schema": { "name": name, "strict": true, "schema": s }
            });
        }
        b
    }
}

// ------------------------------------------------------------------
// Schritt 1: Abschreiben
// ------------------------------------------------------------------

/// Ein aufbereitetes Seitenbild (JPEG, schon geschwärzt).
#[derive(Debug, Clone)]
pub struct Seitenbild {
    /// z. B. „Seite 2“ oder „Seite 2, obere Hälfte“.
    pub bezeichnung: String,
    pub jpeg: Vec<u8>,
}

/// Anfrage an das Abschreiben-Modell. Felder privat: nur über [`AbschreibAnfrage::neu`].
#[derive(Debug, Clone)]
pub struct AbschreibAnfrage {
    aufgabennummern: Vec<String>,
    seiten: Vec<Seitenbild>,
}

impl AbschreibAnfrage {
    /// Übernimmt aus dem Erwartungshorizont **nur die Aufgabennummern**.
    pub fn neu(ewh: &Erwartungshorizont, seiten: Vec<Seitenbild>) -> Self {
        AbschreibAnfrage {
            aufgabennummern: ewh.aufgabennummern(),
            seiten,
        }
    }

    pub fn aufgabennummern(&self) -> &[String] {
        &self.aufgabennummern
    }

    pub fn seitenzahl(&self) -> usize {
        self.seiten.len()
    }

    pub fn body(&self, vorlage: &str, p: &ModellParameter, provider: &Value) -> Value {
        let liste = self.aufgabennummern.join(", ");
        let system = fuellen(vorlage, &[("{AUFGABENLISTE}", &liste)]);
        let mut inhalt = vec![json!({
            "type": "text",
            "text": format!(
                "Hier sind die {} Seitenbilder einer Klausur in der richtigen Reihenfolge. Mögliche Aufgabennummern: {liste}. Den Namen oder das Namenskürzel des Schülers selbst (z. B. am Seitenrand oder in der Kopfzeile) nicht abschreiben.",
                self.seiten.len()
            )
        })];
        for s in &self.seiten {
            inhalt.push(json!({ "type": "text", "text": s.bezeichnung }));
            inhalt.push(json!({
                "type": "image_url",
                "image_url": { "url": crate::scans::data_url_jpeg(&s.jpeg) }
            }));
        }
        let messages = json!([
            { "role": "system", "content": system },
            { "role": "user", "content": inhalt },
        ]);
        p.body(
            messages,
            Some(("abschrift", schema::abschrift_schema(&self.aufgabennummern))),
            provider,
        )
    }
}

// ------------------------------------------------------------------
// Schritt 2: Bewerten (auch Zweitmeinung)
// ------------------------------------------------------------------

/// Ein Bewertungselement, wie es das Bewerten-Modell sieht.
#[derive(Debug, Clone, PartialEq)]
pub struct BewertElement {
    pub id: String,
    pub titel: String,
    pub text: String,
    pub max_be: f64,
    pub raster: bool,
    /// AFB des Elements (eigener Eintrag oder einziger AFB der Aufgabe).
    pub afb: Option<Afb>,
}

/// Aufgabe aus dem Erwartungshorizont für die Bewertung.
#[derive(Debug, Clone, PartialEq)]
pub struct BewertAufgabe {
    pub nr: String,
    pub text: String,
    pub max_be: f64,
    pub loesung: String,
    pub elemente: Vec<BewertElement>,
    /// Alle AFB der Aufgabe (AFB-Übersicht und Elemente), sortiert.
    pub afb: Vec<Afb>,
}

impl BewertAufgabe {
    pub fn aus(a: &Aufgabe) -> Self {
        let mut afb: Vec<Afb> = a
            .afb
            .iter()
            .map(|x| x.afb)
            .chain(a.elemente.iter().filter_map(|e| e.afb))
            .collect();
        afb.sort();
        afb.dedup();
        // Einziger AFB der Aufgabe gilt für Elemente ohne eigenen Eintrag.
        let einziger = (a.afb.len() == 1).then(|| a.afb[0].afb);
        BewertAufgabe {
            afb,
            nr: a.nr.clone(),
            text: a.text.clone(),
            max_be: a.max_be,
            loesung: a.loesung.clone(),
            elemente: a
                .elemente
                .iter()
                .map(|e| BewertElement {
                    id: e.id.clone(),
                    titel: e.titel.clone(),
                    text: e.text.clone(),
                    max_be: e.max_be,
                    raster: e.art == ElementArt::Raster,
                    afb: e.afb.or(einziger),
                })
                .collect(),
        }
    }
}

/// Anfrage an das Bewerten-Modell: nur Text, keine Bilder.
#[derive(Debug, Clone)]
pub struct BewertAnfrage {
    pub aufgabe: BewertAufgabe,
    /// Abschrift dieser Aufgabe (ggf. von der Lehrkraft korrigiert).
    pub abschrift: String,
    pub stufe: Stufe,
    pub halbe_be: bool,
    /// Abschriften früherer Teilaufgaben derselben Hauptaufgabe (Nummer,
    /// Text), damit das Modell Folgefehler erkennt („2b“ rechnet mit dem
    /// Ergebnis aus „2a“ weiter). Werden nicht bewertet.
    pub vorher: Vec<(String, String)>,
    /// Von der Lehrkraft bestätigte Bewertungen derselben Aufgabe bei
    /// anderen Schülern: ihr Maßstab.
    pub beispiele: Vec<MassstabBeispiel>,
    /// Bewertungsstrenge der Lehrkraft je AFB.
    pub strenge: Strenge,
}

/// Längste Abschrift eines Maßstab-Beispiels (Zeichen), damit die Anfrage
/// nicht ausufert.
const BEISPIEL_MAX_ZEICHEN: usize = 1500;

/// Hauptnummer einer Aufgabe: „1a“ → „1“, „3.2“ → „3“, „4“ → „4“.
pub fn hauptnummer(nr: &str) -> String {
    nr.trim()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect()
}

/// Frühere Teilaufgaben derselben Hauptaufgabe in der Reihenfolge des
/// Erwartungshorizonts.
pub fn fruehere_teilaufgaben<'a>(nummern: &'a [String], nr: &str) -> Vec<&'a String> {
    let h = hauptnummer(nr);
    if h.is_empty() {
        return vec![];
    }
    nummern
        .iter()
        .take_while(|n| n.as_str() != nr)
        .filter(|n| hauptnummer(n) == h)
        .collect()
}

pub fn stufe_text(s: Stufe) -> &'static str {
    match s {
        Stufe::Oberstufe => "Oberstufe, Notenpunkte 0–15",
        Stufe::Sek1 => "Sekundarstufe I, Noten 1–6",
    }
}

pub fn be_modus(halbe_be: bool) -> &'static str {
    if halbe_be {
        "ganze oder halbe BE"
    } else {
        "nur ganze BE"
    }
}

impl BewertAnfrage {
    pub fn nutzertext(&self) -> String {
        let a = &self.aufgabe;
        let mut t = format!(
            "## Aufgabe {}  ({} BE)\n\n{}\n\n## Bewertungselemente\n\n",
            a.nr,
            be_text(a.max_be),
            a.text.trim()
        );
        for e in &a.elemente {
            // Text eingerückt und zeilengetreu: Tabellen im Erwartungshorizont
            // bleiben lesbar (früher alles in eine Zeile gequetscht).
            let text: Vec<&str> = e.text.trim().lines().collect();
            let afb = match (e.afb, self.strenge.ist_normal()) {
                (Some(x), false) => format!(" [AFB {x:?}]"),
                _ => String::new(),
            };
            t.push_str(&format!(
                "- element_id `{}`{}{} – {} (max. {} BE){}\n",
                e.id,
                if e.raster { " [Rasterkriterium]" } else { "" },
                afb,
                e.titel.trim(),
                be_text(e.max_be),
                if text.is_empty() { "" } else { ":" }
            ));
            for z in text {
                if !z.trim().is_empty() {
                    t.push_str(&format!("    {}\n", z.trim_end()));
                }
            }
        }
        if !a.loesung.trim().is_empty() {
            t.push_str(&format!(
                "\n## Erwartungshorizont (vollständig)\n\n{}\n",
                a.loesung.trim()
            ));
        }
        t.push_str("\nAndere sachlich richtige Lösungen sind gleichwertig.\n");
        t.push_str(&strenge::abschnitt(&self.strenge, &a.afb));
        let vorher: Vec<_> = self
            .vorher
            .iter()
            .filter(|(_, text)| !text.trim().is_empty())
            .collect();
        if !vorher.is_empty() {
            t.push_str(
                "\n## Frühere Teilaufgaben desselben Schülers (nur zum Erkennen von Folgefehlern, nicht bewerten)\n",
            );
            for (nr, text) in vorher {
                t.push_str(&format!("\n### Aufgabe {}\n\n{}\n", nr, text.trim()));
            }
        }
        if !self.beispiele.is_empty() {
            t.push_str("\n## Maßstab der Lehrkraft: so hat sie diese Aufgabe bei anderen Schülern bewertet\n");
            let strenge_text = strenge::abschnitt(&self.strenge, &a.afb);
            if strenge_text.is_empty() {
                t.push_str("Übernimm ihre Strenge und Auslegung. Bewertet wird aber nur die Abschrift unten.\n");
            } else {
                t.push_str("Übernimm ihre Auslegung. Für die Strenge gilt der Abschnitt „Bewertungsstrenge der Lehrkraft“ oben, er ist neuer. Bewertet wird aber nur die Abschrift unten.\n");
            }
            for (i, b) in self.beispiele.iter().enumerate() {
                let mut ab: String = b
                    .abschrift
                    .trim()
                    .chars()
                    .take(BEISPIEL_MAX_ZEICHEN)
                    .collect();
                if b.abschrift.trim().chars().count() > BEISPIEL_MAX_ZEICHEN {
                    ab.push_str(" […]");
                }
                t.push_str(&format!(
                    "\n### Beispiel {}\n\nAntwort:\n{}\n\nBewertung der Lehrkraft:\n",
                    i + 1,
                    ab
                ));
                for (id, f, ki, kommentar) in &b.elemente {
                    let titel = a
                        .elemente
                        .iter()
                        .find(|e| &e.id == id)
                        .map(|e| e.titel.trim())
                        .unwrap_or("");
                    t.push_str(&format!("- `{}` {}: {} BE", id, titel, be_text(*f)));
                    if let Some(k) = ki.filter(|k| (k - f).abs() > 1e-9) {
                        t.push_str(&format!(" (KI hatte {} BE vorgeschlagen)", be_text(k)));
                    }
                    if !kommentar.trim().is_empty() {
                        t.push_str(&format!(" – Anmerkung: {}", kommentar.trim()));
                    }
                    t.push('\n');
                }
            }
        }
        t.push_str(&format!(
            "\n## Abschrift der Schülerantwort zu Aufgabe {}\n\n{}\n",
            a.nr,
            if self.abschrift.trim().is_empty() {
                "(keine Antwort)"
            } else {
                self.abschrift.trim()
            }
        ));
        t
    }

    pub fn body(&self, vorlage: &str, p: &ModellParameter, provider: &Value) -> Value {
        let system = fuellen(
            vorlage,
            &[
                ("{STUFE}", stufe_text(self.stufe)),
                ("{BE_MODUS}", be_modus(self.halbe_be)),
            ],
        );
        let ids: Vec<String> = self.aufgabe.elemente.iter().map(|e| e.id.clone()).collect();
        // Inhalt ist ein String: kein Platz für Bilder.
        let messages = json!([
            { "role": "system", "content": system },
            { "role": "user", "content": self.nutzertext() },
        ]);
        p.body(
            messages,
            Some((
                "bewertung",
                schema::bewertung_schema(&self.aufgabe.nr, &ids),
            )),
            provider,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ewh::{Element, Kopf};
    use crate::slots::SlotKind;

    pub(crate) fn ewh_mit_geheimnissen() -> Erwartungshorizont {
        let mut e = Erwartungshorizont {
            kopf: Kopf {
                titel: "Test".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        for (nr, wort) in [("1a", "GEHEIMLÖSUNG"), ("2", "MUSTERANTWORT")] {
            e.aufgaben.push(Aufgabe {
                nr: nr.into(),
                text: format!("Aufgabentext AUFGABENGEHEIMNIS {nr}"),
                max_be: 4.0,
                loesung: format!("Lösung {wort}"),
                elemente: vec![Element {
                    id: format!("{nr}-1"),
                    titel: format!("Titel ELEMENTTITEL {nr}"),
                    text: format!("Erwartet {wort}"),
                    max_be: 4.0,
                    art: ElementArt::Element,
                    afb: None,
                }],
                afb: vec![],
                hat_raster: false,
            });
        }
        e
    }

    #[test]
    fn abschreiben_ohne_erwartungshorizont() {
        let ewh = ewh_mit_geheimnissen();
        let a = AbschreibAnfrage::neu(
            &ewh,
            vec![Seitenbild {
                bezeichnung: "Seite 1".into(),
                jpeg: vec![0xFF, 0xD8, 0xFF],
            }],
        );
        let p = ModellParameter::aus(&SlotConfig::default_for(SlotKind::Abschreiben), None);
        let body = a.body(
            super::super::prompts::PromptArt::Abschreiben.standard(),
            &p,
            &crate::openrouter::provider_prefs(false),
        );
        let s = body.to_string();
        for verboten in [
            "GEHEIMLÖSUNG",
            "MUSTERANTWORT",
            "AUFGABENGEHEIMNIS",
            "ELEMENTTITEL",
            "Erwartet",
        ] {
            assert!(
                !s.contains(verboten),
                "Abschreib-Anfrage enthält {verboten}"
            );
        }
        assert!(s.contains("1a, 2"));
        assert!(s.contains("data:image/jpeg;base64,"));
        assert_eq!(body["provider"]["data_collection"], "deny");
    }

    #[test]
    fn bewerten_ohne_bilder() {
        let ewh = ewh_mit_geheimnissen();
        let b = BewertAnfrage {
            aufgabe: BewertAufgabe::aus(&ewh.aufgaben[0]),
            abschrift: "Die Antwort".into(),
            stufe: Stufe::Oberstufe,
            halbe_be: false,
            vorher: vec![("0a".into(), "Vorherige Rechnung 42".into())],
            beispiele: vec![MassstabBeispiel {
                abschrift: "Beispielantwort XY".into(),
                elemente: vec![("1a-1".into(), 2.0, Some(4.0), "zu knapp".into())],
            }],
            strenge: Strenge::default(),
        };
        let p = ModellParameter::aus(&SlotConfig::default_for(SlotKind::Bewerten), None);
        let body = b.body(
            super::super::prompts::PromptArt::Bewerten.standard(),
            &p,
            &crate::openrouter::provider_prefs(true),
        );
        let s = body.to_string();
        assert!(!s.contains("image_url"));
        assert!(!s.contains("data:image"));
        assert!(body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["content"].is_string()));
        assert!(s.contains("GEHEIMLÖSUNG") && s.contains("Die Antwort"));
        assert!(s.contains("nur ganze BE"));
        assert!(s.contains("Folgefehler") && s.contains("Vorherige Rechnung 42"));
        assert!(
            s.contains("Beispielantwort XY")
                && s.contains("KI hatte 4 BE")
                && s.contains("zu knapp")
        );
        assert_eq!(body["provider"]["zdr"], true);
    }

    #[test]
    fn strenge_im_nutzertext() {
        let mut ewh = ewh_mit_geheimnissen();
        ewh.aufgaben[0].afb = vec![crate::ewh::AfbAnteil {
            afb: Afb::III,
            be: ewh.aufgaben[0].max_be,
            zusatz: None,
        }];
        let mut b = BewertAnfrage {
            aufgabe: BewertAufgabe::aus(&ewh.aufgaben[0]),
            abschrift: "Antwort".into(),
            stufe: Stufe::Oberstufe,
            halbe_be: true,
            vorher: vec![],
            beispiele: vec![],
            strenge: Strenge::default(),
        };
        assert_eq!(b.aufgabe.afb, vec![Afb::III]);
        assert!(b.aufgabe.elemente.iter().all(|e| e.afb == Some(Afb::III)));
        let t = b.nutzertext();
        assert!(!t.contains("Bewertungsstrenge") && !t.contains("[AFB III]"));
        b.strenge.afb_iii = -1;
        let t = b.nutzertext();
        assert!(t.contains("Bewertungsstrenge der Lehrkraft") && t.contains("[AFB III]"));
        assert!(t.contains("AFB III: Etwas großzügiger"));
        // Andere AFB verstellt: Aufgabe nicht betroffen
        b.strenge = Strenge {
            afb_i: 2,
            ..Default::default()
        };
        assert!(!b.nutzertext().contains("Bewertungsstrenge"));
    }

    #[test]
    fn fruehere_teilaufgaben_fuer_folgefehler() {
        let n: Vec<String> = ["1a", "1b", "2a", "2b", "2c", "3", "10a"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(hauptnummer("2b"), "2");
        assert_eq!(hauptnummer("10a"), "10");
        assert_eq!(fruehere_teilaufgaben(&n, "2c"), vec!["2a", "2b"]);
        assert!(fruehere_teilaufgaben(&n, "2a").is_empty());
        assert!(fruehere_teilaufgaben(&n, "3").is_empty());
        assert_eq!(fruehere_teilaufgaben(&n, "1b"), vec!["1a"]);
    }

    #[test]
    fn parameter_nach_faehigkeiten() {
        let mut slot = SlotConfig::default_for(SlotKind::Bewerten);
        slot.reasoning = crate::slots::ReasoningEffort::Hoch;
        let info = ModelInfo {
            id: "x/y".into(),
            name: "Y".into(),
            provider: "x".into(),
            created: 0,
            context_length: None,
            price_in_per_m: None,
            price_out_per_m: None,
            reads_images: false,
            supports_reasoning: false,
            supports_structured: true,
            supports_temperature: false,
            max_completion_tokens: None,
        };
        let p = ModellParameter::aus(&slot, Some(&info));
        assert!(p.temperature.is_none() && p.reasoning.is_none() && p.structured);
        let p2 = ModellParameter::aus(&slot, None);
        assert_eq!(p2.reasoning, Some("high"));
        assert!(!p2.structured);
    }
}
