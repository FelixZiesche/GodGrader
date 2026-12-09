//! Stellen auf dem Scan finden (für „Haken auf dem Scan“ im Export): Das
//! Lese-Modell (Slot „Abschreiben“) bekommt die Seitenbilder einer Klausur und
//! die wörtlichen Zitate, auf die sich die Bewertung stützt, und nennt zu
//! jedem Zitat Bild und Rahmen. Es bekommt nur Schülertext, keine Lösungen,
//! keine BE und keine Bezeichnung der Klausur. Ergebnisse werden je Element
//! gespeichert und nur neu gesucht, wenn sich das Zitat ändert.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::Semaphore;

use super::anfragen::ModellParameter;
use super::aufruf;
use super::pipeline::PipelineKonfig;
use super::schema::json_aus_text;
use super::speicher::Aufruf;
use crate::openrouter::{provider_prefs, OpenRouter};
use crate::projekt::Projekt;
use crate::scans::KlausurStatus;
use crate::slots::SlotKind;
use crate::{Error, Result};

pub(crate) const SCHEMA_V9: &str = "
CREATE TABLE IF NOT EXISTS verortungen (
    klausur_id TEXT NOT NULL REFERENCES klausuren(id) ON DELETE CASCADE,
    element_id TEXT NOT NULL,
    beleg TEXT NOT NULL,
    seite_id TEXT,
    y0 REAL NOT NULL DEFAULT 0,
    x0 REAL NOT NULL DEFAULT 0,
    y1 REAL NOT NULL DEFAULT 0,
    x1 REAL NOT NULL DEFAULT 0,
    ey REAL NOT NULL DEFAULT -1,
    ex REAL NOT NULL DEFAULT -1,
    PRIMARY KEY (klausur_id, element_id, beleg)
);
ALTER TABLE bewertungen ADD COLUMN treffer TEXT NOT NULL DEFAULT '[]';
";

pub const PROMPT: &str = "Du findest Textstellen auf Fotos handschriftlicher Klausurseiten. Du bekommst die Seitenbilder (Bild 1, Bild 2 …) und nummerierte Zitate aus der Abschrift dieser Seiten. Suche zu jedem Zitat die Stelle, an der es handschriftlich steht. Die Abschrift kann kleine Abweichungen haben (Rechtschreibung, Satzzeichen, zusammengefügte Trennungen). Gib das Bild an und einen Rahmen um die ganze Stelle: box = [ymin, xmin, ymax, xmax] als ganze Zahlen von 0 bis 1000, bezogen auf Höhe und Breite des Bildes (oben links = 0, 0). Reicht ein Zitat über mehrere Zeilen, umfasst der Rahmen alle diese Zeilen. Gib außerdem ende = [y, x] an: den Punkt direkt hinter dem letzten Wort des Zitats (Mitte der Zeilenhöhe), ebenfalls von 0 bis 1000. Findest du ein Zitat nicht sicher, setze bild auf 0, box auf [0, 0, 0, 0] und ende auf [0, 0]. Antworte nur mit JSON nach dem vorgegebenen Schema.";

fn db(e: rusqlite::Error) -> Error {
    Error::Ungueltig(format!("Projektdatenbank: {e}"))
}

/// Gespeicherte Stelle eines Elements. `seite_id` = `None`: nicht gefunden.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Verortung {
    pub element_id: String,
    pub beleg: String,
    pub seite_id: Option<String>,
    pub y0: f64,
    pub x0: f64,
    pub y1: f64,
    pub x1: f64,
    /// Punkt hinter dem letzten Wort (Anteile); negativ = unbekannt.
    pub ey: f64,
    pub ex: f64,
}

