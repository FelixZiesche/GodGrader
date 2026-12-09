//! Prüfansicht: BE der Lehrkraft, Bestätigungen, Freigabe und
//! Änderungsprotokoll (KI-Vorschlag gegenüber finaler BE).

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::ewh::{Element, Erwartungshorizont};
use crate::ki::speicher::{AbschriftZeile, BewertungZeile, Schritt};
use crate::projekt::Projekt;
use crate::scans::{KlausurInfo, KlausurStatus};
use crate::{Error, Result};

pub(crate) const SCHEMA_V4: &str = "
CREATE TABLE IF NOT EXISTS protokoll (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    klausur_id TEXT NOT NULL REFERENCES klausuren(id) ON DELETE CASCADE,
    element_id TEXT NOT NULL,
    ki_be REAL,
    vorher REAL,
    nachher REAL,
    bestaetigt INTEGER NOT NULL,
    zeit TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS protokoll_klausur ON protokoll(klausur_id);
";

/// Randbemerkung der Lehrkraft je Element (landet im Korrekturbogen und im
/// Feedback).
pub(crate) const SCHEMA_V6: &str = "
ALTER TABLE bewertungen ADD COLUMN kommentar TEXT NOT NULL DEFAULT '';
";

/// Randbemerkung, die die KI vorgeschlagen hat. So lässt sich erkennen, ob
/// die Lehrkraft die Bemerkung geändert hat (nur dann gilt die Aufgabe als
/// von ihr bearbeitet). Bestehende KI-Bemerkungen ohne sonstige Änderung
/// werden als KI-Vorschlag übernommen.
pub(crate) const SCHEMA_V8: &str = "
ALTER TABLE bewertungen ADD COLUMN ki_kommentar TEXT NOT NULL DEFAULT '';
UPDATE bewertungen SET ki_kommentar = kommentar
 WHERE kommentar != '' AND final_be IS NULL AND bestaetigt = 0 AND ki_be IS NOT NULL;
";

fn db(e: rusqlite::Error) -> Error {
    Error::Ungueltig(format!("Projektdatenbank: {e}"))
}

/// Punkte, Prozent und Note einer Klausur.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Ergebnis {
    /// Finale BE, sonst KI-Vorschlag (für die Live-Anzeige).
    pub summe: f64,
    /// Nur bestätigte BE.
    pub summe_final: f64,
    pub gesamt: f64,
    pub prozent: f64,
    pub punkte: Option<u8>,
    pub note: Option<String>,
    pub elemente: usize,
    pub bestaetigt: usize,
    /// Elemente, deren finale BE vom KI-Vorschlag abweicht.
    pub geaendert: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PruefDaten {
    pub klausur: KlausurInfo,
    pub abschriften: Vec<AbschriftZeile>,
    pub bewertungen: Vec<BewertungZeile>,
    pub schritte: Vec<Schritt>,
    pub ergebnis: Ergebnis,
}

/// Korrekturfortschritt über alle Klausuren (für die Fortschrittsbalken der Prüfansicht).
/// Eine Aufgabe gilt bei einer Klausur als erledigt, wenn alle ihre Elemente bestätigt sind.
/// Ergebnis von „Alle freigeben“.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct AlleFreigabe {
    pub freigegeben: usize,
    pub schon_freigegeben: usize,
    /// Bezeichnungen der Klausuren mit noch unbestätigten Elementen.
    pub offen: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Fortschritt {
    pub klausuren: usize,
    pub freigegeben: usize,
    pub je_aufgabe: Vec<AufgabeFortschritt>,
    /// Erledigte Paare Aufgabe × Klausur.
    pub erledigt: usize,
    /// Alle Paare Aufgabe × Klausur.
    pub gesamt: usize,
    pub elemente_bestaetigt: usize,
    pub elemente_gesamt: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AufgabeFortschritt {
    pub nr: String,
    /// Klausuren, bei denen diese Aufgabe fertig bestätigt ist.
    pub erledigt: usize,
    /// Klausuren, bei denen diese Aufgabe schon angefangen (mind. ein Element bestätigt) ist.
    pub angefangen: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProtokollEintrag {
    pub element_id: String,
    pub ki_be: Option<f64>,
    pub vorher: Option<f64>,
    pub nachher: Option<f64>,
    pub bestaetigt: bool,
    pub zeit: String,
}

fn element<'a>(ewh: &'a Erwartungshorizont, id: &str) -> Option<(&'a str, &'a Element)> {
    ewh.aufgaben.iter().find_map(|a| {
        a.elemente
            .iter()
            .find(|e| e.id == id)
            .map(|e| (a.nr.as_str(), e))
    })
}

pub fn ergebnis_aus(ewh: &Erwartungshorizont, bew: &[BewertungZeile]) -> Ergebnis {
    let gesamt = ewh.gesamt_be();
    let mut e = Ergebnis {
        gesamt,
        ..Default::default()
    };
    for a in &ewh.aufgaben {
        for el in &a.elemente {
            e.elemente += 1;
            let Some(b) = bew.iter().find(|b| b.element_id == el.id) else {
                continue;
            };
            e.summe += b.final_be.or(b.ki_be).unwrap_or(0.0);
            if b.bestaetigt {
                let f = b.final_be.unwrap_or(0.0);
                e.bestaetigt += 1;
                e.summe_final += f;
                if b.ki_be.map(|k| (k - f).abs() > 1e-9).unwrap_or(true) {
                    e.geaendert += 1;
                }
            }
        }
    }
    e.prozent = if gesamt > 0.0 {
        e.summe / gesamt * 100.0
    } else {
        0.0
    };
    if let Some(s) = ewh.notenschluessel_oder_berechnet().bewerte(e.summe) {
        e.punkte = s.punkte;
        e.note = Some(s.note.clone());
    }
    e
}

fn jetzt() -> String {
    chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

impl Projekt {
    pub fn klausur(&self, id: &str) -> Result<KlausurInfo> {
        self.klausuren()?
            .into_iter()
            .find(|k| k.id == id)
            .ok_or_else(|| Error::Ungueltig("Klausur nicht gefunden.".into()))
    }

    pub fn pruefdaten(&self, kid: &str, ewh: &Erwartungshorizont) -> Result<PruefDaten> {
        let bewertungen = self.bewertungen(kid)?;
        Ok(PruefDaten {
            klausur: self.klausur(kid)?,
            abschriften: self.abschriften(kid)?,
            ergebnis: ergebnis_aus(ewh, &bewertungen),
            bewertungen,
            schritte: self.schritte(kid)?,
        })
    }

    pub fn ergebnis(&self, kid: &str, ewh: &Erwartungshorizont) -> Result<Ergebnis> {
        Ok(ergebnis_aus(ewh, &self.bewertungen(kid)?))
    }

    fn nicht_freigegeben(&self, kid: &str) -> Result<KlausurStatus> {
        let s = self.klausur_status(kid)?;
        if s == KlausurStatus::Freigegeben {
            return Err(Error::Ungueltig(
                "Diese Klausur ist freigegeben. Bitte zuerst die Freigabe zurücknehmen.".into(),
            ));
        }
        Ok(s)
    }

    /// BE eines Elements setzen und optional bestätigen. Jede Änderung wird
    /// protokolliert. Die Klausur geht dabei in den Status „in Prüfung“.
    pub fn be_setzen(
        &self,
        kid: &str,
        ewh: &Erwartungshorizont,
        element_id: &str,
        be: f64,
        bestaetigt: bool,
    ) -> Result<()> {
        let status = self.nicht_freigegeben(kid)?;
        let (nr, el) = element(ewh, element_id).ok_or_else(|| {
            Error::Ungueltig(format!(
                "Element {element_id} gibt es im Erwartungshorizont nicht."
            ))
        })?;
        let halbe = self.meta()?.halbe_be;
        if !be.is_finite() || be < 0.0 || be > el.max_be + 1e-9 {
            return Err(Error::Ungueltig(format!(
                "BE müssen zwischen 0 und {} liegen.",
                crate::ewh::be_text(el.max_be)
            )));
        }
        let schritt = if halbe { 2.0 } else { 1.0 };
        if ((be * schritt) - (be * schritt).round()).abs() > 1e-9 {
            return Err(Error::Ungueltig(if halbe {
                "Nur ganze oder halbe BE.".into()
            } else {
                "Nur ganze BE (halbe BE sind in diesem Projekt aus).".into()
            }));
        }
        let vorher: Option<(Option<f64>, Option<f64>, bool)> = self
            .conn()
            .query_row(
                "SELECT ki_be, final_be, bestaetigt FROM bewertungen WHERE klausur_id = ?1 AND element_id = ?2",
                params![kid, element_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(db)?;
        let tx = self.conn().unchecked_transaction().map_err(db)?;
        if vorher.is_some() {
            tx.execute(
                "UPDATE bewertungen SET final_be = ?3, bestaetigt = ?4 WHERE klausur_id = ?1 AND element_id = ?2",
                params![kid, element_id, be, bestaetigt],
            )
            .map_err(db)?;
        } else {
            // Ohne KI-Bewertung (z. B. nach einem Fehler) bewertet die Lehrkraft selbst
            let reihenfolge = ewh
                .aufgaben
                .iter()
                .find(|a| a.nr == nr)
                .and_then(|a| a.elemente.iter().position(|e| e.id == element_id))
                .unwrap_or(0) as i64;
            tx.execute(
                "INSERT INTO bewertungen (klausur_id, element_id, aufgabe, max_be, final_be, bestaetigt, reihenfolge)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![kid, element_id, nr, el.max_be, be, bestaetigt, reihenfolge],
            )
            .map_err(db)?;
        }
        let (ki, alt, alt_b) = vorher.unwrap_or((None, None, false));
        if alt != Some(be) || alt_b != bestaetigt {
            tx.execute(
                "INSERT INTO protokoll (klausur_id, element_id, ki_be, vorher, nachher, bestaetigt, zeit) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![kid, element_id, ki, alt, be, bestaetigt, jetzt()],
            )
            .map_err(db)?;
        }
        if matches!(status, KlausurStatus::Offen | KlausurStatus::Vorkorrigiert) {
            tx.execute(
                "UPDATE klausuren SET status = 'in_pruefung' WHERE id = ?1",
                [kid],
            )
            .map_err(db)?;
        }
        tx.commit().map_err(db)?;
        Ok(())
    }

    /// Randbemerkung der Lehrkraft zu einem Element setzen (leer löscht sie).
    pub fn kommentar_setzen(
        &self,
        kid: &str,
        ewh: &Erwartungshorizont,
        element_id: &str,
        text: &str,
    ) -> Result<()> {
        self.nicht_freigegeben(kid)?;
        let (nr, el) = element(ewh, element_id).ok_or_else(|| {
            Error::Ungueltig(format!(
                "Element {element_id} gibt es im Erwartungshorizont nicht."
            ))
        })?;
        let text = text.trim();
        let n = self
            .conn()
            .execute(
                "UPDATE bewertungen SET kommentar = ?3 WHERE klausur_id = ?1 AND element_id = ?2",
                params![kid, element_id, text],
            )
            .map_err(db)?;
        if n == 0 && !text.is_empty() {
            let reihenfolge = ewh
                .aufgaben
                .iter()
                .find(|a| a.nr == nr)
                .and_then(|a| a.elemente.iter().position(|e| e.id == element_id))
                .unwrap_or(0) as i64;
            self.conn()
                .execute(
                    "INSERT INTO bewertungen (klausur_id, element_id, aufgabe, max_be, kommentar, reihenfolge)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![kid, element_id, nr, el.max_be, text, reihenfolge],
                )
                .map_err(db)?;
        }
        Ok(())
    }

    /// Bestätigung eines Elements zurücknehmen (BE bleiben stehen).
    pub fn bestaetigung_aufheben(&self, kid: &str, element_id: &str) -> Result<()> {
        self.nicht_freigegeben(kid)?;
        self.conn()
            .execute(
                "UPDATE bewertungen SET bestaetigt = 0 WHERE klausur_id = ?1 AND element_id = ?2",
                params![kid, element_id],
            )
            .map_err(db)?;
        Ok(())
    }

    /// Fehlende Bestätigungen (Element-IDs).
    pub fn unbestaetigt(&self, kid: &str, ewh: &Erwartungshorizont) -> Result<Vec<String>> {
        let bew = self.bewertungen(kid)?;
        Ok(ewh
            .aufgaben
            .iter()
            .flat_map(|a| a.elemente.iter())
            .filter(|el| {
                !bew.iter()
                    .any(|b| b.element_id == el.id && b.bestaetigt && b.final_be.is_some())
            })
            .map(|el| el.id.clone())
            .collect())
    }

    /// Fortschritt je Aufgabe und gesamt über alle Klausuren.
    pub fn fortschritt(&self, ewh: &Erwartungshorizont) -> Result<Fortschritt> {
        let mut f = Fortschritt {
            je_aufgabe: ewh
                .aufgaben
                .iter()
                .map(|a| AufgabeFortschritt {
                    nr: a.nr.clone(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        for k in self.klausuren()? {
            f.klausuren += 1;
            if k.status == KlausurStatus::Freigegeben {
                f.freigegeben += 1;
            }
            let bew = self.bewertungen(&k.id)?;
            let ok = |id: &str| {
                bew.iter()
                    .any(|b| b.element_id == id && b.bestaetigt && b.final_be.is_some())
            };
            for (a, z) in ewh.aufgaben.iter().zip(f.je_aufgabe.iter_mut()) {
                let n = a.elemente.iter().filter(|e| ok(&e.id)).count();
                f.elemente_bestaetigt += n;
                f.elemente_gesamt += a.elemente.len();
                f.gesamt += 1;
                if n == a.elemente.len() {
                    z.erledigt += 1;
                    f.erledigt += 1;
                } else if n > 0 {
                    z.angefangen += 1;
                }
            }
        }
        Ok(f)
    }

    /// Freigabe: nur, wenn jedes Element bestätigt ist.
    pub fn freigeben(&self, kid: &str, ewh: &Erwartungshorizont) -> Result<()> {
        self.nicht_freigegeben(kid)?;
        let offen = self.unbestaetigt(kid, ewh)?;
        if !offen.is_empty() {
            return Err(Error::Ungueltig(format!(
                "Noch nicht bestätigt: {}.",
                offen.join(", ")
            )));
        }
        self.klausur_status_setzen(kid, KlausurStatus::Freigegeben)
    }

    /// „Alle freigeben“: gibt jede vollständig bestätigte Klausur frei.
    /// Klausuren mit offenen Elementen bleiben, wie sie sind.
    pub fn alle_freigeben(&self, ewh: &Erwartungshorizont) -> Result<AlleFreigabe> {
        let mut r = AlleFreigabe::default();
        for k in self.klausuren()? {
            if k.status == KlausurStatus::Freigegeben {
                r.schon_freigegeben += 1;
            } else if self.unbestaetigt(&k.id, ewh)?.is_empty() {
                self.klausur_status_setzen(&k.id, KlausurStatus::Freigegeben)?;
                r.freigegeben += 1;
            } else {
                r.offen.push(k.bezeichnung);
            }
        }
        Ok(r)
    }

    pub fn freigabe_zuruecknehmen(&self, kid: &str) -> Result<()> {
        if self.klausur_status(kid)? == KlausurStatus::Freigegeben {
            self.klausur_status_setzen(kid, KlausurStatus::InPruefung)?;
        }
        Ok(())
    }

    pub fn protokoll(&self, kid: &str) -> Result<Vec<ProtokollEintrag>> {
        let mut st = self
            .conn()
            .prepare(
                "SELECT element_id, ki_be, vorher, nachher, bestaetigt, zeit FROM protokoll WHERE klausur_id = ?1 ORDER BY id",
            )
            .map_err(db)?;
        let v = st
            .query_map([kid], |r| {
                Ok(ProtokollEintrag {
                    element_id: r.get(0)?,
                    ki_be: r.get(1)?,
                    vorher: r.get(2)?,
                    nachher: r.get(3)?,
                    bestaetigt: r.get(4)?,
                    zeit: r.get(5)?,
                })
            })
            .map_err(db)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db)?;
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ewh::{Aufgabe, ElementArt, Kopf, Stufe};
    use crate::ki::schema::{BewertErgebnis, ElementBewertung, Sicherheit};
    use crate::paths::AppPaths;
    use crate::projekt::ProjektMeta;

    fn ewh() -> Erwartungshorizont {
        Erwartungshorizont {
            kopf: Kopf::default(),
            stufe: Stufe::Oberstufe,
            aufgaben: vec![Aufgabe {
                nr: "1".into(),
                text: String::new(),
                max_be: 4.0,
                loesung: String::new(),
                elemente: (1..=2)
                    .map(|i| Element {
                        id: format!("1-{i}"),
                        titel: String::new(),
                        text: String::new(),
                        max_be: 2.0,
                        art: ElementArt::Element,
                        afb: None,
                    })
                    .collect(),
                afb: vec![],
                hat_raster: false,
            }],
            ..Default::default()
        }
    }

    /// Projekt mit einer Klausur ohne Seiten (direkt in die Datenbank).
    fn projekt(dir: &std::path::Path) -> (Projekt, String) {
        let paths = AppPaths::new(dir);
        paths.ensure().unwrap();
        let p = Projekt::create(
            &paths,
            ProjektMeta {
                titel: "T".into(),
                halbe_be: false,
                ..Default::default()
            },
        )
        .unwrap();
        p.conn()
            .execute(
                "INSERT INTO klausuren (id, bezeichnung) VALUES ('k1', 'Edler Kranich')",
                [],
            )
            .unwrap();
        (p, "k1".into())
    }

    fn ki_bewertung(p: &Projekt, kid: &str, be: [f64; 2]) {
        let b = BewertErgebnis {
            aufgabe: "1".into(),
            elemente: (0..2)
                .map(|i| ElementBewertung {
                    element_id: format!("1-{}", i + 1),
                    max_be: 2.0,
                    vorschlag_be: be[i],
                    begruendung: "KI".into(),
                    beleg: String::new(),
                    treffer: vec![],
                    sicherheit: Sicherheit::Hoch,
                    haengt_an_unsicherer_stelle: false,
                    // KI-Randbemerkungen zählen nicht als „von der Lehrkraft bearbeitet“
                    randbemerkung: format!("KI-Randbemerkung {}", i + 1),
                })
                .collect(),
            summe_vorschlag: be.iter().sum(),
            hinweis_fuer_lehrkraft: String::new(),
        };
        p.bewertung_speichern(kid, &b, false).unwrap();
    }

    #[test]
    fn fortschritt_je_aufgabe_und_gesamt() {
        let dir = tempfile::tempdir().unwrap();
        let (p, k1) = projekt(dir.path());
        p.conn()
            .execute(
                "INSERT INTO klausuren (id, bezeichnung) VALUES ('k2', 'Stiller Fuchs')",
                [],
            )
            .unwrap();
        let mut e = ewh();
        let mut a2 = e.aufgaben[0].clone();
        a2.nr = "2".into();
        a2.elemente.truncate(1);
        a2.elemente[0].id = "2-1".into();
        e.aufgaben.push(a2);
        ki_bewertung(&p, &k1, [1.0, 2.0]);
        ki_bewertung(&p, "k2", [0.0, 1.0]);

        let f = p.fortschritt(&e).unwrap();
        assert_eq!((f.klausuren, f.erledigt, f.gesamt), (2, 0, 4));
        assert_eq!((f.elemente_bestaetigt, f.elemente_gesamt), (0, 6));

        // k1: Aufgabe 1 ganz, k2: Aufgabe 1 halb, Aufgabe 2 ganz
        p.be_setzen(&k1, &e, "1-1", 1.0, true).unwrap();
        p.be_setzen(&k1, &e, "1-2", 2.0, true).unwrap();
        p.be_setzen("k2", &e, "1-1", 0.0, true).unwrap();
        p.be_setzen("k2", &e, "2-1", 1.0, true).unwrap();
        // nur geändert, nicht bestätigt: zählt nicht
        p.be_setzen(&k1, &e, "2-1", 1.0, false).unwrap();

        let f = p.fortschritt(&e).unwrap();
        assert_eq!((f.erledigt, f.gesamt), (2, 4));
        assert_eq!(f.elemente_bestaetigt, 4);
        assert_eq!(
            (f.je_aufgabe[0].erledigt, f.je_aufgabe[0].angefangen),
            (1, 1)
        );
        assert_eq!(
            (f.je_aufgabe[1].erledigt, f.je_aufgabe[1].angefangen),
            (1, 0)
        );
    }

    #[test]
    fn kommentar_auch_ohne_ki_bewertung() {
        let dir = tempfile::tempdir().unwrap();
        let (p, k) = projekt(dir.path());
        let e = ewh();
        p.kommentar_setzen(&k, &e, "1-2", "  Quelle fehlt  ")
            .unwrap();
        let b = p.bewertungen(&k).unwrap();
        assert_eq!(b[0].kommentar, "Quelle fehlt");
        assert_eq!(b[0].ki_be, None);
        // KI-Bewertung danach überschreibt die Bemerkung nicht
        ki_bewertung(&p, &k, [1.0, 1.0]);
        let b = p.bewertungen(&k).unwrap();
        let z = b.iter().find(|b| b.element_id == "1-2").unwrap();
        assert_eq!((z.kommentar.as_str(), z.ki_be), ("Quelle fehlt", Some(1.0)));
        p.kommentar_setzen(&k, &e, "1-2", "").unwrap();
        assert!(p
            .bewertungen(&k)
            .unwrap()
            .iter()
            .filter(|b| b.element_id == "1-2")
            .all(|b| b.kommentar.is_empty()));
    }

    #[test]
    fn randbemerkung_der_ki_nur_wenn_leer() {
        let dir = tempfile::tempdir().unwrap();
        let (p, k) = projekt(dir.path());
        let e = ewh();
        p.kommentar_setzen(&k, &e, "1-1", "eigene Bemerkung")
            .unwrap();
        let mut b = BewertErgebnis {
            aufgabe: "1".into(),
            elemente: (1..=2)
                .map(|i| ElementBewertung {
                    element_id: format!("1-{i}"),
                    max_be: 2.0,
                    vorschlag_be: 1.0,
                    begruendung: String::new(),
                    beleg: String::new(),
                    treffer: vec![],
                    sicherheit: Sicherheit::Hoch,
                    haengt_an_unsicherer_stelle: false,
                    randbemerkung: format!("KI-Vorschlag {i}"),
                })
                .collect(),
            summe_vorschlag: 2.0,
            hinweis_fuer_lehrkraft: String::new(),
        };
        p.bewertung_speichern(&k, &b, false).unwrap();
        let z = p.bewertungen(&k).unwrap();
        assert_eq!(z[0].kommentar, "eigene Bemerkung");
        assert_eq!(z[1].kommentar, "KI-Vorschlag 2");
        // Zweitmeinung fasst Bemerkungen nicht an
        b.elemente[1].randbemerkung = "Zweit".into();
        p.bewertung_speichern(&k, &b, true).unwrap();
        assert_eq!(p.bewertungen(&k).unwrap()[1].kommentar, "KI-Vorschlag 2");
    }

    #[test]
    fn massstab_aus_bestaetigten_klausuren() {
        let dir = tempfile::tempdir().unwrap();
        let (p, k1) = projekt(dir.path());
        let e = ewh();
        for (id, r) in [("k2", 1), ("k3", 2)] {
            p.conn()
                .execute(
                    "INSERT INTO klausuren (id, bezeichnung, reihenfolge) VALUES (?1, 'x', ?2)",
                    params![id, r],
                )
                .unwrap();
        }
        for k in ["k1", "k2", "k3"] {
            p.conn()
                .execute(
                    "INSERT INTO abschriften (klausur_id, aufgabe, text, ki_text) VALUES (?1, '1', ?2, ?2)",
                    params![k, format!("Antwort {k}")],
                )
                .unwrap();
            ki_bewertung(&p, k, [2.0, 1.0]);
        }
        // Noch kein Maßstab
        assert!(p
            .massstab_beispiele("1", &["1-1".into(), "1-2".into()], "k3", 3)
            .unwrap()
            .is_empty());
        assert_eq!(
            p.massstab_kandidaten().unwrap(),
            (vec!["k1".into(), "k2".into(), "k3".into()], 0)
        );
        // k1 vollständig bestätigt, mit Korrektur der Lehrkraft
        p.be_setzen(&k1, &e, "1-1", 1.0, true).unwrap();
        p.be_setzen(&k1, &e, "1-2", 1.0, true).unwrap();
        p.kommentar_setzen(&k1, &e, "1-1", "Beleg fehlt").unwrap();
        // k2 nur teilweise bestätigt: kein Beispiel, aber auch kein Kandidat mehr
        p.be_setzen("k2", &e, "1-1", 2.0, true).unwrap();
        let ids = vec!["1-1".to_string(), "1-2".to_string()];
        let b = p.massstab_beispiele("1", &ids, "k3", 3).unwrap();
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].abschrift, "Antwort k1");
        assert_eq!(
            b[0].elemente[0],
            ("1-1".into(), 1.0, Some(2.0), "Beleg fehlt".into())
        );
        assert_eq!(b[0].korrekturen(), 1);
        // eigene Klausur nie als Beispiel
        assert!(p.massstab_beispiele("1", &ids, "k1", 3).unwrap().is_empty());
        assert_eq!(p.massstab_kandidaten().unwrap(), (vec!["k3".into()], 2));
        // Neu bewerten nach geänderter Strenge: nur unangefasste Aufgaben
        assert_eq!(
            p.neu_bewerten_kandidaten(&["1".into()]).unwrap(),
            (vec![("k3".into(), "1".into())], 2)
        );
        assert_eq!(
            p.neu_bewerten_kandidaten(&["2".into()]).unwrap(),
            (vec![], 0)
        );
    }

    #[test]
    fn alle_freigeben_nur_vollstaendig_bestaetigte() {
        let dir = tempfile::tempdir().unwrap();
        let p = crate::export::testdaten::projekt(dir.path());
        let e = crate::export::testdaten::ewh();
        // k1, k2 sind schon freigegeben; k3 hat offene Elemente
        p.conn()
            .execute(
                "INSERT INTO klausuren (id, bezeichnung) VALUES ('k4', 'Fertiger Fuchs')",
                [],
            )
            .unwrap();
        for eid in ["1-1", "1-2", "2-1", "2-2"] {
            p.be_setzen("k4", &e, eid, 1.0, true).unwrap();
        }
        let r = p.alle_freigeben(&e).unwrap();
        assert_eq!(r.freigegeben, 1);
        assert_eq!(r.schon_freigegeben, 2);
        assert_eq!(r.offen, vec!["Stiller Uhu".to_string()]);
        assert_eq!(p.klausur_status("k4").unwrap(), KlausurStatus::Freigegeben);
        assert_ne!(p.klausur_status("k3").unwrap(), KlausurStatus::Freigegeben);
    }

    #[test]
    fn ki_randbemerkung_zaehlt_nicht_als_bearbeitet() {
        let dir = tempfile::tempdir().unwrap();
        let (p, k1) = projekt(dir.path());
        let e = ewh();
        p.conn()
            .execute(
                "INSERT INTO klausuren (id, bezeichnung, reihenfolge) VALUES ('k2', 'x', 1)",
                [],
            )
            .unwrap();
        for k in ["k1", "k2"] {
            ki_bewertung(&p, k, [2.0, 1.0]);
        }
        // Nur KI-Randbemerkungen: beide Klausuren sind neu bewertbar
        assert_eq!(p.neu_bewerten_kandidaten(&["1".into()]).unwrap().0.len(), 2);
        // Lehrkraft ändert die KI-Bemerkung in k1: k1 gilt als bearbeitet
        p.kommentar_setzen(&k1, &e, "1-1", "eigene Bemerkung")
            .unwrap();
        assert_eq!(
            p.neu_bewerten_kandidaten(&["1".into()]).unwrap(),
            (vec![("k2".into(), "1".into())], 1)
        );
        // Neue KI-Bewertung ersetzt unveränderte KI-Bemerkungen, eigene bleiben
        let mut b = BewertErgebnis {
            aufgabe: "1".into(),
            elemente: (1..=2)
                .map(|i| ElementBewertung {
                    element_id: format!("1-{i}"),
                    max_be: 2.0,
                    vorschlag_be: 2.0,
                    begruendung: String::new(),
                    beleg: String::new(),
                    treffer: vec![],
                    sicherheit: Sicherheit::Hoch,
                    haengt_an_unsicherer_stelle: false,
                    randbemerkung: format!("neu {i}"),
                })
                .collect(),
            summe_vorschlag: 4.0,
            hinweis_fuer_lehrkraft: String::new(),
        };
        p.bewertung_speichern("k2", &b, false).unwrap();
        let z = p.bewertungen("k2").unwrap();
        assert_eq!(
            (z[0].kommentar.as_str(), z[1].kommentar.as_str()),
            ("neu 1", "neu 2")
        );
        b.elemente[0].randbemerkung = "noch neuer".into();
        p.bewertung_speichern(&k1, &b, false).unwrap();
        assert_eq!(p.bewertungen(&k1).unwrap()[0].kommentar, "eigene Bemerkung");
    }

    #[test]
    fn migration_v8_uebernimmt_ki_bemerkungen() {
        let dir = tempfile::tempdir().unwrap();
        let (p, k) = projekt(dir.path());
        let e = ewh();
        ki_bewertung(&p, &k, [2.0, 1.0]);
        p.be_setzen(&k, &e, "1-2", 2.0, true).unwrap();
        // Stand vor v8: keine KI-Bemerkung gespeichert
        p.conn()
            .execute("UPDATE bewertungen SET ki_kommentar = ''", [])
            .unwrap();
        let (_, update) = SCHEMA_V8.split_once(';').unwrap();
        p.conn().execute_batch(update).unwrap();
        let z = p.bewertungen(&k).unwrap();
        let ki: Vec<String> = z
            .iter()
            .map(|b| {
                p.conn()
                    .query_row(
                        "SELECT ki_kommentar FROM bewertungen WHERE klausur_id = ?1 AND element_id = ?2",
                        params![k, b.element_id],
                        |r| r.get(0),
                    )
                    .unwrap()
            })
            .collect();
        // 1-1 unberührt: KI-Bemerkung; 1-2 bestätigt: bleibt als bearbeitet
        assert_eq!(ki, vec!["KI-Randbemerkung 1".to_string(), String::new()]);
    }

    #[test]
    fn bestaetigen_freigeben_protokoll() {
        let dir = tempfile::tempdir().unwrap();
        let (p, k) = projekt(dir.path());
        let e = ewh();
        let b = BewertErgebnis {
            aufgabe: "1".into(),
            elemente: vec![
                ElementBewertung {
                    element_id: "1-1".into(),
                    max_be: 2.0,
                    vorschlag_be: 2.0,
                    begruendung: String::new(),
                    beleg: String::new(),
                    treffer: vec![],
                    sicherheit: Sicherheit::Hoch,
                    haengt_an_unsicherer_stelle: false,
                    randbemerkung: String::new(),
                },
                ElementBewertung {
                    element_id: "1-2".into(),
                    max_be: 2.0,
                    vorschlag_be: 1.0,
                    begruendung: String::new(),
                    beleg: String::new(),
                    treffer: vec![],
                    sicherheit: Sicherheit::Niedrig,
                    haengt_an_unsicherer_stelle: true,
                    randbemerkung: String::new(),
                },
            ],
            summe_vorschlag: 3.0,
            hinweis_fuer_lehrkraft: String::new(),
        };
        p.bewertung_speichern(&k, &b, false).unwrap();
        p.klausur_status_setzen(&k, KlausurStatus::Vorkorrigiert)
            .unwrap();
        let r = p.ergebnis(&k, &e).unwrap();
        assert_eq!((r.summe, r.bestaetigt), (3.0, 0));

        assert!(p.freigeben(&k, &e).is_err());
        p.be_setzen(&k, &e, "1-1", 2.0, true).unwrap();
        assert_eq!(p.klausur_status(&k).unwrap(), KlausurStatus::InPruefung);
        assert!(
            p.be_setzen(&k, &e, "1-2", 3.0, true).is_err(),
            "über Maximum"
        );
        assert!(
            p.be_setzen(&k, &e, "1-2", 0.5, true).is_err(),
            "halbe BE aus"
        );
        p.be_setzen(&k, &e, "1-2", 0.0, true).unwrap();
        let r = p.ergebnis(&k, &e).unwrap();
        assert_eq!(
            (r.summe, r.summe_final, r.bestaetigt, r.geaendert),
            (2.0, 2.0, 2, 1)
        );
        assert_eq!(r.prozent, 50.0);
        // Bei 4 BE fallen 55 %, 60 % und 50 % auf dieselbe Schwelle (2 BE): höchste Stufe gilt
        assert_eq!(r.punkte, Some(8));

        p.freigeben(&k, &e).unwrap();
        assert_eq!(p.klausur_status(&k).unwrap(), KlausurStatus::Freigegeben);
        assert!(
            p.be_setzen(&k, &e, "1-2", 1.0, true).is_err(),
            "freigegeben ist gesperrt"
        );
        p.freigabe_zuruecknehmen(&k).unwrap();
        assert_eq!(p.klausur_status(&k).unwrap(), KlausurStatus::InPruefung);

        let log = p.protokoll(&k).unwrap();
        assert_eq!(log.len(), 2);
        assert_eq!(log[1].ki_be, Some(1.0));
        assert_eq!(log[1].nachher, Some(0.0));
    }

    #[test]
    fn ohne_ki_bewertung_selbst_bewerten() {
        let dir = tempfile::tempdir().unwrap();
        let (p, k) = projekt(dir.path());
        let e = ewh();
        p.be_setzen(&k, &e, "1-1", 1.0, true).unwrap();
        p.be_setzen(&k, &e, "1-2", 2.0, true).unwrap();
        assert!(p.be_setzen(&k, &e, "9-9", 1.0, true).is_err());
        let r = p.ergebnis(&k, &e).unwrap();
        assert_eq!(r.summe_final, 3.0);
        assert_eq!(r.geaendert, 2);
        p.freigeben(&k, &e).unwrap();
    }
}
