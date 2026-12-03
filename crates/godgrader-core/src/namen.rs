//! Automatische Namenserkennung und Pseudonymisierung.
//!
//! - Die **Klassenliste** (Vor- und Nachnamen) liegt nur lokal im Projekt.
//!   Jeder Schüler bekommt ein Pseudonym (aus der Pseudonymliste oder
//!   automatisch, z. B. „Edler Kranich“).
//! - Aus jeder Seite werden die Namensfelder (die Schwärzungsbereiche)
//!   ausgeschnitten. Das Lesemodell bekommt **nur diese Ausschnitte**, ohne
//!   Klassenliste und ohne Klausurinhalt, und gibt wieder, was dort steht.
//! - Der Abgleich mit der Klassenliste passiert lokal und verzeiht
//!   Schreibfehler und Kürzel („MB“, „M. Butzert“, „Maria B.“). Die Treffer
//!   aller Seiten werden zusammengezählt.
//! - Ist die Zuordnung sicher, wird die Bezeichnung der Klausur auf das
//!   Pseudonym gesetzt. Exporte können den Klarnamen wieder einsetzen.

use std::collections::HashMap;
use std::path::Path;

use image::GrayImage;
use pdfium_render::prelude::*;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::projekt::Projekt;
use crate::scans::{Bereich, KlausurInfo};
use crate::{Error, Result};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Schueler {
    pub id: String,
    pub vorname: String,
    pub nachname: String,
    pub pseudonym: String,
}