impl Projekt {
    pub fn verortungen(&self, kid: &str) -> Result<Vec<Verortung>> {
        let mut st = self
            .conn()
            .prepare(
                "SELECT element_id, beleg, seite_id, y0, x0, y1, x1, ey, ex FROM verortungen WHERE klausur_id = ?1",
            )
            .map_err(db)?;
        let v = st
            .query_map([kid], |r| {
                Ok(Verortung {
                    element_id: r.get(0)?,
                    beleg: r.get(1)?,
                    seite_id: r.get(2)?,
                    y0: r.get(3)?,
                    x0: r.get(4)?,
                    y1: r.get(5)?,
                    x1: r.get(6)?,
                    ey: r.get(7)?,
                    ex: r.get(8)?,
                })
            })
            .map_err(db)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db)?;
        Ok(v)
    }

    pub fn verortung_speichern(&self, kid: &str, v: &Verortung) -> Result<()> {
        self.conn()
            .execute(
                "INSERT INTO verortungen (klausur_id, element_id, beleg, seite_id, y0, x0, y1, x1, ey, ex)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT(klausur_id, element_id, beleg) DO UPDATE SET
                   seite_id = excluded.seite_id, y0 = excluded.y0, x0 = excluded.x0,
                   y1 = excluded.y1, x1 = excluded.x1, ey = excluded.ey, ex = excluded.ex",
                params![
                    kid,
                    v.element_id,
                    v.beleg,
                    v.seite_id,
                    v.y0,
                    v.x0,
                    v.y1,
                    v.x1,
                    v.ey,
                    v.ex
                ],
            )
            .map_err(db)?;
        Ok(())
    }

    /// Zitate einer Klausur, deren Stelle noch gesucht werden muss:
    /// (element_id, Zitat). Je Element das Zitat der Bewertung („beleg“)
    /// und die Treffer (eine Stelle je erreichter BE).
    pub fn offene_verortungen(&self, kid: &str) -> Result<Vec<(String, String)>> {
        let vorh = self.verortungen(kid)?;
        let mut aus: Vec<(String, String)> = Vec::new();
        for b in self.bewertungen(kid)? {
            let zitate = std::iter::once(&b.beleg)
                .chain(b.treffer.iter())
                .map(|z| zitat(z))
                .filter(|z| !z.is_empty());
            for z in zitate {
                let da = vorh
                    .iter()
                    .any(|v| v.element_id == b.element_id && v.beleg == z)
                    || aus.iter().any(|(id, x)| id == &b.element_id && x == &z);
                if !da {
                    aus.push((b.element_id.clone(), z));
                }
            }
        }
        Ok(aus)
    }
}

/// Zitat ohne umschließende Anführungszeichen.
pub fn zitat(beleg: &str) -> String {
    beleg
        .trim()
        .trim_matches(['"', '„', '“', '”', '\''])
        .trim()
        .to_string()
}

pub fn schema(anzahl_bilder: usize) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["stellen"],
        "properties": {
            "stellen": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["nr", "bild", "box", "ende"],
                    "properties": {
                        "nr": { "type": "integer" },
                        "bild": { "type": "integer", "minimum": 0, "maximum": anzahl_bilder },
                        "box": { "type": "array", "items": { "type": "integer" } },
                        "ende": { "type": "array", "items": { "type": "integer" } }
                    }
                }
            }
        }
    })
}

/// Anfrage: nur Seitenbilder und Zitate.
pub fn body(p: &ModellParameter, bilder: &[Vec<u8>], zitate: &[String], zdr_only: bool) -> Value {
    let liste = zitate
        .iter()
        .enumerate()
        .map(|(i, z)| format!("{}: „{z}“", i + 1))
        .collect::<Vec<_>>()
        .join("\n");
    let mut inhalt = vec![json!({
        "type": "text",
        "text": format!("{} Seitenbilder einer Klausur. Zitate:\n{liste}", bilder.len()),
    })];
    for (i, b) in bilder.iter().enumerate() {
        inhalt.push(json!({ "type": "text", "text": format!("Bild {}", i + 1) }));
        inhalt.push(json!({
            "type": "image_url",
            "image_url": { "url": crate::scans::data_url_jpeg(b) }
        }));
    }
    p.body(
        json!([
            { "role": "system", "content": PROMPT },
            { "role": "user", "content": inhalt },
        ]),
        Some(("stellen", schema(bilder.len()))),
        &provider_prefs(zdr_only),
    )
}