impl Schueler {
    pub fn klarname(&self) -> String {
        format!("{} {}", self.vorname.trim(), self.nachname.trim())
            .trim()
            .to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct NamenOptionen {
    /// Namensfelder vom Lesemodell entziffern lassen (sonst nur Zuordnung per Hand).
    pub ki_lesen: bool,
}

impl Default for NamenOptionen {
    fn default() -> Self {
        NamenOptionen { ki_lesen: true }
    }
}

pub(crate) const SCHEMA_V7: &str = "
CREATE TABLE IF NOT EXISTS namen (
    klausur_id TEXT PRIMARY KEY REFERENCES klausuren(id) ON DELETE CASCADE,
    schueler_id TEXT,
    status TEXT NOT NULL DEFAULT 'unbekannt',
    ergebnis TEXT NOT NULL DEFAULT '{}'
);
";

fn db(e: rusqlite::Error) -> Error {
    Error::Ungueltig(format!("Projektdatenbank: {e}"))
}

// ------------------------------------------------------------------
// Klassenliste lesen
// ------------------------------------------------------------------

fn ist_kopf(c: &str, woerter: &[&str]) -> bool {
    let c = norm(c);
    woerter.iter().any(|w| c == *w)
}

const KOPF_VORNAME: &[&str] = &["vorname", "vornamen", "rufname", "firstname"];
const KOPF_NACHNAME: &[&str] = &["nachname", "familienname", "zuname", "lastname", "surname"];
const KOPF_NAME: &[&str] = &["name", "schueler", "schuelername", "schuelerin", "namen"];

/// „Butzert, Maria“ oder „Maria Butzert“ → (Vorname, Nachname).
fn ganzer_name(s: &str) -> (String, String) {
    let s = s.trim();
    if let Some((n, v)) = s.split_once(',') {
        return (v.trim().to_string(), n.trim().to_string());
    }
    match s.rsplit_once(char::is_whitespace) {
        Some((v, n)) => (v.trim().to_string(), n.trim().to_string()),
        None => (String::new(), s.to_string()),
    }
}

fn nur_zahl(s: &str) -> bool {
    let s = s.trim();
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// Zeilen einer Tabelle → (Vorname, Nachname).
///
/// Mit Kopfzeile: Spalten „Vorname“/„Nachname“ (oder „Name“ als Nachname),
/// sonst eine Spalte „Name“ mit ganzem Namen. Ohne Kopfzeile: zwei Spalten
/// gelten als „Nachname; Vorname“ (so exportieren die meisten
/// Schulverwaltungen), eine Spalte als ganzer Name. Spalten nur mit Nummern
/// werden übersprungen.
pub fn klassenliste_aus_zeilen(rows: &[Vec<String>]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut push = |v: String, n: String| {
        let (v, n) = (v.trim().to_string(), n.trim().to_string());
        if (v.is_empty() && n.is_empty()) || nur_zahl(&n) {
            return;
        }
        if !out.iter().any(|(a, b)| a == &v && b == &n) {
            out.push((v, n));
        }
    };
    let Some(kopf) = rows.first() else {
        return vec![];
    };
    let pos = |w: &[&str]| kopf.iter().position(|c| ist_kopf(c, w));
    let (iv, inn, iname) = (pos(KOPF_VORNAME), pos(KOPF_NACHNAME), pos(KOPF_NAME));
    let get = |r: &Vec<String>, i: usize| r.get(i).cloned().unwrap_or_default();
    if iv.is_some() || inn.is_some() || iname.is_some() {
        for r in rows.iter().skip(1) {
            match (iv, inn.or(iname)) {
                (Some(v), Some(n)) => push(get(r, v), get(r, n)),
                (None, Some(n)) => {
                    let (v, nn) = ganzer_name(&get(r, n));
                    push(v, nn)
                }
                (Some(v), None) => push(get(r, v), String::new()),
                (None, None) => {}
            }
        }
        return out;
    }
    // Ohne Kopfzeile: Spalten mit Text bestimmen
    let breite = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let text_spalten: Vec<usize> = (0..breite)
        .filter(|&i| {
            rows.iter().any(|r| {
                r.get(i)
                    .map(|c| !c.trim().is_empty() && !nur_zahl(c))
                    .unwrap_or(false)
            })
        })
        .collect();
    for r in rows {
        match text_spalten.as_slice() {
            [] => {}
            [a] => {
                let (v, n) = ganzer_name(&get(r, *a));
                push(v, n)
            }
            [a, b, ..] => push(get(r, *b), get(r, *a)),
        }
    }
    out
}

pub fn klassenliste_lesen(path: &Path) -> Result<Vec<(String, String)>> {
    let rows = crate::pseudonyme::tabelle_lesen(path)?;
    let l = klassenliste_aus_zeilen(&rows);
    if l.is_empty() {
        return Err(Error::Ungueltig(
            "In der Datei wurden keine Namen gefunden. Erwartet werden Spalten „Vorname“ und „Nachname“ oder eine Spalte „Name“.".into(),
        ));
    }
    Ok(l)
}

// ------------------------------------------------------------------
// Pseudonyme
// ------------------------------------------------------------------

const ADJEKTIVE: &[&str] = &[
    "Edler",
    "Stiller",
    "Kluger",
    "Wacher",
    "Flinker",
    "Mutiger",
    "Ruhiger",
    "Heller",
    "Tapferer",
    "Weiser",
    "Munterer",
    "Schneller",
    "Sanfter",
    "Kühner",
    "Freier",
    "Froher",
    "Treuer",
    "Wilder",
    "Stolzer",
    "Listiger",
    "Fleißiger",
    "Wendiger",
    "Gelassener",
    "Neugieriger",
];
const TIERE: &[&str] = &[
    "Kranich",
    "Fuchs",
    "Dachs",
    "Uhu",
    "Luchs",
    "Biber",
    "Falke",
    "Igel",
    "Rabe",
    "Wolf",
    "Hirsch",
    "Adler",
    "Specht",
    "Otter",
    "Bär",
    "Marder",
    "Kauz",
    "Reiher",
    "Habicht",
    "Hase",
    "Iltis",
    "Elch",
    "Storch",
    "Pinguin",
    "Delfin",
    "Seehund",
    "Panda",
    "Tiger",
    "Leopard",
    "Steinbock",
];

/// Vergibt Pseudonyme an alle ohne: zuerst freie Einträge der
/// Pseudonymliste, sonst zufällige Paare wie „Edler Kranich“.
pub fn pseudonyme_vergeben(schueler: &mut [Schueler], liste: &[String], belegt: &[String]) {
    let key = |s: &str| s.trim().to_lowercase();
    let mut vergeben: Vec<String> = belegt.iter().map(|s| key(s)).collect();
    vergeben.extend(
        schueler
            .iter()
            .filter(|s| !s.pseudonym.trim().is_empty())
            .map(|s| key(&s.pseudonym)),
    );
    let mut aus_liste = liste.iter().filter(|p| !p.trim().is_empty());
    let mut alle: Vec<String> = ADJEKTIVE
        .iter()
        .flat_map(|a| TIERE.iter().map(move |t| format!("{a} {t}")))
        .collect();
    // Zufällige Reihenfolge, damit das Pseudonym nichts über die Position
    // in der (meist alphabetischen) Klassenliste verrät.
    let mut zufall: Vec<(u128, String)> = alle
        .drain(..)
        .map(|p| (uuid::Uuid::new_v4().as_u128(), p))
        .collect();
    zufall.sort_by_key(|(z, _)| *z);
    let mut erzeugt = zufall.into_iter().map(|(_, p)| p);
    for s in schueler
        .iter_mut()
        .filter(|s| s.pseudonym.trim().is_empty())
    {
        let neu = aus_liste
            .by_ref()
            .find(|p| !vergeben.contains(&key(p)))
            .cloned()
            .or_else(|| erzeugt.by_ref().find(|p| !vergeben.contains(&key(p))));
        if let Some(p) = neu {
            vergeben.push(key(&p));
            s.pseudonym = p;
        } else {
            s.pseudonym = format!("Schüler {}", vergeben.len() + 1);
            vergeben.push(key(&s.pseudonym));
        }
    }
}

// ------------------------------------------------------------------
// Unscharfer Abgleich
// ------------------------------------------------------------------

pub(crate) fn norm(s: &str) -> String {
    s.to_lowercase()
        .replace('ä', "ae")
        .replace('ö', "oe")
        .replace('ü', "ue")
        .replace('ß', "ss")
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ø' => 'o',
            'ú' | 'ù' | 'û' => 'u',
            'ç' | 'č' | 'ć' => 'c',
            'š' | 'ś' => 's',
            'ž' | 'ź' | 'ż' => 'z',
            'ł' => 'l',
            'ñ' | 'ń' => 'n',
            'ý' => 'y',
            'ř' => 'r',
            _ => c,
        })
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

const FUELLWOERTER: &[&str] = &["name", "klasse", "kl", "kurs", "datum", "von"];

/// Wörter eines gelesenen Textes: ohne Zahlen, Klassenangaben („11b“) und
/// Füllwörter wie „Name:“.
fn woerter(s: &str) -> Vec<String> {
    s.split(|c: char| {
        c.is_whitespace() || matches!(c, '.' | ',' | ':' | ';' | '-' | '_' | '/' | '(' | ')')
    })
    .filter(|w| !w.chars().any(|c| c.is_ascii_digit()))
    .map(norm)
    .filter(|w| !w.is_empty() && !FUELLWOERTER.contains(&w.as_str()))
    .collect()
}

fn namensteile(s: &str) -> Vec<String> {
    s.split(|c: char| c.is_whitespace() || c == '-')
        .map(norm)
        .filter(|w| !w.is_empty())
        .collect()
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let k = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + k);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// Ähnlichkeit 0..1 (1 = gleich).
fn aehnlich(a: &str, b: &str) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let m = a.chars().count().max(b.chars().count());
    1.0 - levenshtein(a, b) as f32 / m as f32
}

const SCHWELLE: f32 = 0.75;

fn erst(s: &str) -> String {
    s.chars().next().map(|c| c.to_string()).unwrap_or_default()
}

/// Wie gut passt ein gelesener Text zu einem Schüler? 0..1.
///
/// Ganzer Name (beide Reihenfolgen, mit Schreibfehlern) bis 1,0;
/// „M. Butzert“ 0,9; „Maria B.“ 0,85; Initialen „MB“ 0,8; nur Nachname 0,7;
/// nur Vorname 0,6.
pub fn punkte(text: &str, s: &Schueler) -> f32 {
    let t = woerter(text);
    if t.is_empty() {
        return 0.0;
    }
    let vn = namensteile(&s.vorname);
    let nn = namensteile(&s.nachname);
    let v_alle: String = vn.concat();
    let n_alle: String = nn.concat();
    let v1 = vn.first().cloned().unwrap_or_default();
    let n_haupt = nn.last().cloned().unwrap_or_default();
    let mut best: f32 = 0.0;
    let mut nimm = |x: f32| best = best.max(x);

    // 1. Ganzer Name: ganzer Text oder je zwei/drei benachbarte Wörter
    let mut stuecke: Vec<String> = vec![t.concat()];
    for k in 2..=3usize {
        for w in t.windows(k) {
            stuecke.push(w.concat());
        }
    }
    if !n_alle.is_empty() && !v1.is_empty() {
        let formen = [
            format!("{v1}{n_alle}"),
            format!("{v_alle}{n_alle}"),
            format!("{n_alle}{v1}"),
            format!("{n_alle}{v_alle}"),
        ];
        for st in &stuecke {
            for f in &formen {
                let a = aehnlich(st, f);
                if a >= 0.8 {
                    nimm(a);
                }
            }
        }
    }

    // 2. Initial + Name: „M. Butzert“, „Maria B.“, „Butzert M.“
    if t.len() >= 2 && !v1.is_empty() && !n_haupt.is_empty() {
        for (i, a) in t.iter().enumerate() {
            for (j, b) in t.iter().enumerate() {
                if i == j {
                    continue;
                }
                if a.len() == 1 && *a == erst(&v1) {
                    let x = aehnlich(b, &n_haupt).max(aehnlich(b, &n_alle));
                    if x >= SCHWELLE {
                        nimm(0.9 * x);
                    }
                }
                if b.len() == 1 && *b == erst(&n_haupt) {
                    let x = aehnlich(a, &v1);
                    if x >= SCHWELLE {
                        nimm(0.85 * x);
                    }
                }
            }
        }
    }

    // 3. Initialen: „MB“, „M.B.“, „M B“, bei Doppelnamen „ALS“
    let buchstaben: String = t.concat();
    if (2..=3).contains(&buchstaben.len()) && t.iter().all(|w| w.len() <= 3) {
        let vi: String = vn.iter().map(|w| erst(w)).collect();
        let ni: String = nn.iter().map(|w| erst(w)).collect();
        let formen_hoch = [
            format!("{}{}", erst(&v1), erst(&n_haupt)),
            format!("{vi}{ni}"),
            format!("{}{ni}", erst(&v1)),
            format!("{vi}{}", erst(&n_haupt)),
        ];
        if formen_hoch.contains(&buchstaben) {
            nimm(0.8);
        } else if format!("{}{}", erst(&n_haupt), erst(&v1)) == buchstaben {
            nimm(0.5);
        }
    }

    // 4. Einzelne Namen (auch neben Störwörtern)
    for w in t.iter().filter(|w| w.len() >= 3) {
        let n = aehnlich(w, &n_haupt).max(aehnlich(w, &n_alle));
        if n >= 0.8 {
            nimm(0.7 * n);
        }
        let v = aehnlich(w, &v1);
        if v >= 0.8 {
            nimm(0.6 * v);
        }
    }
    best
}

/// Was das Lesemodell auf einem Ausschnitt gelesen hat.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Fund {
    /// Seite innerhalb der Klausur (ab 1).
    pub seite: u32,
    pub text: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum NamenStatus {
    /// Noch nicht erkannt oder nichts Passendes gefunden.
    #[default]
    Unbekannt,
    Sicher,
    /// Mehrere Schüler kommen in Frage: bitte auswählen.
    Unsicher,
    /// Derselbe Schüler wurde auch einer anderen Klausur zugeordnet.
    Konflikt,
    /// Von der Lehrkraft zugeordnet.
    Manuell,
}

impl NamenStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            NamenStatus::Unbekannt => "unbekannt",
            NamenStatus::Sicher => "sicher",
            NamenStatus::Unsicher => "unsicher",
            NamenStatus::Konflikt => "konflikt",
            NamenStatus::Manuell => "manuell",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "sicher" => NamenStatus::Sicher,
            "unsicher" => NamenStatus::Unsicher,
            "konflikt" => NamenStatus::Konflikt,
            "manuell" => NamenStatus::Manuell,
            _ => NamenStatus::Unbekannt,
        }
    }
    /// Zuordnung gilt (Bezeichnung = Pseudonym).
    pub fn gilt(self) -> bool {
        matches!(self, NamenStatus::Sicher | NamenStatus::Manuell)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Kandidat {
    pub schueler_id: String,
    pub punkte: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SeitenTreffer {
    pub seite: u32,
    pub text: String,
    pub schueler_id: Option<String>,
    pub punkte: f32,
    /// Auf dieser Seite steht deutlich ein anderer Name: Seite falsch einsortiert?
    pub abweichend: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct NamenErgebnis {
    pub schueler_id: Option<String>,
    pub status: NamenStatus,
    pub kandidaten: Vec<Kandidat>,
    pub seiten: Vec<SeitenTreffer>,
}

/// Wertet die Funde aller Seiten einer Klausur aus.
pub fn auswerten(funde: &[Fund], klasse: &[Schueler]) -> NamenErgebnis {
    let mut summe: HashMap<&str, f32> = HashMap::new();
    let mut bestes_je_schueler: HashMap<&str, f32> = HashMap::new();
    let mut seiten = Vec::new();
    let mut je_seite: Vec<HashMap<&str, f32>> = Vec::new();
    for f in funde {
        let mut werte: HashMap<&str, f32> = HashMap::new();
        let mut top: Option<(&str, f32)> = None;
        for s in klasse {
            let p = punkte(&f.text, s);
            if p >= 0.4 {
                werte.insert(&s.id, p);
                *summe.entry(&s.id).or_default() += p;
                let b = bestes_je_schueler.entry(&s.id).or_default();
                *b = b.max(p);
                if top.map(|(_, tp)| p > tp).unwrap_or(true) {
                    top = Some((&s.id, p));
                }
            }
        }
        seiten.push(SeitenTreffer {
            seite: f.seite,
            text: f.text.trim().to_string(),
            schueler_id: top.filter(|(_, p)| *p >= 0.5).map(|(id, _)| id.to_string()),
            punkte: top.map(|(_, p)| p).unwrap_or(0.0),
            abweichend: false,
        });
        je_seite.push(werte);
    }
    let mut kandidaten: Vec<Kandidat> = summe
        .iter()
        .map(|(id, p)| Kandidat {
            schueler_id: id.to_string(),
            punkte: *p,
        })
        .collect();
    kandidaten.sort_by(|a, b| {
        b.punkte
            .total_cmp(&a.punkte)
            .then(a.schueler_id.cmp(&b.schueler_id))
    });
    kandidaten.truncate(4);

    let (schueler_id, status) = match kandidaten.first() {
        None => (None, NamenStatus::Unbekannt),
        Some(k1) => {
            let b1 = k1.punkte;
            let b2 = kandidaten.get(1).map(|k| k.punkte).unwrap_or(0.0);
            let spitze = bestes_je_schueler[k1.schueler_id.as_str()];
            let sicher = spitze >= SCHWELLE && b2 < 0.6 * b1;
            if sicher {
                (Some(k1.schueler_id.clone()), NamenStatus::Sicher)
            } else if spitze >= 0.5 {
                (Some(k1.schueler_id.clone()), NamenStatus::Unsicher)
            } else {
                (None, NamenStatus::Unbekannt)
            }
        }
    };
    if let Some(id) = &schueler_id {
        for (t, werte) in seiten.iter_mut().zip(&je_seite) {
            let eigen = werte.get(id.as_str()).copied().unwrap_or(0.0);
            t.abweichend = t.schueler_id.as_deref().is_some_and(|x| x != id)
                && t.punkte >= SCHWELLE
                && t.punkte > eigen + 0.2;
        }
    }
    NamenErgebnis {
        schueler_id,
        status,
        kandidaten,
        seiten,
    }
}

// ------------------------------------------------------------------
// Namen in Abschriften ersetzen
// ------------------------------------------------------------------

/// Ersetzt Namen aus der Klassenliste durch „[Name]“, bevor eine Abschrift
/// gespeichert und an das Bewerten-Modell geschickt wird.
///
/// Ersetzt werden ganze Namen aller Schüler („Maria Butzert“, „Butzert,
/// Maria“) und der Vorname des Schülers selbst (Unterschrift). Einzelne
/// Nachnamen und Kürzel bleiben stehen, weil sie oft Fachbegriffe sind
/// („Kaufmann“, „AG“).
pub fn in_text_ersetzen(text: &str, klasse: &[Schueler], eigener: Option<&str>) -> String {
    let mut voll: Vec<String> = Vec::new();
    let mut einzeln: Vec<String> = Vec::new();
    let r = |s: &str| {
        s.split_whitespace()
            .map(regex::escape)
            .collect::<Vec<_>>()
            .join(r"\s+")
    };
    for s in klasse {
        let (v, n) = (s.vorname.trim(), s.nachname.trim());
        if v.is_empty() || n.is_empty() {
            continue;
        }
        voll.push(format!(r"{}\s+{}", r(v), r(n)));
        voll.push(format!(r"{},?\s+{}", r(n), r(v)));
        if let Some(v1) = v.split_whitespace().next() {
            if v1 != v {
                voll.push(format!(r"{}\s+{}", r(v1), r(n)));
                voll.push(format!(r"{},?\s+{}", r(n), r(v1)));
            }
            if eigener == Some(s.id.as_str()) && v1.chars().count() >= 3 {
                einzeln.push(regex::escape(v1));
            }
        }
    }
    if voll.is_empty() && einzeln.is_empty() {
        return text.to_string();
    }
    voll.sort_by_key(|p| std::cmp::Reverse(p.len()));
    voll.extend(einzeln);
    let muster = format!(r"(?i)\b(?:{})\b", voll.join("|"));
    match regex::Regex::new(&muster) {
        Ok(re) => re.replace_all(text, "[Name]").into_owned(),
        Err(_) => text.to_string(),
    }
}

// ------------------------------------------------------------------
// Projekt
// ------------------------------------------------------------------

/// Ausschnitt eines Namensfelds (JPEG), nur zum Lesen und zur Anzeige.
#[derive(Debug, Clone)]
pub struct Ausschnitt {
    pub seite: u32,
    pub jpeg: Vec<u8>,
}

/// Fällt zurück auf den oberen Seitenrand, wenn kein Bereich markiert ist.
pub const KOPFSTREIFEN: Bereich = Bereich {
    x: 0.0,
    y: 0.0,
    w: 1.0,
    h: 0.12,
};

const AUSSCHNITT_DPI: f32 = 200.0;

fn ausschneiden(g: &GrayImage, b: &Bereich) -> GrayImage {
    let (w, h) = g.dimensions();
    // etwas Rand, damit über den Rahmen geschriebene Buchstaben nicht fehlen
    let rand = 0.01;
    let x0 = ((b.x - rand).clamp(0.0, 1.0) * w as f32) as u32;
    let y0 = ((b.y - rand).clamp(0.0, 1.0) * h as f32) as u32;
    let x1 = (((b.x + b.w + rand).clamp(0.0, 1.0)) * w as f32).ceil() as u32;
    let y1 = (((b.y + b.h + rand).clamp(0.0, 1.0)) * h as f32).ceil() as u32;
    let cw = x1.saturating_sub(x0).max(1).min(w - x0.min(w - 1));
    let ch = y1.saturating_sub(y0).max(1).min(h - y0.min(h - 1));
    image::imageops::crop_imm(g, x0.min(w - 1), y0.min(h - 1), cw, ch).to_image()
}

impl Projekt {
    pub fn klassenliste(&self) -> Result<Vec<Schueler>> {
        Ok(self.get("klassenliste")?.unwrap_or_default())
    }

    pub fn namen_optionen(&self) -> Result<NamenOptionen> {
        Ok(self.get("namen_optionen")?.unwrap_or_default())
    }

    pub fn set_namen_optionen(&self, o: &NamenOptionen) -> Result<()> {
        self.put("namen_optionen", o)
    }

    /// Übernimmt eine Klassenliste. Wer schon in der alten Liste stand,
    /// behält sein Pseudonym und seine Zuordnungen.
    pub fn klassenliste_setzen(&self, namen: &[(String, String)]) -> Result<Vec<Schueler>> {
        let alt = self.klassenliste()?;
        let mut neu: Vec<Schueler> = namen
            .iter()
            .map(|(v, n)| {
                alt.iter()
                    .find(|s| norm(&s.vorname) == norm(v) && norm(&s.nachname) == norm(n))
                    .cloned()
                    .unwrap_or_else(|| Schueler {
                        id: uuid::Uuid::new_v4().to_string(),
                        vorname: v.trim().to_string(),
                        nachname: n.trim().to_string(),
                        pseudonym: String::new(),
                    })
            })
            .collect();
        // Bezeichnungen von Klausuren ohne Zuordnung nicht doppelt vergeben
        let zugeordnet = self.namen_alle()?;
        let belegt: Vec<String> = self
            .klausuren()?
            .into_iter()
            .filter(|k| {
                !zugeordnet
                    .get(&k.id)
                    .map(|e| e.status.gilt())
                    .unwrap_or(false)
            })
            .map(|k| k.bezeichnung)
            .collect();
        pseudonyme_vergeben(&mut neu, &self.pseudonyme()?, &belegt);
        self.put("klassenliste", &neu)?;
        // Zuordnungen zu entfernten Schülern lösen
        let ids: Vec<&str> = neu.iter().map(|s| s.id.as_str()).collect();
        for (kid, mut e) in zugeordnet {
            if let Some(sid) = &e.schueler_id {
                if !ids.contains(&sid.as_str()) {
                    e.schueler_id = None;
                    e.status = NamenStatus::Unbekannt;
                    self.namen_speichern(&kid, &e)?;
                }
            }
        }
        Ok(neu)
    }

    pub fn klassenliste_importieren(&self, path: &Path) -> Result<Vec<Schueler>> {
        self.klassenliste_setzen(&klassenliste_lesen(path)?)
    }

    pub fn klassenliste_leeren(&self) -> Result<()> {
        self.put("klassenliste", &Vec::<Schueler>::new())?;
        self.conn().execute("DELETE FROM namen", []).map_err(db)?;
        Ok(())
    }

    pub fn namen_ergebnis(&self, kid: &str) -> Result<Option<NamenErgebnis>> {
        let row: Option<(Option<String>, String, String)> = self
            .conn()
            .query_row(
                "SELECT schueler_id, status, ergebnis FROM namen WHERE klausur_id = ?1",
                params![kid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(db)?;
        Ok(row.map(|(sid, st, json)| {
            let mut e: NamenErgebnis = serde_json::from_str(&json).unwrap_or_default();
            e.schueler_id = sid;
            e.status = NamenStatus::parse(&st);
            e
        }))
    }

    pub fn namen_alle(&self) -> Result<HashMap<String, NamenErgebnis>> {
        let mut stmt = self
            .conn()
            .prepare("SELECT klausur_id, schueler_id, status, ergebnis FROM namen")
            .map_err(db)?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })
            .map_err(db)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db)?;
        Ok(rows
            .into_iter()
            .map(|(kid, sid, st, json)| {
                let mut e: NamenErgebnis = serde_json::from_str(&json).unwrap_or_default();
                e.schueler_id = sid;
                e.status = NamenStatus::parse(&st);
                (kid, e)
            })
            .collect())
    }

    /// Speichert ein Ergebnis. Gilt die Zuordnung, wird die Bezeichnung der
    /// Klausur auf das Pseudonym gesetzt.
    pub fn namen_speichern(&self, kid: &str, e: &NamenErgebnis) -> Result<()> {
        self.conn()
            .execute(
                "INSERT INTO namen (klausur_id, schueler_id, status, ergebnis) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(klausur_id) DO UPDATE SET schueler_id = excluded.schueler_id,
                 status = excluded.status, ergebnis = excluded.ergebnis",
                params![kid, e.schueler_id, e.status.as_str(), serde_json::to_string(e)?],
            )
            .map_err(db)?;
        if e.status.gilt() {
            if let Some(s) = self
                .klassenliste()?
                .into_iter()
                .find(|s| Some(&s.id) == e.schueler_id.as_ref())
            {
                self.conn()
                    .execute(
                        "UPDATE klausuren SET bezeichnung = ?1 WHERE id = ?2",
                        params![s.pseudonym, kid],
                    )
                    .map_err(db)?;
            }
        }
        Ok(())
    }

    /// Speichert ein neues Erkennungsergebnis und prüft, ob derselbe Schüler
    /// schon einer anderen Klausur zugeordnet ist (dann „Konflikt“).
    pub fn namen_erkannt(&self, kid: &str, mut e: NamenErgebnis) -> Result<NamenErgebnis> {
        if let (Some(sid), NamenStatus::Sicher) = (e.schueler_id.clone(), e.status) {
            for (andere, mut ae) in self.namen_alle()? {
                if andere != kid && ae.schueler_id.as_deref() == Some(&sid) && ae.status.gilt() {
                    e.status = NamenStatus::Konflikt;
                    if ae.status == NamenStatus::Sicher {
                        ae.status = NamenStatus::Konflikt;
                        self.namen_speichern(&andere, &ae)?;
                    }
                }
            }
        }
        self.namen_speichern(kid, &e)?;
        Ok(e)
    }

    /// Zuordnung per Hand (`None` löst sie).
    pub fn namen_zuordnen(&self, kid: &str, schueler_id: Option<&str>) -> Result<NamenErgebnis> {
        if let Some(sid) = schueler_id {
            if !self.klassenliste()?.iter().any(|s| s.id == sid) {
                return Err(Error::Ungueltig(
                    "Schüler nicht in der Klassenliste.".into(),
                ));
            }
            // Wer denselben Schüler bisher hatte, verliert ihn
            for (andere, mut ae) in self.namen_alle()? {
                if andere != kid && ae.schueler_id.as_deref() == Some(sid) {
                    ae.status = NamenStatus::Konflikt;
                    self.namen_speichern(&andere, &ae)?;
                }
            }
        }
        let mut e = self.namen_ergebnis(kid)?.unwrap_or_default();
        e.schueler_id = schueler_id.map(str::to_string);
        e.status = if schueler_id.is_some() {
            NamenStatus::Manuell
        } else {
            NamenStatus::Unbekannt
        };
        self.namen_speichern(kid, &e)?;
        Ok(e)
    }

    /// Bereiche, in denen Namen stehen: die Schwärzungsbereiche (je Seite),
    /// sonst der obere Seitenrand.
    fn namensbereiche(&self, seite: u32) -> Result<Vec<Bereich>> {
        let sw = self.schwaerzung()?;
        if sw.is_empty() {
            return Ok(vec![KOPFSTREIFEN]);
        }
        Ok(sw
            .iter()
            .filter(|s| s.gilt_fuer(seite))
            .map(|s| s.bereich)
            .collect())
    }

    /// Schneidet die Namensfelder aller Seiten einer Klausur aus dem
    /// Original aus (ungeschwärzt, nur lokal). Seiten ohne Bereich fehlen.
    pub fn namensfelder(&self, kid: &str) -> Result<Vec<Ausschnitt>> {
        let mut stmt = self
            .conn()
            .prepare("SELECT DISTINCT original, quelle_seite FROM seiten WHERE klausur_id = ?1 ORDER BY quelle_seite")
            .map_err(db)?;
        let quellen: Vec<(String, u32)> = stmt
            .query_map(params![kid], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(db)?
            .collect::<std::result::Result<_, _>>()
            .map_err(db)?;
        drop(stmt);
        let pdfium = crate::pdfium::pdfium()?;
        let mut cache: Option<(String, PdfDocument)> = None;
        let mut out = Vec::new();
        for (i, (orig, qs)) in quellen.iter().enumerate() {
            let seite = i as u32 + 1;
            let bereiche = self.namensbereiche(seite)?;
            if bereiche.is_empty() {
                continue;
            }
            if cache.as_ref().map(|(p, _)| p != orig).unwrap_or(true) {
                let d = pdfium
                    .load_pdf_from_file(&self.dir.join(orig), None)
                    .map_err(|e| Error::Ungueltig(format!("PDF nicht lesbar: {e}")))?;
                cache = Some((orig.clone(), d));
            }
            let doc = &cache.as_ref().expect("geladen").1;
            let page = doc
                .pages()
                .get((*qs - 1) as i32)
                .map_err(|_| Error::Ungueltig("Seite fehlt im Original.".into()))?;
            let breite = (page.width().value / 72.0 * AUSSCHNITT_DPI).round() as i32;
            let cfg = PdfRenderConfig::new()
                .set_target_width(breite)
                .render_form_data(true);
            let img = page
                .render_with_config(&cfg)
                .and_then(|b| b.as_image())
                .map_err(|e| {
                    Error::Ungueltig(format!("Seite konnte nicht gerendert werden: {e}"))
                })?;
            let g = crate::scans::aufbereiten(img, &[]);
            for b in bereiche {
                let a = ausschneiden(&g, &b);
                out.push(Ausschnitt {
                    seite,
                    jpeg: crate::scans::jpeg_bytes(&a)?,
                });
            }
        }
        Ok(out)
    }

    /// Ausschnitte als Bilder für die Anzeige in der App.
    pub fn namensfelder_vorschau(&self, kid: &str) -> Result<Vec<(u32, String)>> {
        Ok(self
            .namensfelder(kid)?
            .into_iter()
            .map(|a| (a.seite, crate::scans::data_url_jpeg(&a.jpeg)))
            .collect())
    }

    /// Klarname einer Klausur, wenn sie einem Schüler zugeordnet ist.
    pub fn klarname(&self, kid: &str) -> Result<Option<String>> {
        let Some(e) = self.namen_ergebnis(kid)? else {
            return Ok(None);
        };
        if !e.status.gilt() {
            return Ok(None);
        }
        Ok(self
            .klassenliste()?
            .into_iter()
            .find(|s| Some(&s.id) == e.schueler_id.as_ref())
            .map(|s| s.klarname()))
    }

    /// Ersetzt in Klausurlisten die Bezeichnung durch den Klarnamen (Export).
    pub(crate) fn klarnamen_einsetzen(&self, ks: &mut [KlausurInfo]) -> Result<()> {
        let alle = self.namen_alle()?;
        if alle.is_empty() {
            return Ok(());
        }
        let klasse = self.klassenliste()?;
        for k in ks {
            if let Some(e) = alle.get(&k.id).filter(|e| e.status.gilt()) {
                if let Some(s) = klasse
                    .iter()
                    .find(|s| Some(&s.id) == e.schueler_id.as_ref())
                {
                    k.bezeichnung = s.klarname();
                }
            }
        }
        Ok(())
    }

    /// Ersetzt Namen in allen Teilen einer neuen Abschrift.
    pub fn namen_in_abschrift_ersetzen(
        &self,
        kid: &str,
        a: &mut crate::ki::schema::AbschriftErgebnis,
    ) -> Result<()> {
        let klasse = self.klassenliste()?;
        if klasse.is_empty() {
            return Ok(());
        }
        let eigener = self.namen_ergebnis(kid)?.and_then(|e| e.schueler_id);
        let e = eigener.as_deref();
        for x in &mut a.aufgaben {
            x.abschrift = in_text_ersetzen(&x.abschrift, &klasse, e);
            for u in &mut x.unsichere_stellen {
                *u = in_text_ersetzen(u, &klasse, e);
            }
        }
        a.nicht_zugeordnet = in_text_ersetzen(&a.nicht_zugeordnet, &klasse, e);
        Ok(())
    }

    /// Ersetzt Namen in einem Text (für Abschriften).
    pub fn namen_im_text_ersetzen(&self, kid: &str, text: &str) -> Result<String> {
        let klasse = self.klassenliste()?;
        if klasse.is_empty() {
            return Ok(text.to_string());
        }
        let eigener = self.namen_ergebnis(kid)?.and_then(|e| e.schueler_id);
        Ok(in_text_ersetzen(text, &klasse, eigener.as_deref()))
    }
}

/// Graustufenbild für Tests ohne PDFium.
#[cfg(test)]
fn testbild() -> GrayImage {
    GrayImage::from_pixel(100, 200, image::Luma([255]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(id: &str, v: &str, n: &str) -> Schueler {
        Schueler {
            id: id.into(),
            vorname: v.into(),
            nachname: n.into(),
            pseudonym: format!("P{id}"),
        }
    }

    fn klasse() -> Vec<Schueler> {
        vec![
            s("1", "Maria", "Butzert"),
            s("2", "Lukas", "Schmidt"),
            s("3", "Anna-Lena", "Müller"),
            s("4", "Max", "Hoffmann"),
            s("5", "Jonas", "Weber"),
        ]
    }

    fn bester(text: &str) -> (String, f32) {
        klasse()
            .iter()
            .map(|x| (x.id.clone(), punkte(text, x)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap()
    }

    #[test]
    fn ganzer_name_mit_schreibfehlern() {
        assert_eq!(bester("Maria Butzert").0, "1");
        assert!(bester("Maria Butzert").1 > 0.95);
        assert_eq!(bester("Butzert, Maria").0, "1");
        assert_eq!(bester("Maira Butzer").0, "1");
        assert_eq!(bester("Luckas Schmitt").0, "2");
        assert_eq!(bester("Anna Lena Mueller").0, "3");
        assert_eq!(bester("Name: Jonas Weber 11b").0, "5");
        assert!(bester("Name: Jonas Weber 11b").1 > 0.9);
    }

    #[test]
    fn kuerzel_und_initialen() {
        let (id, p) = bester("MB");
        assert_eq!(id, "1");
        assert!(p >= 0.8 - 1e-6);
        assert_eq!(bester("M.B.").0, "1");
        assert_eq!(bester("M. Butzert").0, "1");
        assert_eq!(bester("Maria B.").0, "1");
        assert_eq!(bester("ALM").0, "3");
        assert_eq!(bester("Weber").0, "5");
    }

    #[test]
    fn nichts_passendes() {
        assert!(bester("").1 == 0.0);
        assert!(bester("11b").1 == 0.0);
        assert!(bester("Klausur").1 < 0.5);
    }

    #[test]
    fn mehrere_seiten_zusammen() {
        let funde = vec![
            Fund {
                seite: 1,
                text: "Maria Butzert".into(),
            },
            Fund {
                seite: 2,
                text: "MB".into(),
            },
            Fund {
                seite: 3,
                text: "".into(),
            },
        ];
        let e = auswerten(&funde, &klasse());
        assert_eq!(e.status, NamenStatus::Sicher);
        assert_eq!(e.schueler_id.as_deref(), Some("1"));
        assert!(e.seiten.iter().all(|s| !s.abweichend));
    }

    #[test]
    fn gleiche_initialen_sind_unsicher() {
        let mut k = klasse();
        k.push(s("6", "Mia", "Becker"));
        let funde = vec![
            Fund {
                seite: 1,
                text: "MB".into(),
            },
            Fund {
                seite: 2,
                text: "M.B.".into(),
            },
        ];
        let e = auswerten(&funde, &k);
        assert_eq!(e.status, NamenStatus::Unsicher);
        assert_eq!(e.kandidaten.len(), 2);
        // Ein ausgeschriebener Name auf einer Seite entscheidet
        let funde = vec![
            Fund {
                seite: 1,
                text: "Mia Becker".into(),
            },
            Fund {
                seite: 2,
                text: "MB".into(),
            },
        ];
        let e = auswerten(&funde, &k);
        assert_eq!(e.status, NamenStatus::Sicher);
        assert_eq!(e.schueler_id.as_deref(), Some("6"));
    }

    #[test]
    fn falsch_einsortierte_seite() {
        let funde = vec![
            Fund {
                seite: 1,
                text: "Maria Butzert".into(),
            },
            Fund {
                seite: 2,
                text: "Maria Butzert".into(),
            },
            Fund {
                seite: 3,
                text: "Lukas Schmidt".into(),
            },
        ];
        let e = auswerten(&funde, &klasse());
        assert_eq!(e.schueler_id.as_deref(), Some("1"));
        assert!(e.seiten[2].abweichend);
        assert!(!e.seiten[0].abweichend);
    }

    #[test]
    fn nichts_gefunden() {
        let e = auswerten(
            &[Fund {
                seite: 1,
                text: "".into(),
            }],
            &klasse(),
        );
        assert_eq!(e.status, NamenStatus::Unbekannt);
        assert!(e.schueler_id.is_none());
    }

    #[test]
    fn klassenliste_formate() {
        let z = |rows: &[&[&str]]| -> Vec<Vec<String>> {
            rows.iter()
                .map(|r| r.iter().map(|c| c.to_string()).collect())
                .collect()
        };
        assert_eq!(
            klassenliste_aus_zeilen(&z(&[
                &["Nr", "Name", "Vorname"],
                &["1", "Butzert", "Maria"]
            ])),
            [("Maria".to_string(), "Butzert".to_string())]
        );
        assert_eq!(
            klassenliste_aus_zeilen(&z(&[&["Schüler"], &["Butzert, Maria"], &["Lukas Schmidt"]])),
            [
                ("Maria".to_string(), "Butzert".to_string()),
                ("Lukas".to_string(), "Schmidt".to_string())
            ]
        );
        // ohne Kopf: Nummer, Nachname, Vorname
        assert_eq!(
            klassenliste_aus_zeilen(&z(&[
                &["1", "Butzert", "Maria"],
                &["2", "Schmidt", "Lukas"]
            ])),
            [
                ("Maria".to_string(), "Butzert".to_string()),
                ("Lukas".to_string(), "Schmidt".to_string())
            ]
        );
        assert_eq!(
            klassenliste_aus_zeilen(&z(&[&["Maria Butzert"], &["Anna Lena Müller"]])),
            [
                ("Maria".to_string(), "Butzert".to_string()),
                ("Anna Lena".to_string(), "Müller".to_string())
            ]
        );
    }

    #[test]
    fn pseudonyme_eindeutig() {
        let mut k: Vec<Schueler> = (0..40)
            .map(|i| Schueler {
                id: i.to_string(),
                vorname: "A".into(),
                nachname: format!("B{i}"),
                pseudonym: String::new(),
            })
            .collect();
        k[0].pseudonym = "Edler Kranich".into();
        pseudonyme_vergeben(
            &mut k,
            &["Stiller Fuchs".to_string()],
            &["Kluger Dachs".to_string()],
        );
        let mut p: Vec<String> = k.iter().map(|s| s.pseudonym.to_lowercase()).collect();
        assert_eq!(k[0].pseudonym, "Edler Kranich");
        assert_eq!(k[1].pseudonym, "Stiller Fuchs");
        assert!(!p.contains(&"kluger dachs".to_string()));
        p.sort();
        p.dedup();
        assert_eq!(p.len(), 40);
    }

    #[test]
    fn abschrift_ersetzen() {
        let k = klasse();
        let t = "Laut Maria Butzert ist die AG eine Kapitalgesellschaft. Gez. Maria. Lukas Schmidt meint, Bauer Schmidt sei Kaufmann.";
        let r = in_text_ersetzen(t, &k, Some("1"));
        assert_eq!(
            r,
            "Laut [Name] ist die AG eine Kapitalgesellschaft. Gez. [Name]. [Name] meint, Bauer Schmidt sei Kaufmann."
        );
        assert_eq!(in_text_ersetzen("Butzert, Maria", &k, None), "[Name]");
        assert_eq!(in_text_ersetzen("Mariah", &k, Some("1")), "Mariah");
    }

    #[test]
    fn ausschnitt_am_rand() {
        let g = testbild();
        let a = ausschneiden(
            &g,
            &Bereich {
                x: 0.9,
                y: 0.95,
                w: 0.2,
                h: 0.2,
            },
        );
        assert!(a.width() >= 10 && a.height() >= 10);
        let a = ausschneiden(&g, &KOPFSTREIFEN);
        assert_eq!(a.width(), 100);
    }
}