/// Liest die Antwort: je Zitat (Index ab 0) Bildindex (ab 0) und Rahmen in
/// Anteilen (y0, x0, y1, x1). Unbrauchbare Rahmen gelten als nicht gefunden.
pub fn antwort_lesen(v: &Value, zitate: usize, bilder: usize) -> Vec<Option<(usize, [f64; 6])>> {
    let mut aus = vec![None; zitate];
    let Some(stellen) = v.get("stellen").and_then(Value::as_array) else {
        return aus;
    };
    for s in stellen {
        let nr = s.get("nr").and_then(Value::as_u64).unwrap_or(0) as usize;
        let bild = s.get("bild").and_then(Value::as_u64).unwrap_or(0) as usize;
        let b: Vec<f64> = s
            .get("box")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_default();
        if nr == 0 || nr > zitate || bild == 0 || bild > bilder || b.len() != 4 {
            continue;
        }
        let r4 = [b[0], b[1], b[2], b[3]].map(|x| (x / 1000.0).clamp(0.0, 1.0));
        // Endpunkt nur, wenn er im (etwas erweiterten) Rahmen liegt
        let ende: Vec<f64> = s
            .get("ende")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_f64)
                    .map(|x| x / 1000.0)
                    .collect()
            })
            .unwrap_or_default();
        let (ey, ex) = match ende[..] {
            [y, x]
                if y >= r4[0] - 0.02
                    && y <= r4[2] + 0.02
                    && x >= r4[1] - 0.02
                    && x <= r4[3] + 0.05 =>
            {
                (y.clamp(0.0, 1.0), x.clamp(0.0, 1.0))
            }
            _ => (-1.0, -1.0),
        };
        let r = [r4[0], r4[1], r4[2], r4[3], ey, ex];
        // Rahmen muss eine Fläche haben
        if r[2] - r[0] < 0.003 || r[3] - r[1] < 0.003 {
            continue;
        }
        aus[nr - 1] = Some((bild - 1, r));
    }
    aus
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct VerortErgebnis {
    /// Neu gesuchte Stellen.
    pub gesucht: usize,
    pub gefunden: usize,
    /// „Bezeichnung: Fehler“
    pub fehler: Vec<String>,
    pub kosten: f64,
    pub budget_erreicht: bool,
}

/// Sucht für die gewählten (freigegebenen) Klausuren die Stellen auf dem
/// Scan, soweit noch nicht gespeichert.
pub async fn verorten(
    projekt: Projekt,
    client: OpenRouter,
    konfig: PipelineKonfig,
    klausuren: Vec<String>,
) -> Result<VerortErgebnis> {
    let slot = konfig.slots.get(SlotKind::Abschreiben).clone();
    if slot.model.trim().is_empty() {
        return Err(Error::Ungueltig(
            "Slot „Abschreiben“ hat kein Modell (siehe „Modelle“).".into(),
        ));
    }
    let info = konfig.modelle.iter().find(|m| m.id == slot.model).cloned();
    let params = ModellParameter::aus(&slot, info.as_ref());
    let budget = projekt.meta()?.budget_usd;
    let start_kosten = projekt.kosten_gesamt()?;
    let alle = projekt.klausuren()?;
    let p = Arc::new(Mutex::new(projekt));
    let sem = Arc::new(Semaphore::new(konfig.parallel.clamp(1, 8)));
    let erg = Arc::new(Mutex::new(VerortErgebnis::default()));
    let mut set = tokio::task::JoinSet::new();
    for kid in klausuren {
        let Some(k) = alle.iter().find(|k| k.id == kid).cloned() else {
            continue;
        };
        if k.status != KlausurStatus::Freigegeben {
            continue;
        }
        let (offen, seiten) = {
            let pr = p.lock().expect("Sperre");
            let offen = pr.offene_verortungen(&kid)?;
            let mut seiten = Vec::new();
            for s in &k.seiten {
                seiten.push((s.id.clone(), pr.seitenbild(&s.id)?));
            }
            (offen, seiten)
        };
        if offen.is_empty() || seiten.is_empty() {
            continue;
        }
        let (p, sem, erg, client, info, params) = (
            p.clone(),
            sem.clone(),
            erg.clone(),
            client.clone(),
            info.clone(),
            params.clone(),
        );
        let modell = slot.model.clone();
        let zdr = konfig.zdr_only;
        set.spawn(async move {
            let Ok(_permit) = sem.acquire().await else {
                return;
            };
            if let Some(b) = budget {
                let bisher = p.lock().expect("Sperre").kosten_gesamt().unwrap_or(0.0);
                if bisher >= b {
                    erg.lock().expect("Sperre").budget_erreicht = true;
                    return;
                }
            }
            let fehler = |e: String| {
                erg.lock()
                    .expect("Sperre")
                    .fehler
                    .push(format!("{}: {e}", k.bezeichnung))
            };
            let pfade: Vec<_> = seiten.iter().map(|(_, pf)| pf.clone()).collect();
            let bilder = tokio::task::spawn_blocking(move || -> Result<Vec<Vec<u8>>> {
                let roh = pfade
                    .iter()
                    .map(std::fs::read)
                    .collect::<std::io::Result<Vec<_>>>()?;
                crate::scans::fuer_versand(roh)
            })
            .await;
            let bilder = match bilder {
                Ok(Ok(b)) => b,
                Ok(Err(e)) => return fehler(e.to_string()),
                Err(e) => return fehler(e.to_string()),
            };
            let zitate: Vec<String> = offen.iter().map(|(_, z)| z.clone()).collect();
            let b = body(&params, &bilder, &zitate, zdr);
            let t0 = Instant::now();
            let res = aufruf::senden(&client, &b, info.as_ref()).await;
            let pr = p.lock().expect("Sperre");
            let mut a = Aufruf {
                klausur_id: Some(kid.clone()),
                art: "verorten".into(),
                modell,
                dauer_ms: t0.elapsed().as_millis() as u64,
                ..Default::default()
            };
            match res.and_then(|antwort| {
                a.ok = true;
                a.tokens_ein = antwort.nutzung.tokens_ein;
                a.tokens_aus = antwort.nutzung.tokens_aus;
                a.kosten = antwort.nutzung.kosten;
                a.geschaetzt = antwort.nutzung.geschaetzt;
                json_aus_text(&antwort.inhalt)
            }) {
                Ok(v) => {
                    let _ = pr.aufruf_protokollieren(&a);
                    let stellen = antwort_lesen(&v, zitate.len(), seiten.len());
                    let mut gefunden = 0;
                    for ((eid, z), st) in offen.iter().zip(stellen) {
                        let v = match st {
                            Some((bild, r)) => {
                                gefunden += 1;
                                Verortung {
                                    element_id: eid.clone(),
                                    beleg: z.clone(),
                                    seite_id: Some(seiten[bild].0.clone()),
                                    y0: r[0],
                                    x0: r[1],
                                    y1: r[2],
                                    x1: r[3],
                                    ey: r[4],
                                    ex: r[5],
                                }
                            }
                            None => Verortung {
                                element_id: eid.clone(),
                                beleg: z.clone(),
                                seite_id: None,
                                y0: 0.0,
                                x0: 0.0,
                                y1: 0.0,
                                x1: 0.0,
                                ey: -1.0,
                                ex: -1.0,
                            },
                        };
                        let _ = pr.verortung_speichern(&kid, &v);
                    }
                    let mut e = erg.lock().expect("Sperre");
                    e.gesucht += offen.len();
                    e.gefunden += gefunden;
                }
                Err(e) => {
                    if let Error::Abgeschnitten(c) = e {
                        a.kosten = c;
                    }
                    let _ = pr.aufruf_protokollieren(&a);
                    drop(pr);
                    fehler(e.to_string());
                }
            }
        });
    }
    while set.join_next().await.is_some() {}
    let mut e = erg.lock().expect("Sperre").clone();
    e.kosten = p.lock().expect("Sperre").kosten_gesamt()? - start_kosten;
    Ok(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antwort_mit_rahmen() {
        let v = json!({ "stellen": [
            { "nr": 1, "bild": 2, "box": [100, 50, 140, 600], "ende": [130, 300] },
            { "nr": 2, "bild": 0, "box": [0, 0, 0, 0] },
            { "nr": 3, "bild": 9, "box": [1, 1, 50, 50] },
            { "nr": 4, "bild": 1, "box": [10, 10, 10, 400] }
        ]});
        let r = antwort_lesen(&v, 4, 2);
        assert_eq!(r[0], Some((1, [0.1, 0.05, 0.14, 0.6, 0.13, 0.3])));
        assert_eq!(r[1], None, "nicht gefunden");
        assert_eq!(r[2], None, "Bild gibt es nicht");
        assert_eq!(r[3], None, "Rahmen ohne Höhe");
    }

    #[test]
    fn anfrage_nur_bilder_und_zitate() {
        let p = ModellParameter {
            model: "google/gemini".into(),
            temperature: Some(0.0),
            max_tokens: None,
            reasoning: None,
            structured: true,
        };
        let b = body(&p, &[vec![1, 2, 3]], &["Die Preise steigen".into()], false);
        let s = b.to_string();
        assert!(s.contains("1: „Die Preise steigen“"));
        assert!(s.contains("image_url"));
        assert!(s.contains("\"stellen\""));
        assert_eq!(b["provider"]["data_collection"], "deny");
    }

    #[test]
    fn offene_nur_mit_neuem_zitat() {
        let dir = tempfile::tempdir().unwrap();
        let p = crate::export::testdaten::projekt(dir.path());
        p.conn()
            .execute(
                "UPDATE bewertungen SET beleg = '„Wachstum“' WHERE klausur_id = 'k1' AND element_id = '1-1'",
                [],
            )
            .unwrap();
        assert_eq!(
            p.offene_verortungen("k1").unwrap(),
            vec![("1-1".to_string(), "Wachstum".to_string())]
        );
        p.verortung_speichern(
            "k1",
            &Verortung {
                element_id: "1-1".into(),
                beleg: "Wachstum".into(),
                seite_id: None,
                y0: 0.0,
                x0: 0.0,
                y1: 0.0,
                x1: 0.0,
                ey: -1.0,
                ex: -1.0,
            },
        )
        .unwrap();
        assert!(p.offene_verortungen("k1").unwrap().is_empty());
        // Treffer kommen dazu (ohne Doppelte)
        p.conn()
            .execute(
                "UPDATE bewertungen SET treffer = '[\"Wachstum\", \"Stabilität\", \"Stabilität\"]' WHERE klausur_id = 'k1' AND element_id = '1-1'",
                [],
            )
            .unwrap();
        assert_eq!(
            p.offene_verortungen("k1").unwrap(),
            vec![("1-1".to_string(), "Stabilität".to_string())]
        );
        p.conn()
            .execute(
                "UPDATE bewertungen SET treffer = '[]' WHERE klausur_id = 'k1'",
                [],
            )
            .unwrap();
        // Zitat geändert: neu suchen
        p.conn()
            .execute(
                "UPDATE bewertungen SET beleg = 'Stabilität' WHERE klausur_id = 'k1' AND element_id = '1-1'",
                [],
            )
            .unwrap();
        assert_eq!(p.offene_verortungen("k1").unwrap().len(), 1);
    }
}
