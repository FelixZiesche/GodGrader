//! Exportdateien: Notenliste (xlsx, csv), Korrekturbögen, Feedback und
//! Statistik (docx). Nur freigegebene Klausuren.

use std::path::{Path, PathBuf};

use rust_xlsxwriter::{Color, Format, FormatAlign, FormatBorder, Workbook};
use serde::{Deserialize, Serialize};

use super::docx::{Doc, Run, Tabelle, Zelle, BREITE};
use super::statistik::{self, KlausurZeile, Quote, Statistik};
use crate::ewh::{be_text, Element, ElementArt, Erwartungshorizont, Stufe};
use crate::ki::speicher::{AbschriftZeile, BewertungZeile};
use crate::projekt::{Projekt, ProjektMeta};
use crate::scans::KlausurStatus;
use crate::{Error, Result};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ExportOptionen {
    pub notenliste: bool,
    pub korrekturboegen: bool,
    pub sammeldatei: bool,
    pub feedback: bool,
    pub statistik: bool,
    /// Klarnamen aus der Klassenliste statt Pseudonymen einsetzen.
    pub klarnamen: bool,
    /// Im Korrekturbogen bei fehlenden Punkten die erwartete Lösung zeigen.
    pub loesungen: bool,
    /// Auswertungs-PowerPoint für die Besprechung mit der Klasse.
    pub praesentation: bool,
    /// Ausführliche Auswertung je Schüler als PDF (Text des Schülers und
    /// vollständige Bewertung, ohne Kürzung).
    pub pdf_je_schueler: bool,
    /// Alle Auswertungen in einer PDF zum Drucken, je Schüler auf ein
    /// Vielfaches von 4 Seiten aufgefüllt (am Drucker „2 Seiten pro Blatt“).
    pub pdf_sammel: bool,
    /// Wie `pdf_sammel`, aber GodGrader setzt selbst 2 Seiten pro A4-Querblatt.
    pub pdf_sammel_zwei: bool,
    /// Korrektur auf dem Scan: Haken und Kreuze direkt auf den eingescannten
    /// Seiten (PDF je Schüler). Die Stellen sucht vorher das Lese-Modell.
    pub pdf_scan: bool,
    /// Begründungen, BE und Randnotizen in den PDFs wie von Hand geschrieben.
    pub handschrift: bool,
}

impl Default for ExportOptionen {
    fn default() -> Self {
        ExportOptionen {
            notenliste: true,
            korrekturboegen: true,
            sammeldatei: true,
            feedback: false,
            statistik: true,
            klarnamen: true,
            loesungen: true,
            praesentation: true,
            pdf_je_schueler: false,
            pdf_sammel: false,
            pdf_sammel_zwei: false,
            pdf_scan: false,
            handschrift: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ExportBericht {
    pub ordner: String,
    pub dateien: Vec<String>,
    /// Noch nicht freigegeben, daher nicht exportiert.
    pub fehlend: Vec<String>,
    /// Freigegeben, aber ohne Feedback.
    pub ohne_feedback: Vec<String>,
    /// Weitere Hinweise (z. B. Stellen, die auf dem Scan nicht gefunden wurden).
    #[serde(default)]
    pub hinweise: Vec<String>,
}

/// Dateinamentauglich für Windows: verbotene Zeichen und Leerzeichen → `_`.
pub fn dateiname(s: &str) -> String {
    let mut o = String::new();
    for c in s.trim().chars() {
        let ersatz = matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
            || c.is_control()
            || c.is_whitespace();
        if ersatz {
            if !o.ends_with('_') {
                o.push('_');
            }
        } else {
            o.push(c);
        }
    }
    let o = o.trim_matches(|c| c == '_' || c == '.').to_string();
    if o.is_empty() {
        "Projekt".into()
    } else {
        o.chars().take(80).collect()
    }
}

fn zahl(v: f64) -> String {
    be_text((v * 10.0).round() / 10.0)
}

fn prozent(v: f64) -> String {
    format!("{} %", zahl(v))
}

/// „Pseudonym“, wenn eine Pseudonymliste genutzt wird, sonst „Name“.
pub fn bezeichnungs_label(p: &Projekt) -> Result<&'static str> {
    let klarnamen = p.klarnamen.get() && p.namen_alle()?.values().any(|e| e.status.gilt());
    Ok(
        if klarnamen || (p.pseudonyme()?.is_empty() && p.klassenliste()?.is_empty()) {
            "Name"
        } else {
            "Pseudonym"
        },
    )
}

fn titel_mit(ewh: &Erwartungshorizont, zusatz: &str) -> String {
    let t = ewh.kopf.titel.trim();
    let basis = t
        .trim_end_matches("Erwartungshorizont")
        .trim_end()
        .trim_end_matches(['–', '-', ':'])
        .trim_end();
    let basis = if basis.is_empty() { t } else { basis };
    format!("{basis} – {zusatz}")
}

/// Kopf wie im Erwartungshorizont, aber „Pseudonym:“ statt „Name:“.
fn kopf(
    d: &mut Doc,
    ewh: &Erwartungshorizont,
    meta: &ProjektMeta,
    titel: &str,
    label: &str,
    bezeichnung: Option<&str>,
) {
    d.titel(titel);
    let k = &ewh.kopf;
    let schule = k.schule.clone().unwrap_or_default();
    let sj = k.schuljahr.clone().unwrap_or_default();
    if !schule.is_empty() || !sj.is_empty() {
        d.tabelle(&Tabelle {
            breiten: vec![BREITE * 2 / 3, BREITE - BREITE * 2 / 3],
            zeilen: vec![vec![Zelle::t(schule), Zelle::t(sj).rechts()]],
            ohne_linien: true,
            ..Default::default()
        });
    }
    if let Some(th) = k.thema.as_deref().filter(|t| !t.trim().is_empty()) {
        d.absatz_mit(
            &[Run::f("Thema: "), Run::k(th)],
            super::docx::Ausrichtung::Mitte,
            0,
            Some(80),
        );
    }
    let gruppe_label = match ewh.stufe {
        Stufe::Oberstufe => "Kurs",
        Stufe::Sek1 => "Klasse",
    };
    let gruppe = k
        .lerngruppe
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| meta.lerngruppe.clone());
    let datum = k.datum.clone().unwrap_or_else(|| meta.datum.clone());
    let mut z = vec![];
    if let Some(b) = bezeichnung {
        z.push(Zelle {
            runs: vec![Run::f(format!("{label}: ")), Run::t(b)],
            ..Default::default()
        });
    } else {
        z.push(Zelle::t(""));
    }
    z.push(
        Zelle {
            runs: vec![Run::f(format!("{gruppe_label}: ")), Run::t(gruppe)],
            ..Default::default()
        }
        .mitte(),
    );
    z.push(
        Zelle {
            runs: vec![Run::f("Datum: "), Run::t(datum)],
            ..Default::default()
        }
        .rechts(),
    );
    d.tabelle(&Tabelle {
        breiten: vec![BREITE / 2, BREITE / 4, BREITE - BREITE / 2 - BREITE / 4],
        zeilen: vec![z],
        ohne_linien: true,
        ..Default::default()
    });
}

/// Korrekturbogen einer Klausur.
/// Markdown aus dem Erwartungshorizont als Word-Text: fett und kursiv,
/// Aufzählungen mit „•“, Tabellenzeilen mit „ · “ zwischen den Zellen.
fn md_runs(md: &str) -> Vec<Run> {
    let md = md.replace("<br/>", "\n").replace("<br>", "\n");
    let mut runs = Vec::new();
    let mut leerzeile = false;
    for zeile in md.lines() {
        let z = zeile.trim();
        if z.is_empty() {
            leerzeile = true;
            continue;
        }
        // Trennzeile einer Tabelle
        if z.starts_with('|') && z.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
            continue;
        }
        let z = if z.starts_with('|') {
            z.trim_matches('|')
                .split('|')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ")
        } else if let Some(r) = ["- ", "* ", "+ "].iter().find_map(|p| z.strip_prefix(p)) {
            format!("• {}", r.trim_start())
        } else {
            z.trim_start_matches('#').trim_start().to_string()
        };
        if !runs.is_empty() {
            // Leerzeile = neuer Absatz
            runs.push(Run::t(if leerzeile { "\n\n" } else { "\n" }));
        }
        leerzeile = false;
        runs.extend(md_inline(&z));
    }
    runs
}

/// `**fett**` und `*kursiv*` innerhalb einer Zeile.
fn md_inline(s: &str) -> Vec<Run> {
    let ch: Vec<char> = s.chars().collect();
    let mut aus = Vec::new();
    let mut buf = String::new();
    let (mut fett, mut kursiv) = (false, false);
    let flush = |buf: &mut String, aus: &mut Vec<Run>, fett: bool, kursiv: bool| {
        if !buf.is_empty() {
            aus.push(Run {
                text: std::mem::take(buf),
                fett,
                kursiv,
                ..Default::default()
            });
        }
    };
    let mut i = 0;
    while i < ch.len() {
        let c = ch[i];
        if c == '\\' && i + 1 < ch.len() {
            buf.push(ch[i + 1]);
            i += 2;
            continue;
        }
        if c == '*' && ch.get(i + 1) == Some(&'*') {
            flush(&mut buf, &mut aus, fett, kursiv);
            fett = !fett;
            i += 2;
            continue;
        }
        if c == '*' {
            let oeffnet = !kursiv && ch.get(i + 1).is_some_and(|n| !n.is_whitespace());
            let schliesst = kursiv && i > 0 && !ch[i - 1].is_whitespace();
            if oeffnet || schliesst {
                flush(&mut buf, &mut aus, fett, kursiv);
                kursiv = !kursiv;
                i += 1;
                continue;
            }
        }
        buf.push(c);
        i += 1;
    }
    flush(&mut buf, &mut aus, fett, kursiv);
    aus
}

/// Titel ohne AFB-Angaben: Der Korrekturbogen nennt keine
/// Anforderungsbereiche (Felix). Entfernt „(AFB II)“, „AFB III:“ u. Ä.
fn ohne_afb(titel: &str) -> String {
    let mut s = titel.trim().to_string();
    // Klammern mit „AFB“ darin
    let mut ab = 0;
    while let Some(start) = s[ab..].find('(').map(|i| ab + i) {
        let Some(ende) = s[start..].find(')').map(|e| start + e) else {
            break;
        };
        if s[start..ende].contains("AFB") {
            s.replace_range(start..=ende, "");
            ab = start;
        } else {
            ab = ende + 1;
        }
    }
    // „AFB II:“ / „AFB II –“ am Anfang
    if let Some(rest) = s.strip_prefix("AFB") {
        let rest = rest.trim_start_matches([' ', 'I', 'V']);
        let rest = rest.trim_start_matches([':', '–', '-', ' ']);
        if !rest.is_empty() {
            s = rest.to_string();
        }
    }
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.trim_end_matches([':', '–', '-', ' ']).to_string()
}

/// Titel eines Elements für Schüler: ohne AFB und, wenn der Import ihn mit
/// „…“ gekürzt hat, vollständig aus dem Anfang des Elementtexts.
fn voller_titel(e: &Element) -> String {
    let titel = ohne_afb(&e.titel);
    let Some(anfang) = titel.strip_suffix('…').map(str::trim_end) else {
        return titel;
    };
    let erste = e
        .text
        .lines()
        .map(|z| z.replace("**", ""))
        .map(|z| {
            z.trim()
                .trim_start_matches(['•', '-', '*', ' '])
                .to_string()
        })
        .find(|z| !z.is_empty())
        .unwrap_or_default();
    if !erste.starts_with(anfang) {
        return titel;
    }
    // Bis zum ersten „z. B.“, Semikolon oder Satzende
    let mut ende = erste.len();
    for marke in [", z. B.", " z. B.", "; ", ". ", " – "] {
        if let Some(i) = erste[anfang.len()..].find(marke) {
            ende = ende.min(anfang.len() + i);
        }
    }
    let voll = ohne_afb(&klammern_entfernen(
        erste[..ende].trim_end_matches([':', '.', ',', ' ']),
        ist_be_angabe,
    ));
    if voll.chars().count() > 160 || voll.chars().count() <= anfang.chars().count() {
        titel
    } else {
        voll
    }
}

/// Entfernt Klammern, deren Inhalt `soll_weg` erfüllt, z. B. „(1 BE)“.
fn klammern_entfernen(s: &str, soll_weg: impl Fn(&str) -> bool) -> String {
    let mut s = s.to_string();
    let mut ab = 0;
    while let Some(start) = s[ab..].find('(').map(|i| ab + i) {
        let Some(ende) = s[start..].find(')').map(|e| start + e) else {
            break;
        };
        if soll_weg(&s[start + 1..ende]) {
            s.replace_range(start..=ende, "");
            ab = start;
        } else {
            ab = ende + 1;
        }
    }
    s
}

/// Klammern mit BE-Angabe, z. B. „(1 BE)“ oder „(je 0,5 BE)“.
fn ist_be_angabe(inhalt: &str) -> bool {
    let i = inhalt.trim();
    i.ends_with(" BE") && i.len() <= 16
}

/// Kurze Musterlösung für Schüler aus dem Elementtext: ohne BE-Angaben,
/// AFB, Querverweise und Hinweise an die Lehrkraft. `None`, wenn der Text
/// eine Liste oder Tabelle ist oder zu lang bleibt; dann reicht der Hinweis,
/// was gefehlt hat (die vollständige Musterlösung gibt es im Unterricht).
fn loesung_kurz(e: &Element, titel: &str) -> Option<String> {
    let roh = e.text.replace("<br/>", " ").replace("<br>", " ");
    let mut roh = roh.trim();
    // Ein einzelner Spiegelstrich ist keine Liste
    if let Some(rest) = roh.strip_prefix("• ").or_else(|| roh.strip_prefix("- ")) {
        if !rest.contains('•') && !rest.contains("\n- ") {
            roh = rest.trim();
        }
    }
    if roh.is_empty()
        || roh.contains('•')
        || roh.contains('|')
        || roh.lines().filter(|z| !z.trim().is_empty()).count() > 2
        || roh.contains("Mögliche Lösung")
    {
        return None;
    }
    let t = roh.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = klammern_entfernen(&t, |k| {
        k.contains("AFB") || k.contains("vgl.") || k.starts_with("Teil von")
    });
    // Titel am Anfang („Rechenweg und Lösung (1 BE): …“) weglassen
    let mut t = t.trim().to_string();
    let ohne_titel = ohne_afb(&klammern_entfernen(&e.titel, ist_be_angabe));
    for kopf in [titel, ohne_titel.trim_end_matches(['…', ' '])] {
        if !kopf.is_empty() {
            if let Some(rest) = t.strip_prefix(kopf) {
                t = rest.trim_start().to_string();
                if t.starts_with('(') {
                    if let Some(ende) = t.find(')').filter(|&i| ist_be_angabe(&t[1..i])) {
                        t = t[ende + 1..].to_string();
                    }
                }
                t = t
                    .trim_start_matches([':', ';', ',', '–', '-', ' '])
                    .to_string();
            }
        }
    }
    // Nach einer BE-Angabe hinter der Lösung folgen meist Hinweise zur Wertung
    if let Some(i) = t.find(" BE)") {
        if let Some(start) = t[..i].rfind('(') {
            let vorher = t[..start].trim();
            if ist_be_angabe(&t[start + 1..i + 3]) && vorher.chars().count() >= 3 {
                t = vorher.to_string();
            }
        }
    }
    let t = klammern_entfernen(&t, ist_be_angabe);
    // Sätze mit Hinweisen an die Lehrkraft weglassen
    const LEHRER: [&str; 10] = [
        " BE",
        "voll richtig",
        "Gleichwertig",
        "gleichwertig",
        "Ebenfalls",
        "Zuordnung",
        "beste Lösung",
        "vgl.",
        "Keine vollständige",
        "voraus",
    ];
    let mut saetze = Vec::new();
    let mut rest = t.as_str();
    while !rest.is_empty() {
        let ende = rest
            .match_indices(". ")
            .map(|(i, _)| i + 1)
            .find(|&i| {
                // „z. B.“, „ca.“ u. Ä. sind kein Satzende
                let vor = &rest[..i];
                ![
                    " z.", "B.", "ca.", "bzw.", "vgl.", "Nr.", "Mrd.", "Mio.", "S.", "Abs.",
                ]
                .iter()
                .any(|a| vor.ends_with(a))
            })
            .unwrap_or(rest.len());
        saetze.push(rest[..ende].trim());
        rest = rest[ende..].trim_start();
    }
    let t = saetze
        .into_iter()
        .filter(|s| !LEHRER.iter().any(|w| s.contains(w)))
        .collect::<Vec<_>>()
        .join(" ");
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = [".", ",", ":", ";"]
        .iter()
        .fold(t, |t, z| t.replace(&format!(" {z}"), z));
    let t = t.trim_matches([' ', ':', ';', ',', '–', '-']);
    if t.chars().count() < 3 || t.chars().count() > 320 {
        return None;
    }
    let mut c = t.chars();
    let erstes = c.next()?;
    Some(erstes.to_uppercase().chain(c).collect())
}

/// Abschrift für Schüler: ohne „[durchgestrichen]“ (das wissen sie selbst).
fn ohne_streichungen(s: &str) -> String {
    s.lines()
        .map(|z| {
            z.replace("[durchgestrichen]", "")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// Ergebniskasten oben: Notenpunkte und Note groß, BE und Prozent,
/// darunter ein Balken mit den BE je Aufgabe.
fn ergebnis_kasten(d: &mut Doc, ewh: &Erwartungshorizont, z: &KlausurZeile) {
    let (gross, klein) = match ewh.stufe {
        Stufe::Oberstufe => (
            z.punkte
                .map(|p| format!("{p} {}", if p == 1 { "Punkt" } else { "Punkte" }))
                .unwrap_or_else(|| "–".into()),
            z.note
                .as_ref()
                .map(|n| format!("Note {}", n.replace('-', "−")))
                .unwrap_or_default(),
        ),
        Stufe::Sek1 => (
            format!("Note {}", z.note.clone().unwrap_or_else(|| "–".into())),
            String::new(),
        ),
    };
    let mut links = vec![Run::f(gross).pt(22)];
    if !klein.is_empty() {
        links.push(Run::t("\n"));
        links.push(Run::t(klein).pt(12));
    }
    let rechts = vec![
        Run::f(format!(
            "{} von {} BE",
            be_text(z.summe),
            be_text(ewh.gesamt_be())
        ))
        .pt(14),
        Run::t("\n"),
        Run::t(format!(
            "{} der möglichen Bewertungseinheiten",
            prozent(z.prozent)
        ))
        .pt(10)
        .grau(),
    ];
    let b_links = 3600;
    d.tabelle(&Tabelle {
        breiten: vec![b_links, BREITE - b_links],
        zeilen: vec![vec![
            Zelle {
                runs: links,
                farbe: Some("F2F2F2".into()),
                ..Default::default()
            }
            .mitte(),
            Zelle {
                runs: rechts,
                ..Default::default()
            },
        ]],
        ..Default::default()
    });
    balken(d, ewh, z);
}

/// Balken aus Tabellenzellen: je Aufgabe ein Abschnitt, so breit wie ihre
/// BE, dunkel gefüllt bis zu den erreichten BE.
fn balken(d: &mut Doc, ewh: &Erwartungshorizont, z: &KlausurZeile) {
    let n = ewh.aufgaben.len();
    if n == 0 {
        return;
    }
    let luecke: u32 = 60;
    let platz = BREITE - luecke * (n as u32 - 1);
    let gesamt = ewh.gesamt_be().max(1e-9);
    // Mindestbreite, damit „1a“ und „2/2“ lesbar bleiben
    let min = (platz / n as u32).min(760) as f64;
    let roh: Vec<f64> = ewh
        .aufgaben
        .iter()
        .map(|a| (a.max_be / gesamt * platz as f64).max(min))
        .collect();
    let faktor = platz as f64 / roh.iter().sum::<f64>();
    let mut breiten = Vec::new();
    let mut kopf = Vec::new();
    let mut fuell = Vec::new();
    for (i, a) in ewh.aufgaben.iter().enumerate() {
        if i > 0 {
            breiten.push(luecke);
            kopf.push(Zelle::t(""));
            fuell.push(Zelle::t(""));
        }
        let w = (roh[i] * faktor).round() as u32;
        let erreicht = z.je_aufgabe.get(i).copied().unwrap_or(0.0);
        let anteil = if a.max_be > 0.0 {
            (erreicht / a.max_be).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let voll = (w as f64 * anteil).round() as u32;
        let mut teile = vec![];
        if voll > 0 {
            teile.push((voll, "404040"));
        }
        if w - voll > 0 {
            teile.push((w - voll, "D9D9D9"));
        }
        for (b, f) in &teile {
            breiten.push(*b);
            fuell.push(Zelle {
                runs: vec![Run::t(" ").pt(6)],
                farbe: Some((*f).into()),
                ..Default::default()
            });
        }
        kopf.push(
            Zelle {
                runs: vec![
                    Run::f(format!("{} ", a.nr)).pt(9),
                    Run::t(format!("{}/{}", be_text(erreicht), be_text(a.max_be)))
                        .pt(9)
                        .grau(),
                ],
                spannen: teile.len() as u32,
                ..Default::default()
            }
            .mitte(),
        );
    }
    d.absatz_mit(
        &[Run::f("Ihre BE je Aufgabe").pt(9).grau()],
        super::docx::Ausrichtung::Links,
        100,
        Some(20),
    );
    d.tabelle(&Tabelle {
        breiten,
        zeilen: vec![kopf, fuell],
        ohne_linien: true,
        eng: true,
        ..Default::default()
    });
}

/// Hinweis an den Schüler zu einem Element: Randbemerkung der Lehrkraft,
/// sonst die KI-Begründung, wenn die Lehrkraft den KI-Vorschlag
/// übernommen hat.
fn anmerkung(b: &BewertungZeile) -> String {
    let k = b.kommentar.trim();
    if !k.is_empty() {
        return k.to_string();
    }
    if b.ki_be.is_some() && b.ki_be == b.final_be {
        return b.begruendung.trim().to_string();
    }
    String::new()
}

/// Folgefehler laut KI-Begründung oder Randbemerkung.
fn ist_folgefehler(b: &BewertungZeile) -> bool {
    let k = b.kommentar.to_lowercase();
    let g = b.begruendung.trim_start().to_lowercase();
    k.contains("folgefehler") || (b.ki_be == b.final_be && g.starts_with("folgefehler"))
}

/// Zitat aus der Abschrift ohne doppelte Anführungszeichen.
fn zitat(beleg: &str) -> String {
    beleg
        .trim()
        .trim_matches(['"', '„', '“', '”', '\''])
        .trim()
        .to_string()
}

/// Schriftgrößen und Kürzungen des Korrekturbogens. Passt der Bogen nicht
/// auf 4 Seiten, wird er Stufe für Stufe kompakter.
#[derive(Debug, Clone, Copy)]
struct Stil {
    /// Text in den Einzelheiten (pt).
    text: u32,
    /// Kleine Beschriftungen wie „Ihre Antwort“ (pt).
    label: u32,
    /// Tabellen „Bewertung“ und Raster (pt).
    tabelle: u32,
    /// Längere Texte kürzen auf etwa so viele Zeichen × Faktor.
    kuerzen: Option<usize>,
    /// Aufgabenstellung und „So wäre es richtig“ zeigen (letzte Stufe: nein).
    voll: bool,
}

impl Stil {
    const STUFEN: [Stil; 6] = [
        Stil {
            text: 10,
            label: 9,
            tabelle: 11,
            kuerzen: None,
            voll: true,
        },
        Stil {
            text: 9,
            label: 8,
            tabelle: 10,
            kuerzen: None,
            voll: true,
        },
        Stil {
            text: 9,
            label: 8,
            tabelle: 10,
            kuerzen: Some(30),
            voll: true,
        },
        Stil {
            text: 8,
            label: 7,
            tabelle: 9,
            kuerzen: Some(16),
            voll: true,
        },
        Stil {
            text: 8,
            label: 7,
            tabelle: 9,
            kuerzen: Some(10),
            voll: true,
        },
        Stil {
            text: 8,
            label: 7,
            tabelle: 9,
            kuerzen: Some(10),
            voll: false,
        },
    ];

    /// Kürzt an einer Wortgrenze auf `kuerzen × faktor` Zeichen.
    fn kurz(&self, s: &str, faktor: usize) -> String {
        let Some(k) = self.kuerzen else {
            return s.to_string();
        };
        let max = k * faktor;
        if s.chars().count() <= max {
            return s.to_string();
        }
        let schnitt: String = s.chars().take(max).collect();
        let schnitt = match schnitt.rfind(char::is_whitespace) {
            Some(i) if i > max / 2 => schnitt[..i].to_string(),
            _ => schnitt,
        };
        format!("{} …", schnitt.trim_end_matches([',', ';', ':', ' ']))
    }
}

fn zelle_pt(mut z: Zelle, pt: u32) -> Zelle {
    for r in &mut z.runs {
        r.groesse = Some(pt * 2);
    }
    z
}

/// Je Aufgabe: was gelungen ist (✓) und je Bewertungselement mit
/// fehlenden BE, was erwartet war, was in der Antwort steht und was fehlt.
fn einzelheiten(
    d: &mut Doc,
    ewh: &Erwartungshorizont,
    bew: &[BewertungZeile],
    loesungen: bool,
    stil: Stil,
) {
    d.ueberschrift("Ihre Aufgaben im Einzelnen");
    let mut volle = Vec::new();
    let mut erste = true;
    for a in &ewh.aufgaben {
        let mut gelungen: Vec<Run> = Vec::new();
        let mut zeilen: Vec<Vec<Zelle>> = Vec::new();
        let mut erreicht = 0.0;
        let mut fehlt = false;
        for e in &a.elemente {
            let b = bew.iter().find(|b| b.element_id == e.id);
            let f = b.and_then(|b| b.final_be).unwrap_or(0.0);
            erreicht += f;
            let titel = voller_titel(e);
            if f + 1e-9 >= e.max_be {
                if !gelungen.is_empty() {
                    gelungen.push(Run::t("\n"));
                }
                gelungen.push(Run::f("✓ "));
                gelungen.push(Run::t(titel));
                if b.is_some_and(ist_folgefehler) {
                    gelungen.push(
                        Run::k(" – Folgefehler: Sie haben mit Ihrem eigenen Ergebnis richtig weitergearbeitet. Der Fehler wurde nur einmal abgezogen.")
                            .pt(stil.text),
                    );
                }
                continue;
            }
            fehlt = true;
            // Kopfzeile des Elements
            let mut kopf = vec![
                Run::f(format!("✗ {titel}")),
                Run::t(format!("   {} von {} BE", be_text(f), be_text(e.max_be)))
                    .pt(stil.text)
                    .grau(),
            ];
            if b.is_some_and(ist_folgefehler) {
                kopf.push(Run::k("   Folgefehler, nicht doppelt abgezogen").pt(stil.text));
            }
            zeilen.push(vec![Zelle {
                runs: kopf,
                farbe: Some("F2F2F2".into()),
                spannen: 2,
                ..Default::default()
            }]);
            // Erwartet | Ihre Antwort
            let beleg = stil.kurz(&b.map(|b| zitat(&b.beleg)).unwrap_or_default(), 6);
            let mut antwort = vec![Run::f("Ihre Antwort").pt(stil.label).grau(), Run::t("\n")];
            if beleg.is_empty() {
                antwort.push(
                    Run::k(if f > 0.0 {
                        "Teilweise erfüllt."
                    } else {
                        "Dazu steht in Ihrer Antwort nichts."
                    })
                    .pt(stil.text),
                );
            } else {
                antwort.push(Run::k(format!("„{beleg}“")).pt(stil.text));
            }
            if loesungen && stil.voll {
                let mut erwartet = vec![
                    Run::f("So wäre es richtig").pt(stil.label).grau(),
                    Run::t("\n"),
                ];
                if e.text.trim().is_empty() {
                    erwartet.push(Run::k(titel.clone()).pt(stil.text));
                } else {
                    erwartet.extend(
                        md_runs(&stil.kurz(&e.text, 10))
                            .into_iter()
                            .map(|r| r.pt(stil.text)),
                    );
                }
                zeilen.push(vec![
                    Zelle {
                        runs: erwartet,
                        ..Default::default()
                    },
                    Zelle {
                        runs: antwort,
                        ..Default::default()
                    },
                ]);
            } else {
                zeilen.push(vec![Zelle {
                    runs: antwort,
                    spannen: 2,
                    ..Default::default()
                }]);
            }
            // Was fehlt
            let hinweis = stil.kurz(&b.map(anmerkung).unwrap_or_default(), 8);
            if !hinweis.is_empty() {
                zeilen.push(vec![Zelle {
                    runs: vec![
                        Run::f("Was fehlt oder falsch ist: ").pt(stil.text),
                        Run::t(hinweis).pt(stil.text),
                    ],
                    spannen: 2,
                    ..Default::default()
                }]);
            }
        }
        if !fehlt {
            volle.push(a.nr.clone());
            continue;
        }
        if erste {
            d.absatz_mit_naechstem(&[Run::k(
                "Bei jeder Aufgabe sehen Sie, was gelungen ist (✓) und wo BE fehlen (✗): was erwartet war, was Sie geschrieben haben und was gefehlt hat oder falsch war.",
            )
            .pt(stil.text)]);
            erste = false;
        }
        d.ueberschrift(&format!(
            "Aufgabe {} · {} von {} BE",
            a.nr,
            be_text(erreicht.min(a.max_be)),
            be_text(a.max_be)
        ));
        // Aufgabenstellung, damit klar ist, worauf sich „A“, „B“ usw. beziehen
        if stil.voll && !a.text.trim().is_empty() {
            let mut runs = vec![Run::f("Aufgabe: ").pt(stil.text).grau()];
            runs.extend(
                md_runs(&stil.kurz(a.text.trim(), 15))
                    .into_iter()
                    .map(|r| r.pt(stil.text).grau()),
            );
            d.bloecke.push(super::docx::Block::Absatz {
                runs,
                ausrichtung: super::docx::Ausrichtung::Links,
                vor: 0,
                nach: Some(80),
                mit_naechstem: true,
            });
        }
        if !gelungen.is_empty() {
            zeilen.insert(
                0,
                vec![Zelle {
                    runs: gelungen,
                    spannen: 2,
                    ..Default::default()
                }],
            );
        }
        d.tabelle(&Tabelle {
            breiten: vec![BREITE / 2, BREITE - BREITE / 2],
            zeilen,
            ..Default::default()
        });
    }
    if !volle.is_empty() {
        let liste = volle.join(", ");
        d.absatz_mit(
            &[
                Run::f("✓ Volle BE: "),
                Run::t(format!(
                    "{} {liste}",
                    if volle.len() == 1 {
                        "Aufgabe"
                    } else {
                        "Aufgaben"
                    }
                )),
            ],
            super::docx::Ausrichtung::Links,
            120,
            None,
        );
    }
}

/// Notenschlüssel klein als Fußzeile.
fn notenschluessel_fuss(d: &mut Doc, ewh: &Erwartungshorizont) {
    let s = ewh.notenschluessel_oder_berechnet();
    let teile: Vec<String> = s
        .stufen
        .iter()
        .map(|st| match st.punkte {
            Some(p) => format!("{p} ab {}", be_text(st.ab_be)),
            None => format!("{} ab {}", st.note, be_text(st.ab_be)),
        })
        .collect();
    let art = match ewh.stufe {
        Stufe::Oberstufe => "Notenschlüssel (Punkte ab BE): ",
        Stufe::Sek1 => "Notenschlüssel (Note ab BE): ",
    };
    d.absatz_mit(
        &[
            Run::f(art).pt(8).grau(),
            Run::t(teile.join(" · ")).pt(8).grau(),
        ],
        super::docx::Ausrichtung::Links,
        100,
        Some(0),
    );
}

/// Tabelle „Bewertung“ und ausgefüllte Bewertungsraster.
fn bewertung_und_raster(
    d: &mut Doc,
    ewh: &Erwartungshorizont,
    bew: &[BewertungZeile],
    z: &KlausurZeile,
    loesungen: bool,
    stil: Stil,
) {
    d.ueberschrift("Bewertung");
    let b_auf = 1150;
    let b_be = 1350;
    let mut zeilen = Vec::new();
    for (ai, a) in ewh.aufgaben.iter().enumerate() {
        let mut gruende = Vec::new();
        for e in &a.elemente {
            let b = bew.iter().find(|b| b.element_id == e.id);
            let f = b.and_then(|b| b.final_be).unwrap_or(0.0);
            let kommentar = b.map(|b| b.kommentar.trim()).unwrap_or("");
            let titel = voller_titel(e);
            if f + 1e-9 < e.max_be {
                let mut s = format!("{titel}: {} von {} BE", be_text(f), be_text(e.max_be));
                if loesungen {
                    // Einzelheiten stehen ausführlich unter „Ihre Aufgaben im Einzelnen“
                } else if !kommentar.is_empty() {
                    s.push_str(&format!(" – {kommentar}"));
                } else if let Some(b) =
                    b.filter(|b| b.ki_be == Some(f) && !b.begruendung.trim().is_empty())
                {
                    s.push_str(&format!(" – {}", b.begruendung.trim()));
                }
                gruende.push(s);
            } else if !kommentar.is_empty() && !loesungen {
                gruende.push(format!("{titel}: {kommentar}"));
            }
        }
        let text = if gruende.is_empty() {
            "✓ vollständig".to_string()
        } else {
            gruende.join("\n")
        };
        zeilen.push(
            [
                Zelle::t(a.nr.clone()).mitte(),
                Zelle::t(be_text(a.max_be)).mitte(),
                Zelle::f(be_text(z.je_aufgabe[ai])).mitte(),
                Zelle::t(text),
            ]
            .map(|z| zelle_pt(z, stil.tabelle))
            .to_vec(),
        );
    }
    zeilen.push(vec![
        Zelle::f("Σ").mitte(),
        Zelle::f(be_text(ewh.gesamt_be())).mitte(),
        Zelle::f(be_text(z.summe)).mitte(),
        Zelle::t(""),
    ]);
    d.tabelle(&Tabelle {
        breiten: vec![b_auf, b_be, b_be, BREITE - b_auf - 2 * b_be],
        kopf: vec![
            Zelle::t("Aufgabe"),
            Zelle::t("max. BE"),
            Zelle::t("erreichte BE"),
            Zelle::t(if loesungen {
                "Punkte fehlen bei"
            } else {
                "Kurzbegründung"
            }),
        ],
        zeilen,
        ..Default::default()
    });

    // Ausgefülltes Bewertungsraster
    for a in ewh
        .aufgaben
        .iter()
        .filter(|a| a.hat_raster || a.elemente.iter().any(|e| e.art == ElementArt::Raster))
    {
        d.ueberschrift(&format!("Bewertungsraster Aufgabe {}", a.nr));
        let zeilen = a
            .elemente
            .iter()
            .map(|e| {
                let f = bew
                    .iter()
                    .find(|b| b.element_id == e.id)
                    .and_then(|b| b.final_be)
                    .unwrap_or(0.0);
                [
                    Zelle::t(voller_titel(e)),
                    Zelle::t(be_text(e.max_be)).mitte(),
                    Zelle::f(be_text(f)).mitte(),
                ]
                .map(|z| zelle_pt(z, stil.tabelle))
                .to_vec()
            })
            .collect();
        d.tabelle(&Tabelle {
            breiten: vec![BREITE - 2 * b_be, b_be, b_be],
            kopf: vec![
                Zelle::t("Kriterium"),
                Zelle::t("max. BE"),
                Zelle::t("erreicht"),
            ],
            zeilen,
            ..Default::default()
        });
    }
}

/// Seiten je Korrekturbogen: Jeder Bogen hat genau so viele Seiten (mit
/// Leerseiten aufgefüllt), damit alle Bögen am Stück gedruckt werden können.
pub const BOGEN_SEITEN: usize = 4;

/// Korrekturbogen mit fester Seitenaufteilung auf genau 4 Seiten. Passt der
/// Inhalt nicht, wird er kompakter gesetzt und lange Texte gekürzt.
pub fn korrekturbogen(
    p: &Projekt,
    ewh: &Erwartungshorizont,
    meta: &ProjektMeta,
    kid: &str,
    label: &str,
    loesungen: bool,
) -> Result<Doc> {
    let mut letzter = None;
    for stil in Stil::STUFEN {
        let mut d = korrekturbogen_mit(p, ewh, meta, kid, label, loesungen, stil)?;
        let n = super::seiten::fest_aufteilen(&mut d, BOGEN_SEITEN);
        if n <= BOGEN_SEITEN {
            return Ok(d);
        }
        letzter = Some(d);
    }
    // Auch kompakt zu lang: auf 8 Seiten aufgefüllt
    Ok(letzter.expect("mindestens eine Stufe"))
}

#[allow(clippy::too_many_arguments)]
fn korrekturbogen_mit(
    p: &Projekt,
    ewh: &Erwartungshorizont,
    meta: &ProjektMeta,
    kid: &str,
    label: &str,
    loesungen: bool,
    stil: Stil,
) -> Result<Doc> {
    let k = p.klausur(kid)?;
    let bew = p.bewertungen(kid)?;
    let z = statistik::zeile(ewh, kid, &k.bezeichnung, &bew);
    let mut d = Doc::neu();
    kopf(
        &mut d,
        ewh,
        meta,
        &titel_mit(ewh, "Korrekturbogen"),
        label,
        Some(&k.bezeichnung),
    );

    ergebnis_kasten(&mut d, ewh, &z);

    bewertung_und_raster(&mut d, ewh, &bew, &z, loesungen, stil);

    einzelheiten(&mut d, ewh, &bew, loesungen, stil);

    // Gesamtrückmeldung: Stärken und Tipps für die nächste Klausur
    if let Some(f) = p.feedback(kid)?.filter(|f| !f.text.trim().is_empty()) {
        d.ueberschrift("Gesamtrückmeldung");
        d.absatz(&md_runs(f.text.trim()));
    }

    // Platz für die Unterschrift der Lehrkraft
    // Unterschrift und Notenschlüssel bleiben zusammen
    d.bloecke.push(super::docx::Block::Absatz {
        runs: vec![Run::t(
            "Datum, Unterschrift: ________________________________",
        )],
        ausrichtung: super::docx::Ausrichtung::Rechts,
        vor: 300,
        nach: None,
        mit_naechstem: true,
    });
    notenschluessel_fuss(&mut d, ewh);
    Ok(d)
}

/// Ausführliche Auswertung einer Klausur für das PDF je Schüler: kurz und
/// schülergerecht. Oben Ergebnis und Gesamtrückmeldung, dann je Aufgabe
/// der Text des Schülers und je Element mit fehlenden BE ein kleiner Kasten:
/// Ihre Antwort, was fehlt oder falsch ist und, wenn kurz genug, wie es
/// richtig wäre. Aufgaben mit vollen BE stehen nur als eine Zeile da.
/// Keine AFB, keine Hinweise an die Lehrkraft, keine doppelten Tabellen.
pub fn auswertung_schueler(
    p: &Projekt,
    ewh: &Erwartungshorizont,
    meta: &ProjektMeta,
    kid: &str,
    label: &str,
    hand: bool,
) -> Result<Doc> {
    let k = p.klausur(kid)?;
    let bew = p.bewertungen(kid)?;
    let abschriften = p.abschriften(kid)?;
    let z = statistik::zeile(ewh, kid, &k.bezeichnung, &bew);
    let mut d = Doc::neu();
    d.exakt = true;
    kopf(
        &mut d,
        ewh,
        meta,
        &titel_mit(ewh, "Auswertung"),
        label,
        Some(&k.bezeichnung),
    );
    ergebnis_kasten(&mut d, ewh, &z);
    if let Some(f) = p.feedback(kid)?.filter(|f| !f.text.trim().is_empty()) {
        d.ueberschrift("Gesamtrückmeldung");
        d.absatz(&md_runs(f.text.trim()));
    }
    aufgaben_schueler(&mut d, ewh, &bew, &abschriften, hand);
    notenschluessel_fuss(&mut d, ewh);
    Ok(d)
}

/// Schriftgrößen der ausführlichen Auswertung (pt).
const PDF_TEXT: u32 = 10;
const PDF_KLEIN: u32 = 9;

fn aufgaben_schueler(
    d: &mut Doc,
    ewh: &Erwartungshorizont,
    bew: &[BewertungZeile],
    abschriften: &[AbschriftZeile],
    hand: bool,
) {
    use super::docx::{Ausrichtung, Block};
    use super::haken::{self, Marke, GRUEN, ROT};
    let h = |r: Run| if hand { r.hand() } else { r };
    let farbig = |r: Run, f: &str| Run {
        farbe: Some(f.to_string()),
        ..r
    };
    d.ueberschrift("Ihre Aufgaben im Einzelnen");
    d.absatz(&[
        Run::k("Ihre Antworten sind wie bei einer Korrektur mit Rotstift markiert: ").pt(PDF_KLEIN).grau(),
        farbig(Run::f("✓").pt(PDF_KLEIN), GRUEN),
        Run::k(" mit BE steht hinter richtigen Stellen, ").pt(PDF_KLEIN).grau(),
        farbig(Run::f("✗").pt(PDF_KLEIN), ROT),
        Run::k(" und ").pt(PDF_KLEIN).grau(),
        farbig(Run::k("rote Schrift").pt(PDF_KLEIN), ROT),
        Run::k(" zeigen, wo BE fehlen, mit kurzer Begründung. Darunter steht, wo es kurz geht, wie es richtig wäre.").pt(PDF_KLEIN).grau(),
    ]);
    for a in &ewh.aufgaben {
        let mut erreicht = 0.0;
        let mut alle_voll = true;
        let mut folgefehler = false;
        // (Element, Bewertung, finale BE, voller Titel, voll?)
        let mut infos = Vec::new();
        for e in &a.elemente {
            let b = bew.iter().find(|b| b.element_id == e.id);
            let f = b.and_then(|b| b.final_be).unwrap_or(0.0);
            erreicht += f;
            let voll = f + 1e-9 >= e.max_be;
            alle_voll &= voll;
            if voll {
                folgefehler |= b.is_some_and(ist_folgefehler);
            }
            infos.push((e, b, f, voller_titel(e), voll));
        }
        let erreicht = erreicht.min(a.max_be);
        if alle_voll {
            // Volle BE: eine Zeile, ohne Text und Aufgabenstellung
            let mut runs = vec![
                Run::f(format!(
                    "Aufgabe {} · {} von {} BE",
                    a.nr,
                    be_text(erreicht),
                    be_text(a.max_be)
                )),
                farbig(Run::f("   ✓ alles richtig").pt(PDF_KLEIN), GRUEN),
            ];
            if folgefehler {
                runs.push(
                    Run::k(" (Folgefehler: Sie haben mit Ihrem eigenen Ergebnis richtig weitergearbeitet.)")
                        .pt(PDF_KLEIN),
                );
            }
            d.absatz_mit(&runs, Ausrichtung::Links, 200, Some(40));
            continue;
        }
        d.ueberschrift(&format!(
            "Aufgabe {} · {} von {} BE",
            a.nr,
            be_text(erreicht),
            be_text(a.max_be)
        ));
        if !a.text.trim().is_empty() {
            let mut runs = vec![Run::f("Aufgabe: ").pt(PDF_KLEIN).grau()];
            runs.extend(
                md_runs(a.text.trim())
                    .into_iter()
                    .map(|r| r.pt(PDF_KLEIN).grau()),
            );
            d.bloecke.push(Block::Absatz {
                runs,
                ausrichtung: Ausrichtung::Links,
                vor: 0,
                nach: Some(80),
                mit_naechstem: true,
            });
        }
        let text = abschriften
            .iter()
            .filter(|x| x.aufgabe == a.nr)
            .map(|x| ohne_streichungen(&x.text))
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        // Haken und Kreuze an den zitierten Stellen
        let mut marken: Vec<Marke> = Vec::new();
        // je Element: Stelle im Text gefunden? Begründung gekürzt?
        let mut gefunden = vec![false; infos.len()];
        let mut gekuerzt = vec![false; infos.len()];
        for (i, (e, b, f, _, _)) in infos.iter().enumerate() {
            let beleg = ohne_streichungen(&b.map(|b| zitat(&b.beleg)).unwrap_or_default());
            let (voll, haken, zeichen, grund, kurz) = haken_zu(e, *b, *f);
            gekuerzt[i] = kurz;
            // Je BE ein Haken an der Stelle, die sie gebracht hat
            let symbole: Vec<char> = haken.chars().collect();
            let mut gesetzt = 0;
            let mut letzte: Option<usize> = None;
            for t in b.map(|b| b.treffer.as_slice()).unwrap_or(&[]) {
                if gesetzt >= symbole.len() {
                    break;
                }
                let t = ohne_streichungen(&zitat(t));
                if let Some((start, ende)) = haken::stelle_finden(&text, &t) {
                    marken.push(Marke {
                        start,
                        ende,
                        voll: true,
                        haken: symbole[gesetzt].to_string(),
                        zeichen: String::new(),
                        grund: String::new(),
                    });
                    letzte = Some(marken.len() - 1);
                    gesetzt += 1;
                }
            }
            let rest: String = symbole[gesetzt..].iter().collect();
            match haken::stelle_finden(&text, &beleg) {
                // Fehler (oder noch nicht verteilte Haken) an der zitierten Stelle
                Some((start, ende)) if !voll || gesetzt == 0 || !rest.is_empty() => {
                    gefunden[i] = true;
                    marken.push(Marke {
                        start,
                        ende,
                        voll,
                        haken: rest,
                        zeichen,
                        grund,
                    });
                }
                // Volle BE, alle Haken verteilt: BE hinter den letzten Haken
                _ if voll && gesetzt > 0 => {
                    gefunden[i] = true;
                    if let Some(m) = letzte.and_then(|l| marken.get_mut(l)) {
                        m.haken.push_str(&rest);
                        m.zeichen = zeichen;
                    }
                }
                _ => {}
            }
        }
        d.bloecke.push(Block::Absatz {
            runs: vec![Run::f("Ihr Text").pt(PDF_KLEIN).grau()],
            ausrichtung: Ausrichtung::Links,
            vor: 40,
            nach: Some(20),
            mit_naechstem: true,
        });
        if text.is_empty() {
            d.absatz(&[Run::k("Zu dieser Aufgabe liegt kein Text vor.").pt(PDF_KLEIN)]);
        } else {
            // Grau hinterlegt: grenzt den eigenen Text von der Bewertung ab.
            // Eine Zeile je Absatz, damit lange Texte zwischen den Absätzen
            // auf die nächste Seite umbrechen können.
            let zeilen = haken::markierte_absaetze(&text, &marken, PDF_KLEIN, hand)
                .into_iter()
                .map(|runs| {
                    vec![Zelle {
                        runs,
                        farbe: Some("F7F7F7".into()),
                        ..Default::default()
                    }]
                })
                .collect();
            d.tabelle(&Tabelle {
                breiten: vec![BREITE],
                zeilen,
                ohne_linien: true,
                ..Default::default()
            });
        }
        // Elemente ohne Stelle im Text: richtige in einer grünen Zeile,
        // fehlende je eine rote Zeile mit Begründung.
        let gelungen: Vec<&str> = infos
            .iter()
            .zip(&gefunden)
            .filter(|((.., voll), g)| *voll && !**g)
            .map(|((_, _, _, t, _), _)| t.as_str())
            .collect();
        let mut zeilen_unten: Vec<Vec<Run>> = Vec::new();
        if !gelungen.is_empty() {
            let mut runs = vec![
                farbig(Run::f("✓ Gelungen: ").pt(PDF_KLEIN), GRUEN),
                Run::t(gelungen.join(" · ")).pt(PDF_KLEIN),
            ];
            if folgefehler {
                runs.push(
                    Run::k(" (Folgefehler: Sie haben mit Ihrem eigenen Ergebnis richtig weitergearbeitet, der Fehler wurde nur einmal abgezogen.)")
                        .pt(PDF_KLEIN),
                );
            }
            zeilen_unten.push(runs);
        }
        for (i, (e, b, f, titel, voll)) in infos.iter().enumerate() {
            if *voll || gefunden[i] {
                continue;
            }
            let (_, _, zeichen, grund, _) = haken_zu(e, *b, *f);
            let runs_kopf = farbig(
                h(Run::f(format!("✗ {titel} · {}", &zeichen["✗ ".len()..])).pt(PDF_KLEIN)),
                ROT,
            );
            let mut runs = vec![runs_kopf];
            let grund = if grund.is_empty() && *f == 0.0 {
                "Dazu steht in Ihrer Antwort nichts.".to_string()
            } else {
                grund
            };
            if !grund.is_empty() {
                runs.push(farbig(h(Run::t(format!(": {grund}")).pt(PDF_KLEIN)), ROT));
            }
            zeilen_unten.push(runs);
        }
        let n = zeilen_unten.len();
        for (j, runs) in zeilen_unten.into_iter().enumerate() {
            d.bloecke.push(Block::Absatz {
                runs,
                ausrichtung: Ausrichtung::Links,
                vor: if j == 0 { 80 } else { 0 },
                nach: Some(if j + 1 == n { 60 } else { 20 }),
                mit_naechstem: true,
            });
        }
        // Kästen nur, wo es mehr zu sagen gibt als am Text steht: die
        // erwartete Lösung, eine gekürzte Begründung oder eine Antwort,
        // die im Text nicht gefunden wurde.
        for (i, (e, b, f, titel, voll)) in infos.iter().enumerate() {
            if *voll {
                continue;
            }
            let beleg_da = b.is_some_and(|b| !zitat(&b.beleg).is_empty());
            let antwort_zeigen = !gefunden[i] && beleg_da;
            if let Some(t) = fehler_kasten(e, *b, *f, titel, antwort_zeigen, gekuerzt[i], hand) {
                d.tabelle(&t);
            }
        }
    }
}

/// Kasten zu einem Element mit fehlenden BE. Mit `antwort_zeigen`: „Ihre
/// Antwort“ neben „Was fehlt oder falsch ist“, darunter wenn kurz genug „So
/// wäre es richtig“. Ohne (die Stelle ist im Text schon rot markiert): nur
/// die volle Begründung (wenn `hinweis_zeigen`) und die Lösung. `None`, wenn
/// nichts zu zeigen bleibt.
fn fehler_kasten(
    e: &Element,
    b: Option<&BewertungZeile>,
    f: f64,
    titel: &str,
    antwort_zeigen: bool,
    hinweis_zeigen: bool,
    hand: bool,
) -> Option<Tabelle> {
    use super::haken::ROT;
    let mut kopf = vec![
        Run {
            farbe: Some(ROT.into()),
            ..Run::f(format!("✗ {titel}")).pt(PDF_TEXT)
        },
        Run::t(format!("   {} von {} BE", be_text(f), be_text(e.max_be)))
            .pt(PDF_KLEIN)
            .grau(),
    ];
    if b.is_some_and(ist_folgefehler) {
        kopf.push(Run::k("   Folgefehler, nicht doppelt abgezogen").pt(PDF_KLEIN));
    }
    let kopfzeile = |spannen: u32| {
        vec![Zelle {
            runs: kopf.clone(),
            farbe: Some("F2F2F2".into()),
            spannen,
            ..Default::default()
        }]
    };
    let hinweis = b.map(anmerkung).unwrap_or_default();
    let loesung = loesung_kurz(e, titel);
    let richtig = |text: String| -> Vec<Run> {
        let mut v = vec![
            Run::f("So wäre es richtig").pt(PDF_KLEIN - 1).grau(),
            Run::t("\n"),
        ];
        v.extend(md_runs(&text).into_iter().map(|r| r.pt(PDF_KLEIN)));
        v
    };
    let was_fehlt = |text: &str| -> Vec<Run> {
        let mut v = vec![
            Run::f("Was fehlt oder falsch ist").pt(PDF_KLEIN - 1).grau(),
            Run::t("\n"),
        ];
        v.extend(md_runs(text).into_iter().map(|r| {
            let r = r.pt(PDF_KLEIN);
            if hand {
                Run {
                    farbe: Some(ROT.into()),
                    ..r.hand()
                }
            } else {
                r
            }
        }));
        v
    };
    if !antwort_zeigen {
        let mut zeilen = vec![kopfzeile(1)];
        if hinweis_zeigen && !hinweis.is_empty() {
            zeilen.push(vec![Zelle {
                runs: was_fehlt(&hinweis),
                ..Default::default()
            }]);
        }
        if let Some(l) = loesung {
            zeilen.push(vec![Zelle {
                runs: richtig(l),
                ..Default::default()
            }]);
        }
        if zeilen.len() == 1 {
            return None;
        }
        return Some(Tabelle {
            breiten: vec![BREITE],
            zeilen,
            ..Default::default()
        });
    }
    let mut zeilen = vec![kopfzeile(2)];
    let beleg = ohne_streichungen(&b.map(|b| zitat(&b.beleg)).unwrap_or_default());
    let antwort = vec![
        Run::f("Ihre Antwort").pt(PDF_KLEIN - 1).grau(),
        Run::t("\n"),
        Run::k(format!("„{beleg}“")).pt(PDF_KLEIN),
    ];
    let rechts = if !hinweis.is_empty() {
        was_fehlt(&hinweis)
    } else {
        richtig(loesung.clone().unwrap_or_else(|| titel.to_string()))
    };
    zeilen.push(vec![
        Zelle {
            runs: antwort,
            ..Default::default()
        },
        Zelle {
            runs: rechts,
            ..Default::default()
        },
    ]);
    if let Some(l) = loesung.filter(|_| !hinweis.is_empty()) {
        zeilen.push(vec![Zelle {
            runs: richtig(l),
            spannen: 2,
            ..Default::default()
        }]);
    }
    Some(Tabelle {
        breiten: vec![BREITE / 2, BREITE - BREITE / 2],
        zeilen,
        ..Default::default()
    })
}

/// Zeichen und kurze Begründung zu einem Element, wie sie am Text bzw. am
/// Scan stehen: (voll?, grüne Haken – einer je erreichter BE –, Text wie
/// „2 BE“ bzw. „✗ 1 von 2 BE“, Begründung, gekürzt?).
fn haken_zu(
    e: &Element,
    b: Option<&BewertungZeile>,
    f: f64,
) -> (bool, String, String, String, bool) {
    let voll = f + 1e-9 >= e.max_be;
    let haken = super::haken::haken_fuer(f.min(e.max_be));
    if voll {
        let ff = if b.is_some_and(ist_folgefehler) {
            " (Folgefehler)"
        } else {
            ""
        };
        return (
            voll,
            haken,
            format!("{} BE{ff}", be_text(e.max_be)),
            String::new(),
            false,
        );
    }
    let hinweis = b.map(anmerkung).unwrap_or_default();
    let (grund, gekuerzt) = super::haken::kurz(&hinweis, 14);
    (
        voll,
        haken,
        format!("✗ {} von {} BE", be_text(f), be_text(e.max_be)),
        grund,
        gekuerzt,
    )
}

/// Korrektur auf dem Scan: die eingescannten Seiten einer Klausur mit
/// grünen Haken und roten Kreuzen samt BE und kurzer Begründung an den
/// Stellen, die das Lese-Modell gefunden hat (siehe `ki::verorten`).
/// Bewertungen ohne gefundene Stelle stehen auf einer Seite am Ende.
/// Gibt die PDF und die Zahl der Elemente ohne Stelle zurück.
pub fn scan_korrektur(
    p: &Projekt,
    ewh: &Erwartungshorizont,
    kid: &str,
    label: &str,
    hand: bool,
) -> Result<(Vec<u8>, usize)> {
    use super::haken::{GRUEN, ROT};
    use super::pdf::{ScanMarke, ScanSeite};
    let k = p.klausur(kid)?;
    let bew = p.bewertungen(kid)?;
    let vort = p.verortungen(kid)?;
    let z = statistik::zeile(ewh, kid, &k.bezeichnung, &bew);
    let mut seiten: Vec<ScanSeite> = Vec::new();
    for s in &k.seiten {
        let roh = std::fs::read(p.seitenbild(&s.id)?)?;
        let g = image::load_from_memory(&roh)
            .map_err(|e| Error::Ungueltig(format!("Seitenbild nicht lesbar: {e}")))?
            .to_luma8();
        // Für die PDF genügen 2000 px an der langen Kante
        let (w, h) = g.dimensions();
        let f = 2000.0 / w.max(h) as f64;
        let g = if f < 1.0 {
            image::imageops::resize(
                &g,
                ((w as f64 * f) as u32).max(1),
                ((h as f64 * f) as u32).max(1),
                image::imageops::FilterType::CatmullRom,
            )
        } else {
            g
        };
        seiten.push(ScanSeite {
            breite_px: g.width(),
            hoehe_px: g.height(),
            jpeg: crate::scans::jpeg_bytes(&g)?,
            marken: Vec::new(),
        });
    }
    let mut rest: Vec<Vec<Run>> = Vec::new();
    let farbig = |r: Run, f: &str| Run {
        farbe: Some(f.to_string()),
        ..r
    };
    let h = |r: Run| if hand { r.hand() } else { r };
    let mut ohne = 0;
    for a in &ewh.aufgaben {
        for e in &a.elemente {
            let b = bew.iter().find(|b| b.element_id == e.id);
            let f = b.and_then(|b| b.final_be).unwrap_or(0.0);
            let (voll, haken, zeichen, grund, _) = haken_zu(e, b, f);
            // Gespeicherte Stelle eines Zitats: (Seitenindex, Rahmen)
            let finde = |z: &str| -> Option<(usize, [f64; 6])> {
                let z = zitat(z);
                if z.is_empty() {
                    return None;
                }
                let v = vort
                    .iter()
                    .find(|v| v.element_id == e.id && v.beleg == z && v.seite_id.is_some())?;
                let i = k
                    .seiten
                    .iter()
                    .position(|s| Some(&s.id) == v.seite_id.as_ref())?;
                Some((i, [v.y0, v.x0, v.y1, v.x1, v.ey, v.ex]))
            };
            let marke = |r: [f64; 6], voll: bool, haken: String| ScanMarke {
                y0: r[0],
                x0: r[1],
                y1: r[2],
                x1: r[3],
                ey: r[4],
                ex: r[5],
                voll,
                haken,
                zeichen: String::new(),
                rand_haken: String::new(),
                aufgabe: a.nr.clone(),
                grund: String::new(),
            };
            // Je BE ein Haken an der Stelle, die sie gebracht hat
            let symbole: Vec<char> = haken.chars().collect();
            let mut gesetzt = 0;
            let mut letzte: Option<(usize, usize)> = None;
            for t in b.map(|b| b.treffer.as_slice()).unwrap_or(&[]) {
                if gesetzt >= symbole.len() {
                    break;
                }
                if let Some((i, r)) = finde(t) {
                    seiten[i]
                        .marken
                        .push(marke(r, true, symbole[gesetzt].to_string()));
                    letzte = Some((i, seiten[i].marken.len() - 1));
                    gesetzt += 1;
                }
            }
            let rest_haken: String = symbole[gesetzt..].iter().collect();
            match b.and_then(|b| finde(&b.beleg)) {
                Some((i, r)) if !voll || gesetzt == 0 || !rest_haken.is_empty() => {
                    let mut m = marke(r, voll, rest_haken);
                    m.zeichen = zeichen;
                    m.rand_haken = haken.clone();
                    m.grund = grund;
                    seiten[i].marken.push(m);
                    continue;
                }
                _ if voll && gesetzt > 0 => {
                    if let Some((i, j)) = letzte {
                        let m = &mut seiten[i].marken[j];
                        m.haken.push_str(&rest_haken);
                        m.zeichen = zeichen;
                        m.rand_haken = haken.clone();
                    }
                    continue;
                }
                _ => {}
            }
            ohne += 1;
            let titel = voller_titel(e);
            let mut runs = vec![farbig(
                Run::f(format!("Aufgabe {} · {titel}: ", a.nr)).pt(9),
                if voll { GRUEN } else { ROT },
            )];
            if !haken.is_empty() {
                runs.push(farbig(Run::f(format!("{haken} ")).pt(9), GRUEN));
            }
            runs.push(farbig(
                h(Run::f(zeichen).pt(9)),
                if voll { GRUEN } else { ROT },
            ));
            let grund = if !voll && grund.is_empty() && f == 0.0 {
                "Dazu steht in Ihrer Antwort nichts.".to_string()
            } else {
                grund
            };
            if !grund.is_empty() {
                runs.push(farbig(h(Run::t(format!(": {grund}")).pt(9)), ROT));
            }
            rest.push(runs);
        }
    }
    let ergebnis = match ewh.stufe {
        Stufe::Oberstufe => z
            .punkte
            .map(|p| format!(" · {p} {}", if p == 1 { "Punkt" } else { "Punkte" }))
            .unwrap_or_default(),
        Stufe::Sek1 => z
            .note
            .as_ref()
            .map(|n| format!(" · Note {n}"))
            .unwrap_or_default(),
    };
    let kopf = vec![
        Run::f(format!("{label}: {}", k.bezeichnung)).pt(10),
        Run::t(format!(
            "   {} von {} BE{ergebnis}",
            be_text(z.summe),
            be_text(ewh.gesamt_be())
        ))
        .pt(10),
        farbig(Run::t("   ✓ richtig  ").pt(9), GRUEN),
        farbig(Run::t("✗ BE fehlen, mit Begründung").pt(9), ROT),
    ];
    Ok((
        super::pdf::scan_mit_haken(&kopf, &seiten, &rest, hand)?,
        ohne,
    ))
}

/// Feedback als eigene kurze Datei zum Beilegen.
pub fn feedback_doc(
    p: &Projekt,
    ewh: &Erwartungshorizont,
    meta: &ProjektMeta,
    kid: &str,
    label: &str,
) -> Result<Option<Doc>> {
    let Some(f) = p.feedback(kid)?.filter(|f| !f.text.trim().is_empty()) else {
        return Ok(None);
    };
    let k = p.klausur(kid)?;
    let mut d = Doc::neu();
    kopf(
        &mut d,
        ewh,
        meta,
        &titel_mit(ewh, "Rückmeldung"),
        label,
        Some(&k.bezeichnung),
    );
    d.leer();
    d.absatz(&md_runs(f.text.trim()));
    Ok(Some(d))
}

fn quoten_tabelle(d: &mut Doc, titel: &str, q: &[Quote]) {
    let zeilen = q
        .iter()
        .map(|q| {
            vec![
                Zelle::t(match &q.zusatz {
                    Some(z) => format!("{} ({z})", q.name),
                    None => q.name.clone(),
                }),
                Zelle::t(zahl(q.erreicht)).mitte(),
                Zelle::t(zahl(q.moeglich)).mitte(),
                Zelle::f(prozent(q.quote)).mitte(),
            ]
        })
        .collect();
    d.tabelle(&Tabelle {
        breiten: vec![BREITE - 3 * 1300, 1300, 1300, 1300],
        kopf: vec![
            Zelle::t(titel),
            Zelle::t("erreicht"),
            Zelle::t("möglich"),
            Zelle::t("Quote"),
        ],
        zeilen,
        ..Default::default()
    });
}

fn wert_text(st: &Statistik, v: Option<f64>) -> String {
    match v {
        None => "–".into(),
        Some(v) => match st.stufe {
            Stufe::Oberstufe => format!("{} NP", zahl(v)),
            Stufe::Sek1 => zahl(v),
        },
    }
}

/// Klassenstatistik als Word-Datei.
pub fn statistik_doc(ewh: &Erwartungshorizont, meta: &ProjektMeta, st: &Statistik) -> Doc {
    let mut d = Doc::neu();
    kopf(&mut d, ewh, meta, &titel_mit(ewh, "Statistik"), "", None);
    if !st.nicht_freigegeben.is_empty() {
        let n = st.nicht_freigegeben.len();
        d.absatz(&[
            Run::f("Hinweis: "),
            Run::t(format!(
                "{n} {} noch nicht freigegeben und daher nicht ausgewertet.",
                if n == 1 {
                    "Klausur ist"
                } else {
                    "Klausuren sind"
                }
            )),
        ]);
    }

    d.ueberschrift("Überblick");
    let mut zeilen = vec![
        vec![
            Zelle::t("Ausgewertete Klausuren"),
            Zelle::f(st.anzahl.to_string()),
        ],
        vec![
            Zelle::t("Durchschnitt"),
            Zelle::f(wert_text(st, st.durchschnitt)),
        ],
        vec![Zelle::t("Median"), Zelle::f(wert_text(st, st.median))],
        vec![
            Zelle::t("Spannweite"),
            Zelle::f(format!(
                "{} bis {}",
                wert_text(st, st.minimum),
                wert_text(st, st.maximum)
            )),
        ],
        vec![
            Zelle::t("Durchschnitt in Prozent"),
            Zelle::f(
                st.durchschnitt_prozent
                    .map(prozent)
                    .unwrap_or_else(|| "–".into()),
            ),
        ],
    ];
    let schlecht_label = match st.stufe {
        Stufe::Oberstufe => "Anteil unter 5 NP",
        Stufe::Sek1 => "Anteil Noten 5 und 6",
    };
    zeilen.push(vec![
        Zelle::t(schlecht_label),
        Zelle::f(format!(
            "{} ({}){}",
            st.schlecht_prozent
                .map(prozent)
                .unwrap_or_else(|| "–".into()),
            st.schlecht_anzahl,
            match (st.warnschwelle, st.ueber_warnschwelle) {
                (Some(w), true) => format!(" – über der Warnschwelle von {}", prozent(w)),
                (Some(w), false) => format!(" – Warnschwelle {}", prozent(w)),
                _ => String::new(),
            }
        )),
    ]);
    zeilen.push(vec![
        Zelle::t("Von der Lehrkraft geänderte KI-Vorschläge"),
        Zelle::f(format!(
            "{} von {} ({})",
            st.geaendert,
            st.mit_vorschlag,
            st.geaendert_prozent
                .map(prozent)
                .unwrap_or_else(|| "–".into())
        )),
    ]);
    d.tabelle(&Tabelle {
        breiten: vec![BREITE / 2, BREITE - BREITE / 2],
        zeilen,
        ..Default::default()
    });

    // Notenspiegel als Graustufen-Balken aus Tabellenzellen
    d.ueberschrift("Notenspiegel");
    let max = st
        .notenspiegel
        .iter()
        .map(|n| n.anzahl)
        .max()
        .unwrap_or(0)
        .max(1);
    let spalten = max.clamp(1, 30);
    let label_b = 900u32;
    let zahl_b = 700u32;
    let zelle_b = (BREITE - label_b - zahl_b) / spalten as u32;
    let mut breiten = vec![label_b];
    breiten.extend(std::iter::repeat_n(zelle_b, spalten));
    breiten.push(zahl_b);
    let zeilen = st
        .notenspiegel
        .iter()
        .map(|n| {
            let balken = (n.anzahl * spalten).div_ceil(max);
            let mut z = vec![Zelle::f(n.label.clone()).mitte()];
            for i in 0..spalten {
                z.push(if i < balken {
                    Zelle::t("").farbe("595959")
                } else {
                    Zelle::t("")
                });
            }
            z.push(Zelle::t(n.anzahl.to_string()).mitte());
            z
        })
        .collect();
    d.tabelle(&Tabelle {
        breiten,
        kopf: vec![],
        zeilen,
        eng: true,
        ..Default::default()
    });

    d.ueberschrift("Lösungsquote je Aufgabe");
    quoten_tabelle(&mut d, "Aufgabe", &st.je_aufgabe);
    d.ueberschrift("Lösungsquote je Anforderungsbereich");
    quoten_tabelle(&mut d, "AFB", &st.je_afb);
    d.ueberschrift("Die drei schwächsten Bewertungselemente");
    quoten_tabelle(&mut d, "Element (Aufgabe)", &st.schwaechste);
    d.ueberschrift("Lösungsquote je Bewertungselement");
    quoten_tabelle(&mut d, "Element (Aufgabe)", &st.je_element);
    d
}

/// CSV mit Semikolon, UTF-8 mit BOM, Dezimalkomma.
pub fn notenliste_csv(
    ewh: &Erwartungshorizont,
    zeilen: &[KlausurZeile],
    label: &str,
) -> Result<Vec<u8>> {
    let mut w = csv::WriterBuilder::new()
        .delimiter(b';')
        .from_writer(vec![0xEF, 0xBB, 0xBF]);
    let mut kopf = vec![label.to_string()];
    kopf.extend(
        ewh.aufgaben
            .iter()
            .map(|a| format!("Aufgabe {} ({} BE)", a.nr, be_text(a.max_be))),
    );
    kopf.push(format!("Summe ({} BE)", be_text(ewh.gesamt_be())));
    kopf.push("Prozent".into());
    kopf.push(match ewh.stufe {
        Stufe::Oberstufe => "NP".into(),
        Stufe::Sek1 => "Note".into(),
    });
    w.write_record(&kopf)
        .map_err(|e| Error::Ungueltig(e.to_string()))?;
    for z in zeilen {
        let mut r = vec![z.bezeichnung.clone()];
        r.extend(z.je_aufgabe.iter().map(|v| be_text(*v)));
        r.push(be_text(z.summe));
        r.push(zahl(z.prozent));
        r.push(match ewh.stufe {
            Stufe::Oberstufe => z.punkte.map(|p| p.to_string()).unwrap_or_default(),
            Stufe::Sek1 => z.note.clone().unwrap_or_default(),
        });
        w.write_record(&r)
            .map_err(|e| Error::Ungueltig(e.to_string()))?;
    }
    w.into_inner().map_err(|e| Error::Ungueltig(e.to_string()))
}

/// Excel-Datei mit den Blättern „Notenliste“ und „Statistik“.
pub fn notenliste_xlsx(
    ewh: &Erwartungshorizont,
    zeilen: &[KlausurZeile],
    st: &Statistik,
    label: &str,
) -> Result<Vec<u8>> {
    let x = |e: rust_xlsxwriter::XlsxError| Error::Ungueltig(format!("Excel: {e}"));
    let grau = Color::RGB(0xA6A6A6);
    let basis = Format::new().set_font_name("Google Sans").set_font_size(11);
    let kopf = basis
        .clone()
        .set_bold()
        .set_background_color(Color::RGB(0xE6E6E6))
        .set_border(FormatBorder::Thin)
        .set_border_color(grau)
        .set_text_wrap()
        .set_align(FormatAlign::Center);
    let zelle = basis
        .clone()
        .set_border(FormatBorder::Thin)
        .set_border_color(grau);
    let zahlf = zelle
        .clone()
        .set_num_format("0.0#")
        .set_align(FormatAlign::Center);
    let ganz = zelle.clone().set_align(FormatAlign::Center);
    let fett = basis.clone().set_bold();

    let mut wb = Workbook::new();
    let ws = wb.add_worksheet().set_name("Notenliste").map_err(x)?;
    let mut spalte: u16 = 0;
    ws.write_with_format(0, spalte, label, &kopf).map_err(x)?;
    ws.set_column_width(0, 24).map_err(x)?;
    for a in &ewh.aufgaben {
        spalte += 1;
        ws.write_with_format(
            0,
            spalte,
            format!("Aufgabe {}\n({} BE)", a.nr, be_text(a.max_be)),
            &kopf,
        )
        .map_err(x)?;
        ws.set_column_width(spalte, 11).map_err(x)?;
    }
    let s_summe = spalte + 1;
    ws.write_with_format(
        0,
        s_summe,
        format!("Summe\n({} BE)", be_text(ewh.gesamt_be())),
        &kopf,
    )
    .map_err(x)?;
    ws.write_with_format(0, s_summe + 1, "Prozent", &kopf)
        .map_err(x)?;
    ws.write_with_format(
        0,
        s_summe + 2,
        if ewh.stufe == Stufe::Oberstufe {
            "NP"
        } else {
            "Note"
        },
        &kopf,
    )
    .map_err(x)?;
    for c in s_summe..=s_summe + 2 {
        ws.set_column_width(c, 11).map_err(x)?;
    }
    ws.set_row_height(0, 32).map_err(x)?;
    for (i, z) in zeilen.iter().enumerate() {
        let r = i as u32 + 1;
        ws.write_with_format(r, 0, &z.bezeichnung, &zelle)
            .map_err(x)?;
        for (j, v) in z.je_aufgabe.iter().enumerate() {
            ws.write_with_format(r, j as u16 + 1, *v, &zahlf)
                .map_err(x)?;
        }
        ws.write_with_format(r, s_summe, z.summe, &zahlf)
            .map_err(x)?;
        ws.write_with_format(r, s_summe + 1, (z.prozent * 10.0).round() / 10.0, &zahlf)
            .map_err(x)?;
        match ewh.stufe {
            Stufe::Oberstufe => match z.punkte {
                Some(p) => ws
                    .write_with_format(r, s_summe + 2, p as f64, &ganz)
                    .map_err(x)?,
                None => ws.write_with_format(r, s_summe + 2, "", &ganz).map_err(x)?,
            },
            Stufe::Sek1 => ws
                .write_with_format(r, s_summe + 2, z.note.clone().unwrap_or_default(), &ganz)
                .map_err(x)?,
        };
    }
    ws.set_freeze_panes(1, 1).map_err(x)?;

    let ws = wb.add_worksheet().set_name("Statistik").map_err(x)?;
    ws.set_column_width(0, 44).map_err(x)?;
    for c in 1..=3 {
        ws.set_column_width(c, 13).map_err(x)?;
    }
    let mut r = 0u32;
    let paar =
        |ws: &mut rust_xlsxwriter::Worksheet, r: &mut u32, a: &str, b: String| -> Result<()> {
            ws.write_with_format(*r, 0, a, &zelle).map_err(x)?;
            ws.write_with_format(*r, 1, b, &ganz).map_err(x)?;
            *r += 1;
            Ok(())
        };
    ws.write_with_format(r, 0, "Überblick", &fett).map_err(x)?;
    r += 1;
    paar(ws, &mut r, "Ausgewertete Klausuren", st.anzahl.to_string())?;
    paar(ws, &mut r, "Durchschnitt", wert_text(st, st.durchschnitt))?;
    paar(ws, &mut r, "Median", wert_text(st, st.median))?;
    paar(ws, &mut r, "Minimum", wert_text(st, st.minimum))?;
    paar(ws, &mut r, "Maximum", wert_text(st, st.maximum))?;
    paar(
        ws,
        &mut r,
        "Durchschnitt in Prozent",
        st.durchschnitt_prozent.map(prozent).unwrap_or_default(),
    )?;
    paar(
        ws,
        &mut r,
        if st.stufe == Stufe::Oberstufe {
            "Anteil unter 5 NP"
        } else {
            "Anteil Noten 5 und 6"
        },
        st.schlecht_prozent.map(prozent).unwrap_or_default(),
    )?;
    paar(
        ws,
        &mut r,
        "Geänderte KI-Vorschläge",
        st.geaendert_prozent.map(prozent).unwrap_or_default(),
    )?;
    r += 1;
    ws.write_with_format(r, 0, "Notenspiegel", &fett)
        .map_err(x)?;
    r += 1;
    ws.write_with_format(
        r,
        0,
        if st.stufe == Stufe::Oberstufe {
            "NP"
        } else {
            "Note"
        },
        &kopf,
    )
    .map_err(x)?;
    ws.write_with_format(r, 1, "Anzahl", &kopf).map_err(x)?;
    r += 1;
    for n in &st.notenspiegel {
        ws.write_with_format(r, 0, &n.label, &zelle).map_err(x)?;
        ws.write_with_format(r, 1, n.anzahl as f64, &ganz)
            .map_err(x)?;
        r += 1;
    }
    for (titel, q) in [
        ("Lösungsquote je Aufgabe", &st.je_aufgabe),
        ("Lösungsquote je AFB", &st.je_afb),
        ("Schwächste Bewertungselemente", &st.schwaechste),
        ("Lösungsquote je Bewertungselement", &st.je_element),
    ] {
        r += 1;
        ws.write_with_format(r, 0, titel, &fett).map_err(x)?;
        r += 1;
        for (c, h) in ["", "erreicht", "möglich", "Quote %"].iter().enumerate() {
            ws.write_with_format(r, c as u16, *h, &kopf).map_err(x)?;
        }
        r += 1;
        for q in q.iter() {
            let name = match &q.zusatz {
                Some(z) => format!("{} ({z})", q.name),
                None => q.name.clone(),
            };
            ws.write_with_format(r, 0, name, &zelle).map_err(x)?;
            ws.write_with_format(r, 1, q.erreicht, &zahlf).map_err(x)?;
            ws.write_with_format(r, 2, q.moeglich, &zahlf).map_err(x)?;
            ws.write_with_format(r, 3, (q.quote * 10.0).round() / 10.0, &zahlf)
                .map_err(x)?;
            r += 1;
        }
    }
    wb.save_to_buffer().map_err(x)
}

fn schreiben(ordner: &Path, name: &str, bytes: &[u8], bericht: &mut ExportBericht) -> Result<()> {
    let ziel: PathBuf = ordner.join(name);
    crate::storage::write_atomic(&ziel, bytes)?;
    bericht.dateien.push(name.to_string());
    Ok(())
}

/// Korrekturbogen einer einzelnen freigegebenen Klausur: (Dateiname, Word-Datei).
pub fn korrekturbogen_einzeln(p: &Projekt, kid: &str) -> Result<(String, Vec<u8>)> {
    let ewh = p
        .ewh()?
        .ok_or_else(|| Error::Ungueltig("Kein Erwartungshorizont im Projekt.".into()))?;
    // Die Lehrkraft druckt den Bogen aus: Klarname, wenn bekannt
    p.mit_klarnamen(true);
    let k = p.klausur(kid)?;
    if k.status != KlausurStatus::Freigegeben {
        return Err(Error::Ungueltig(
            "Bitte die Klausur zuerst freigeben. Der Korrekturbogen enthält nur bestätigte BE."
                .into(),
        ));
    }
    let meta = p.meta()?;
    let label = bezeichnungs_label(p)?;
    let d = korrekturbogen(p, &ewh, &meta, kid, label, true)?;
    let name = format!(
        "Korrekturbogen_{}_{}.docx",
        dateiname(&k.bezeichnung),
        dateiname(&meta.titel)
    );
    Ok((name, d.bytes()?))
}

/// Auswertungs-PowerPoint der freigegebenen Klausuren: (Dateiname, Datei).
/// Enthält nur Klassenwerte, keine Namen.
pub fn auswertung_einzeln(p: &Projekt) -> Result<(String, Vec<u8>)> {
    let ewh = p
        .ewh()?
        .ok_or_else(|| Error::Ungueltig("Kein Erwartungshorizont im Projekt.".into()))?;
    let meta = p.meta()?;
    let (zeilen, st) = statistik::berechnen(p, &ewh)?;
    if zeilen.is_empty() {
        return Err(Error::Ungueltig(
            "Noch keine Klausur freigegeben. Die Auswertung enthält nur freigegebene Klausuren."
                .into(),
        ));
    }
    let name = format!("Auswertung_{}.pptx", dateiname(&meta.titel));
    Ok((
        name,
        super::praesentation::auswertung_pptx(&ewh, &meta, &st)?,
    ))
}

/// Schreibt alle gewählten Exporte in `ordner`.
pub fn exportieren(p: &Projekt, ordner: &Path, opt: &ExportOptionen) -> Result<ExportBericht> {
    p.mit_klarnamen(opt.klarnamen);
    let ewh = p
        .ewh()?
        .ok_or_else(|| Error::Ungueltig("Kein Erwartungshorizont im Projekt.".into()))?;
    let meta = p.meta()?;
    let label = bezeichnungs_label(p)?;
    let (zeilen, st) = statistik::berechnen(p, &ewh)?;
    if zeilen.is_empty() {
        return Err(Error::Ungueltig(
            "Noch keine Klausur freigegeben. Exportiert werden nur freigegebene Klausuren.".into(),
        ));
    }
    std::fs::create_dir_all(ordner)?;
    let projekt = dateiname(&meta.titel);
    let mut bericht = ExportBericht {
        ordner: ordner.display().to_string(),
        fehlend: st.nicht_freigegeben.clone(),
        ..Default::default()
    };
    if opt.notenliste {
        schreiben(
            ordner,
            &format!("Notenliste_{projekt}.xlsx"),
            &notenliste_xlsx(&ewh, &zeilen, &st, label)?,
            &mut bericht,
        )?;
        schreiben(
            ordner,
            &format!("Notenliste_{projekt}.csv"),
            &notenliste_csv(&ewh, &zeilen, label)?,
            &mut bericht,
        )?;
    }
    let freigegeben: Vec<_> = p
        .klausuren()?
        .into_iter()
        .filter(|k| k.status == KlausurStatus::Freigegeben)
        .collect();
    if opt.korrekturboegen || opt.sammeldatei {
        let mut sammel = Doc::neu();
        for (i, k) in freigegeben.iter().enumerate() {
            let d = korrekturbogen(p, &ewh, &meta, &k.id, label, opt.loesungen)?;
            if opt.korrekturboegen {
                schreiben(
                    ordner,
                    &format!(
                        "Korrekturbogen_{}_{projekt}.docx",
                        dateiname(&k.bezeichnung)
                    ),
                    &d.bytes()?,
                    &mut bericht,
                )?;
            }
            if i > 0 {
                // Jeder Bogen hat genau 4 Seiten: der nächste beginnt auf einer neuen Seite
                sammel.seitenanfang();
            }
            sammel.anhaengen(d);
        }
        if opt.sammeldatei {
            schreiben(
                ordner,
                &format!("Korrekturboegen_{projekt}.docx"),
                &sammel.bytes()?,
                &mut bericht,
            )?;
        }
    }
    for k in &freigegeben {
        match feedback_doc(p, &ewh, &meta, &k.id, label)? {
            Some(d) if opt.feedback => {
                schreiben(
                    ordner,
                    &format!("Feedback_{}_{projekt}.docx", dateiname(&k.bezeichnung)),
                    &d.bytes()?,
                    &mut bericht,
                )?;
            }
            Some(_) => {}
            None => bericht.ohne_feedback.push(k.bezeichnung.clone()),
        }
    }
    if opt.pdf_je_schueler || opt.pdf_sammel || opt.pdf_sammel_zwei {
        let unter = "Auswertungen_PDF";
        if opt.pdf_je_schueler {
            std::fs::create_dir_all(ordner.join(unter))?;
        }
        let mut alle = Vec::new();
        for k in &freigegeben {
            let d = auswertung_schueler(p, &ewh, &meta, &k.id, label, opt.handschrift)?;
            let bytes = super::pdf::doc_zu_pdf(&d)?;
            if opt.pdf_je_schueler {
                schreiben(
                    ordner,
                    &format!(
                        "{unter}/Auswertung_{}_{projekt}.pdf",
                        dateiname(&k.bezeichnung)
                    ),
                    &bytes,
                    &mut bericht,
                )?;
            }
            alle.push(bytes);
        }
        // Zum Drucken: jeder Schüler beginnt auf einem neuen Blatt
        if opt.pdf_sammel {
            schreiben(
                ordner,
                &format!("Auswertungen_alle_{projekt}.pdf"),
                &super::pdf::sammeln(&alle, false)?,
                &mut bericht,
            )?;
        }
        if opt.pdf_sammel_zwei {
            schreiben(
                ordner,
                &format!("Auswertungen_alle_{projekt}_2_pro_Blatt.pdf"),
                &super::pdf::sammeln(&alle, true)?,
                &mut bericht,
            )?;
        }
    }
    if opt.pdf_scan {
        let unter = "Korrektur_auf_Scan";
        std::fs::create_dir_all(ordner.join(unter))?;
        let mut ohne_stelle = 0;
        for k in &freigegeben {
            let (bytes, ohne) = scan_korrektur(p, &ewh, &k.id, label, opt.handschrift)?;
            ohne_stelle += ohne;
            schreiben(
                ordner,
                &format!(
                    "{unter}/Korrektur_{}_{projekt}.pdf",
                    dateiname(&k.bezeichnung)
                ),
                &bytes,
                &mut bericht,
            )?;
        }
        if ohne_stelle > 0 {
            bericht.hinweise.push(format!(
                "Korrektur auf dem Scan: {ohne_stelle} Bewertungen ohne gefundene Stelle stehen jeweils auf der letzten Seite."
            ));
        }
    }
    if opt.statistik {
        schreiben(
            ordner,
            &format!("Statistik_{projekt}.docx"),
            &statistik_doc(&ewh, &meta, &st).bytes()?,
            &mut bericht,
        )?;
    }
    if opt.praesentation {
        schreiben(
            ordner,
            &format!("Auswertung_{projekt}.pptx"),
            &super::praesentation::auswertung_pptx(&ewh, &meta, &st)?,
            &mut bericht,
        )?;
    }
    Ok(bericht)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dateinamen_fuer_windows() {
        assert_eq!(
            dateiname("11.1 Klausur: Markt/Staat?"),
            "11.1_Klausur_Markt_Staat"
        );
        assert_eq!(dateiname("Edler Kranich"), "Edler_Kranich");
        assert_eq!(dateiname("  "), "Projekt");
    }

    fn element(titel: &str, text: &str) -> Element {
        Element {
            id: "x".into(),
            titel: titel.into(),
            text: text.into(),
            max_be: 1.0,
            art: ElementArt::Raster,
            afb: None,
        }
    }

    #[test]
    fn gekuerzte_titel_werden_vervollstaendigt() {
        let e = element(
            "arbeitet Argumente heraus, die die Aussage stützen, mit …",
            "arbeitet Argumente heraus, die die Aussage stützen, mit Materialbelegen, z. B.:\n• Marktkonformität",
        );
        assert_eq!(
            voller_titel(&e),
            "arbeitet Argumente heraus, die die Aussage stützen, mit Materialbelegen"
        );
        let e = element(
            "stellt Zusammenhänge her (wirtschaftlich, politisch, rechtlich, …",
            "stellt Zusammenhänge her (wirtschaftlich, politisch, rechtlich, sozial), z. B.:",
        );
        assert_eq!(
            voller_titel(&e),
            "stellt Zusammenhänge her (wirtschaftlich, politisch, rechtlich, sozial)"
        );
        // AFB fällt weg, ungekürzte Titel bleiben
        assert_eq!(
            voller_titel(&element("klärt die Fachbegriffe (AFB II)", "")),
            "klärt die Fachbegriffe"
        );
        // Passt der Text nicht zum Titel, bleibt der Titel
        assert_eq!(
            voller_titel(&element("Fazit …", "Etwas ganz anderes")),
            "Fazit …"
        );
    }

    #[test]
    fn kurze_loesung_ohne_lehrerhinweise() {
        let e = element(
            "Rechenweg und Lösung",
            "Rechenweg und Lösung: 68.681 ÷ 1.091.946 × 100 ≈ 6,3 % (1 BE) Ebenfalls voll richtig: Rechnung mit 6,4 %.",
        );
        assert_eq!(
            loesung_kurz(&e, "Rechenweg und Lösung").as_deref(),
            Some("68.681 ÷ 1.091.946 × 100 ≈ 6,3 %")
        );
        let e = element(
            "Erklärung",
            "Erklärung (1 BE): strukturelle Arbeitslosigkeit (Mismatch): Qualifikation passt nicht (M1). Gleichwertig: regionaler Mismatch. Der BE setzt eine Ursache mit Beleg aus M1 voraus.",
        );
        assert_eq!(
            loesung_kurz(&e, "Erklärung").as_deref(),
            Some("Strukturelle Arbeitslosigkeit (Mismatch): Qualifikation passt nicht (M1).")
        );
        let e = element(
            "C – Begründung",
            "C – Begründung: Emissionen sanken trotz Wachstum (grünes Wachstum; vgl. Zusammenfassung, Ziel 3). Beide Zuordnungen sind voll richtig.",
        );
        assert_eq!(
            loesung_kurz(&e, "C – Begründung").as_deref(),
            Some("Emissionen sanken trotz Wachstum.")
        );
        // Listen, Tabellen und lange Texte: keine Kurzfassung
        assert!(loesung_kurz(&element("A", "z. B.:\n• eins\n• zwei"), "A").is_none());
        assert!(loesung_kurz(&element("A", "| a | b |\n| --- | --- |"), "A").is_none());
        assert!(loesung_kurz(&element("A", &"Wort ".repeat(80)), "A").is_none());
        assert!(loesung_kurz(&element("A", ""), "A").is_none());
    }

    #[test]
    fn streichungen_fallen_weg() {
        assert_eq!(
            ohne_streichungen("Die EZB [durchgestrichen] strebt an.\n[durchgestrichen]\nEnde"),
            "Die EZB strebt an.\n\nEnde"
        );
    }
}

#[cfg(test)]
mod export_tests {
    use super::*;
    use std::io::Read;

    /// Gesamter Text eines Dokuments (Absätze und Tabellenzellen).
    fn doc_text(d: &Doc) -> String {
        use super::super::docx::Block;
        let runs = |r: &[Run]| r.iter().map(|r| r.text.as_str()).collect::<String>();
        d.bloecke
            .iter()
            .map(|b| match b {
                Block::Absatz { runs: r, .. } => runs(r),
                Block::Tabelle(t) => t
                    .zeilen
                    .iter()
                    .chain(std::iter::once(&t.kopf))
                    .flatten()
                    .map(|z| runs(&z.runs))
                    .collect::<Vec<_>>()
                    .join(" | "),
                _ => String::new(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn auswertung_je_schueler_kurz_und_schuelergerecht() {
        let dir = tempfile::tempdir().unwrap();
        let p = super::super::testdaten::projekt(dir.path());
        let mut e = p.ewh().unwrap().unwrap();
        e.aufgaben[0].elemente[1].text =
            "Indikator: Arbeitslosenquote (1 BE) Gleichwertig: Erwerbstätigenquote.".into();
        p.save_ewh(&e).unwrap();
        p.feedback_speichern("k1", "Sie argumentieren sicher.", false)
            .unwrap();
        p.abschrift_aendern("k1", "1", "Die Ziele sind [durchgestrichen] Wachstum.")
            .unwrap();
        p.conn()
            .execute(
                "UPDATE bewertungen SET beleg = 'Wachstum', kommentar = 'Nennen Sie die Quote.'
                 WHERE klausur_id = 'k1' AND element_id = '1-2'",
                [],
            )
            .unwrap();
        let d = auswertung_schueler(&p, &e, &p.meta().unwrap(), "k1", "Name", false).unwrap();
        let t = doc_text(&d);
        // Ergebnis und Gesamtrückmeldung vor den Aufgaben
        let rueck = t.find("Sie argumentieren sicher.").unwrap();
        assert!(rueck < t.find("Ihre Aufgaben im Einzelnen").unwrap());
        // Keine doppelten Übersichten: keine Bewertungstabelle, kein Raster
        assert!(
            !t.contains("Bewertungsraster") && !t.contains("Punkte fehlen bei"),
            "{t}"
        );
        // Aufgabe 1 mit Text (ohne Streichungen), Antwort, Hinweis und Kurzlösung
        assert!(t.contains("Ihr Text"));
        // Haken und Kreuze direkt im Text: Stelle rot, dahinter ✗ mit BE und Begründung
        assert!(
            t.contains("Die Ziele sind Wachstum. ✓ ✗ 1 von 2 BE: Nennen Sie die Quote."),
            "{t}"
        );
        let rot = |s: &str| {
            d.bloecke.iter().any(|b| match b {
                super::super::docx::Block::Tabelle(t) => t.zeilen.iter().flatten().any(|z| {
                    z.runs.iter().any(|r| {
                        r.text == s && r.farbe.as_deref() == Some(super::super::haken::ROT)
                    })
                }),
                _ => false,
            })
        };
        assert!(rot("Wachstum.") && rot(" ✗ 1 von 2 BE"), "{t}");
        // Ziele ohne Zitat: grüne Zeile unter dem Text
        assert!(t.contains("✓ Gelungen: Ziele"), "{t}");
        // Kasten nur noch mit der Lösung (die Stelle ist im Text markiert)
        assert!(
            t.contains("✗ Indikator") && !t.contains("„Wachstum“"),
            "{t}"
        );
        assert!(t.contains("So wäre es richtig") && t.contains("Arbeitslosenquote"));
        assert!(!t.contains("1 BE)") && !t.contains("Gleichwertig"), "{t}");
        // Aufgabe 2 mit vollen BE: eine Zeile, ohne Text
        assert!(t.contains("Aufgabe 2 · 6 von 6 BE") && t.contains("alles richtig"));
        assert_eq!(t.matches("Ihr Text").count(), 1);
        // Keine AFB in Schülertexten
        assert!(!t.contains("AFB"), "{t}");
    }

    #[test]
    fn haken_an_den_treffern() {
        let dir = tempfile::tempdir().unwrap();
        let p = super::super::testdaten::projekt(dir.path());
        let e = p.ewh().unwrap().unwrap();
        p.abschrift_aendern(
            "k1",
            "1",
            "Ziele sind Wachstum und Stabilität. Die Quote fehlt.",
        )
        .unwrap();
        // 1-1: 2 von 2 BE, je BE ein Treffer; 1-2: 1 von 2 BE
        p.conn()
            .execute_batch(
                "UPDATE bewertungen SET treffer = '[\"Wachstum\", \"Stabilität\"]' WHERE klausur_id = 'k1' AND element_id = '1-1';
                 UPDATE bewertungen SET beleg = 'Die Quote fehlt', treffer = '[\"Ziele sind\"]', kommentar = 'Nennen Sie die Quote.'
                   WHERE klausur_id = 'k1' AND element_id = '1-2';",
            )
            .unwrap();
        let d = auswertung_schueler(&p, &e, &p.meta().unwrap(), "k1", "Name", false).unwrap();
        let t = doc_text(&d);
        assert!(
            t.contains("Ziele sind ✓ Wachstum ✓ und Stabilität. ✓ 2 BE Die Quote fehlt. ✗ 1 von 2 BE: Nennen Sie die Quote."),
            "{t}"
        );
        assert!(!t.contains("Gelungen"), "{t}");
    }

    #[test]
    fn handschrift_nur_fuer_kommentare() {
        let dir = tempfile::tempdir().unwrap();
        let p = super::super::testdaten::projekt(dir.path());
        let e = p.ewh().unwrap().unwrap();
        p.abschrift_aendern("k1", "1", "Ziele sind Wachstum. Die Quote fehlt.")
            .unwrap();
        p.conn()
            .execute(
                "UPDATE bewertungen SET beleg = 'Die Quote fehlt', kommentar = 'Nennen Sie die Quote.'
                 WHERE klausur_id = 'k1' AND element_id = '1-2'",
                [],
            )
            .unwrap();
        use super::super::docx::Block;
        let hand_runs = |hand: bool| -> Vec<String> {
            let d = auswertung_schueler(&p, &e, &p.meta().unwrap(), "k1", "Name", hand).unwrap();
            let mut v = Vec::new();
            let mut nimm = |runs: &[Run]| {
                v.extend(runs.iter().filter(|r| r.hand).map(|r| r.text.clone()));
            };
            for b in &d.bloecke {
                match b {
                    Block::Absatz { runs, .. } => nimm(runs),
                    Block::Tabelle(t) => t
                        .zeilen
                        .iter()
                        .chain(std::iter::once(&t.kopf))
                        .flatten()
                        .for_each(|z| nimm(&z.runs)),
                    _ => {}
                }
            }
            v
        };
        assert!(hand_runs(false).is_empty());
        let h = hand_runs(true).join("|");
        // Begründung in Handschrift, Schülertext und Überschriften nicht
        assert!(h.contains("Nennen Sie die Quote."), "{h}");
        assert!(!h.contains("Wachstum") && !h.contains("Aufgabe"), "{h}");
    }

    fn docx_text(pfad: &Path) -> String {
        let mut z = zip::ZipArchive::new(std::fs::File::open(pfad).unwrap()).unwrap();
        let mut s = String::new();
        z.by_name("word/document.xml")
            .unwrap()
            .read_to_string(&mut s)
            .unwrap();
        s
    }

    #[test]
    fn statistik_nur_freigegebene() {
        let dir = tempfile::tempdir().unwrap();
        let p = super::super::testdaten::projekt(dir.path());
        let e = super::super::testdaten::ewh();
        let (zeilen, st) = statistik::berechnen(&p, &e).unwrap();
        assert_eq!(zeilen.len(), 2);
        assert_eq!(st.nicht_freigegeben, vec!["Stiller Uhu".to_string()]);
        // k1: 9 von 10 BE = 90 % → 14 NP; k2: 2 von 10 = 20 % → 1 NP
        assert_eq!(zeilen[0].summe, 9.0);
        assert_eq!(zeilen[0].punkte, Some(14));
        assert_eq!(zeilen[1].punkte, Some(1));
        assert_eq!(st.durchschnitt, Some(7.5));
        assert_eq!(st.median, Some(7.5));
        assert_eq!(st.schlecht_anzahl, 1);
        assert!(st.ueber_warnschwelle);
        assert_eq!(st.notenspiegel.iter().map(|n| n.anzahl).sum::<usize>(), 2);
        let afb3 = st.je_afb.iter().find(|q| q.name == "AFB III").unwrap();
        assert_eq!((afb3.erreicht, afb3.moeglich), (7.0, 12.0));
        assert_eq!(st.schwaechste.len(), 3);
        assert_eq!(st.schwaechste[0].name, "Indikator");
    }

    #[test]
    fn afb_aus_titeln_entfernen() {
        assert_eq!(
            ohne_afb("klärt die Fachbegriffe (AFB II)"),
            "klärt die Fachbegriffe"
        );
        assert_eq!(ohne_afb("AFB III: Fazit"), "Fazit");
        assert_eq!(ohne_afb("Fall A (2 Punkte) (AFB I)"), "Fall A (2 Punkte)");
        assert_eq!(ohne_afb("Ziele"), "Ziele");
    }

    #[test]
    fn folgefehler_erkennen() {
        let mut b = BewertungZeile {
            element_id: "2-1".into(),
            aufgabe: "2".into(),
            max_be: 1.0,
            ki_be: Some(1.0),
            begruendung: "Folgefehler: mit 42 richtig weitergerechnet.".into(),
            beleg: String::new(),
            treffer: vec![],
            sicherheit: "hoch".into(),
            unsicher: false,
            zweit_be: None,
            zweit_begruendung: None,
            final_be: Some(1.0),
            bestaetigt: true,
            kommentar: String::new(),
        };
        assert!(ist_folgefehler(&b));
        b.final_be = Some(0.0);
        assert!(!ist_folgefehler(&b));
        b.kommentar = "Folgefehler aus 2a".into();
        assert!(ist_folgefehler(&b));
        assert_eq!(zitat("  „Markt“ "), "Markt");
    }

    #[test]
    fn markdown_aus_dem_erwartungshorizont() {
        let r = md_runs("**Ziel:** hoher *Beschäftigungsstand*\n- Quote 3 * 4\n| A | B |\n|---|---|\n| x | y |<br>Ende");
        let text: String = r.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(
            text,
            "Ziel: hoher Beschäftigungsstand\n• Quote 3 * 4\nA · B\nx · y\nEnde"
        );
        assert!(r.iter().any(|r| r.fett && r.text == "Ziel:"));
        assert!(r
            .iter()
            .any(|r| r.kursiv && r.text == "Beschäftigungsstand"));
        assert!(!r.iter().any(|r| r.kursiv && r.text.contains("4")));
        // Leerzeile bleibt als Absatz erhalten
        let t: String = md_runs("**Stärken:** a\n\nTipp: b")
            .iter()
            .map(|r| r.text.as_str())
            .collect();
        assert_eq!(t, "Stärken: a\n\nTipp: b");
    }

    #[test]
    fn einzelner_korrekturbogen_nur_freigegeben() {
        let dir = tempfile::tempdir().unwrap();
        let p = super::super::testdaten::projekt(dir.path());
        let (name, bytes) = korrekturbogen_einzeln(&p, "k1").unwrap();
        assert_eq!(name, "Korrekturbogen_Edler_Kranich_11.1_Klausur.docx");
        assert_eq!(&bytes[..2], b"PK");
        // k3 ist nicht freigegeben
        assert!(korrekturbogen_einzeln(&p, "k3").is_err());
    }

    #[test]
    fn exporte_schreiben() {
        let dir = tempfile::tempdir().unwrap();
        let p = super::super::testdaten::projekt(dir.path());
        p.feedback_speichern("k1", "Sie argumentieren sicher.", false)
            .unwrap();
        p.conn()
            .execute(
                "UPDATE bewertungen SET beleg = '\"Arbeitslosenquote steigt\"', kommentar = 'Nennen Sie die Quelle.'
                 WHERE klausur_id = 'k1' AND element_id = '1-2'",
                [],
            )
            .unwrap();
        let ziel = dir.path().join("export");
        let opt = ExportOptionen {
            feedback: true,
            ..Default::default()
        };
        let b = exportieren(&p, &ziel, &opt).unwrap();
        assert_eq!(b.fehlend, vec!["Stiller Uhu".to_string()]);
        assert_eq!(b.ohne_feedback, vec!["Kluger Dachs".to_string()]);
        for f in [
            "Notenliste_11.1_Klausur.xlsx",
            "Notenliste_11.1_Klausur.csv",
            "Korrekturbogen_Edler_Kranich_11.1_Klausur.docx",
            "Korrekturbogen_Kluger_Dachs_11.1_Klausur.docx",
            "Korrekturboegen_11.1_Klausur.docx",
            "Feedback_Edler_Kranich_11.1_Klausur.docx",
            "Statistik_11.1_Klausur.docx",
            "Auswertung_11.1_Klausur.pptx",
        ] {
            assert!(ziel.join(f).exists(), "{f} fehlt");
        }
        assert!(!ziel
            .join("Korrekturbogen_Stiller_Uhu_11.1_Klausur.docx")
            .exists());
        let csv = std::fs::read(ziel.join("Notenliste_11.1_Klausur.csv")).unwrap();
        assert_eq!(&csv[..3], &[0xEF, 0xBB, 0xBF]);
        let csv = String::from_utf8(csv[3..].to_vec()).unwrap();
        assert!(csv.starts_with("Name;Aufgabe 1 (4 BE);Aufgabe 2 (6 BE);Summe (10 BE);Prozent;NP"));
        assert!(csv.contains("Edler Kranich;3;6;9;90;14"));
        let kb = docx_text(&ziel.join("Korrekturbogen_Edler_Kranich_11.1_Klausur.docx"));
        assert!(kb.contains("Korrekturbogen") && kb.contains("Edler Kranich"));
        assert!(kb.contains("Bewertungsraster Aufgabe 2"));
        assert!(kb.contains("Sie argumentieren sicher."));
        assert!(kb.contains("Indikator: 1 von 2 BE"));
        // Aufgabenstellung unter der Aufgabe
        assert!(kb.contains("Aufgabe: ") && kb.contains("Nennen Sie …"));
        // Ergebniskasten: 9 von 10 BE → 14 Punkte, Note 1
        assert!(kb.contains("14 Punkte") && kb.contains("9 von 10 BE"));
        assert!(kb.contains("Ihre BE je Aufgabe"));
        // Einzelheiten: nur das Element mit fehlenden Punkten, mit Zitat und Hinweis
        assert!(kb.contains("Ihre Aufgaben im Einzelnen"));
        assert!(kb.contains("Aufgabe 1 · 3 von 4 BE"));
        assert_eq!(kb.matches("Lösung zu ").count(), 1);
        assert!(kb.contains("1 von 2 BE"));
        assert!(kb.contains("✓ ") && kb.contains("✗ Indikator"));
        assert!(kb.contains("„Arbeitslosenquote steigt“"));
        assert!(
            kb.contains("Was fehlt oder falsch ist: ") && kb.contains("Nennen Sie die Quelle.")
        );
        assert!(kb.contains("Volle BE: ") && kb.contains("Aufgabe 2"));
        assert!(kb.contains("Notenschlüssel") && kb.contains("Unterschrift"));
        // Keine AFB im Korrekturbogen
        assert!(!kb.contains("AFB"), "AFB im Korrekturbogen");
        // Ohne Lösungen: Abschnitt fehlt
        let ohne = dir.path().join("ohne");
        exportieren(
            &p,
            &ohne,
            &ExportOptionen {
                loesungen: false,
                ..Default::default()
            },
        )
        .unwrap();
        let kb = docx_text(&ohne.join("Korrekturbogen_Edler_Kranich_11.1_Klausur.docx"));
        assert!(!kb.contains("So wäre es richtig") && !kb.contains("Lösung zu "));
        assert!(kb.contains("„Arbeitslosenquote steigt“"));
        let sammel = docx_text(&ziel.join("Korrekturboegen_11.1_Klausur.docx"));
        assert!(sammel.contains("Kluger Dachs"));
        // Jeder Bogen genau 4 Seiten: 2 Bögen = 8 Seiten = 7 Seitenanfänge
        assert_eq!(sammel.matches("<w:pageBreakBefore/>").count(), 7);
        assert!(sammel.contains("w:lineRule=\"exact\""));
        let einzeln = docx_text(&ziel.join("Korrekturbogen_Kluger_Dachs_11.1_Klausur.docx"));
        assert_eq!(einzeln.matches("<w:pageBreakBefore/>").count(), 3);
        // Teilpunkte ohne Zitat widersprechen sich nicht
        assert!(einzeln.contains("Teilweise erfüllt."));
        let st = docx_text(&ziel.join("Statistik_11.1_Klausur.docx"));
        assert!(st.contains("Notenspiegel") && st.contains("über der Warnschwelle"));
        // Mit Pseudonymliste heißt das Feld „Pseudonym“
        p.set_pseudonyme(&["Edler Kranich".into()]).unwrap();
        exportieren(&p, &ziel, &opt).unwrap();
        assert!(
            docx_text(&ziel.join("Korrekturbogen_Edler_Kranich_11.1_Klausur.docx"))
                .contains("Pseudonym: ")
        );
        // Zum Ansehen: GODGRADER_EXPORT_DIR=/pfad cargo test exporte_schreiben
        if let Ok(d) = std::env::var("GODGRADER_EXPORT_DIR") {
            exportieren(&p, Path::new(&d), &opt).unwrap();
        }
    }

    #[test]
    fn export_mit_klarnamen() {
        let dir = tempfile::tempdir().unwrap();
        let p = super::super::testdaten::projekt(dir.path());
        let klasse = p
            .klassenliste_setzen(&[
                ("Maria".into(), "Butzert".into()),
                ("Lukas".into(), "Schmidt".into()),
            ])
            .unwrap();
        let maria = klasse.iter().find(|s| s.vorname == "Maria").unwrap();
        p.namen_zuordnen("k1", Some(&maria.id)).unwrap();
        let pseudo = p.klausur("k1").unwrap().bezeichnung;
        assert_eq!(pseudo, maria.pseudonym);
        let ziel = dir.path().join("export");
        let b = exportieren(&p, &ziel, &ExportOptionen::default()).unwrap();
        assert!(
            ziel.join("Korrekturbogen_Maria_Butzert_11.1_Klausur.docx")
                .exists(),
            "{:?}",
            b.dateien
        );
        let csv = std::fs::read_to_string(ziel.join("Notenliste_11.1_Klausur.csv")).unwrap();
        assert!(csv.contains("Maria Butzert;3;6;9"));
        assert!(csv.contains("Kluger Dachs;"));
        // Ohne Klarnamen bleibt das Pseudonym
        let ziel2 = dir.path().join("export2");
        let opt = ExportOptionen {
            klarnamen: false,
            ..Default::default()
        };
        exportieren(
            &Projekt::open(
                &crate::paths::AppPaths::new(dir.path()),
                &p.meta().unwrap().id,
            )
            .unwrap(),
            &ziel2,
            &opt,
        )
        .unwrap();
        let csv = std::fs::read_to_string(ziel2.join("Notenliste_11.1_Klausur.csv")).unwrap();
        assert!(!csv.contains("Maria Butzert"));
        assert!(csv.contains(&format!("{pseudo};3;6;9")));
    }
}

#[cfg(test)]
mod vorschau {
    use super::*;
    use crate::ewh::{Afb, Aufgabe, Element};

    /// Wirklichkeitsnahes Beispiel zum Ansehen:
    /// `GODGRADER_VORSCHAU=/pfad cargo test --lib vorschau -- --ignored`
    #[test]
    #[ignore]
    fn korrekturbogen_vorschau() {
        let Ok(ziel) = std::env::var("GODGRADER_VORSCHAU") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let p = super::super::testdaten::projekt(dir.path());
        let el = |id: &str, t: &str, text: &str, be: f64, art: ElementArt| Element {
            id: id.into(),
            titel: t.into(),
            text: text.into(),
            max_be: be,
            art,
            afb: None,
        };
        let auf = |nr: &str, be: f64, el: Vec<Element>, raster: bool| Aufgabe {
            nr: nr.into(),
            text: String::new(),
            max_be: be,
            loesung: String::new(),
            elemente: el,
            afb: vec![],
            hat_raster: raster,
        };
        let r = ElementArt::Raster;
        let n = ElementArt::Element;
        let mut e = super::super::testdaten::ewh();
        e.kopf.thema = Some(
            "Soziale Marktwirtschaft im Wandel – Ziele, Marktversagen und Strukturwandel".into(),
        );
        e.aufgaben = vec![
            auf("1a", 7.0, vec![
                el("1a-1", "Ziele des Stabilitätsgesetzes", "Preisniveaustabilität, hoher Beschäftigungsstand, außenwirtschaftliches Gleichgewicht, stetiges Wachstum", 4.0, n),
                el("1a-2", "Zielerreichung", "Umweltschutz: Ziel verfehlt, CO₂-Ausstoß über Zielpfad (M2). Außenwirtschaftliches Gleichgewicht heißt ausgeglichen, **nicht** möglichst hoher Exportüberschuss.", 3.0, n),
            ], false),
            auf("1b", 6.0, vec![
                el("1b-1", "A – Begründung", "Tankrabatt senkt Energiepreise für alle Haushalte → Preisniveau sinkt kurzfristig (M2).", 1.0, n),
                el("1b-2", "B – betroffene Ziele und Zielbeziehung", "Wachstum und Beschäftigung betroffen; **Zielkonflikt** zwischen außenwirtschaftlichem Gleichgewicht und Beschäftigung.", 1.0, n),
                el("1b-3", "B – Begründung", "Sinkender Exportüberschuss → weniger Aufträge → Arbeitsplätze in Exportbranchen gefährdet.", 1.0, n),
                el("1b-4", "übrige Fälle", "", 3.0, n),
            ], false),
            auf("2", 4.0, vec![
                el("2-1", "Rechenweg und Lösung", "Fachkräftelücke = offene Stellen − Arbeitslose\n= 1.250.000 − 1.091.946 = **158.054**", 1.0, n),
                el("2-2", "Erklärung", "Lücke bei Fachkräftestellen, Überhang bei Helferstellen (M1).", 1.0, n),
                el("2-3", "Folgerechnung Anteil", "Anteil = Lücke ÷ offene Stellen", 2.0, n),
            ], false),
            auf("3", 4.0, vec![
                el("3-1", "Strukturwandel erklärt", "", 2.0, n),
                el("3-2", "Materialbeleg", "Zwei Belege aus M3, z. B. 25 % der Betriebe nutzen KI; 40 % planen den Einsatz.", 2.0, n),
            ], false),
            auf("4", 6.0, vec![el("4-1", "Arten der Strukturpolitik", "", 6.0, n)], false),
            auf("5", 6.0, vec![el("5-1", "Marktformen", "", 6.0, n)], false),
            auf("6", 14.0, vec![
                el("6-1", "klärt die Fachbegriffe (AFB II)", "Marktversagen: Markt führt nicht zu effizientem Ergebnis (externe Effekte, Marktmacht, öffentliche Güter).", 2.0, r),
                el("6-2", "arbeitet Argumente heraus, die die Aussage stützen", "", 4.0, r),
                el("6-3", "arbeitet Argumente heraus, die die Aussage relativieren", "", 3.0, r),
                el("6-4", "stellt Zusammenhänge her", "", 2.0, r),
                el("6-5", "Fazit: gelangt zu einem eigenständigen, abgewogenen Urteil", "", 2.0, r),
                el("6-6", "Methodenkompetenz: belegt Aussagen mit Zahlen aus dem Material", "Zahlen aus M1–M6, z. B. 61 % der Cloud-Rechenleistung bei drei Anbietern (M5).", 1.0, r),
            ], true),
        ];
        let texte = [
            "Nennen Sie die vier Ziele des Stabilitätsgesetzes. Beurteilen Sie, inwieweit Deutschland diese Ziele 2025 erreicht hat (M1, M2).",
            "Analysieren Sie die Fälle A–C: Bestimmen Sie die zwei betroffenen Ziele und ihre Beziehung zueinander. Begründen Sie Ihre Einschätzung.\n\n| **Fall** | **Situation** |\n| --- | --- |\n| A | Der Staat führt einen Tankrabatt ein. |\n| B | Der Exportüberschuss sinkt deutlich. |\n| C | Die Steuern auf Energie steigen. |",
            "Berechnen Sie die Fachkräftelücke in Thüringen (M1). *(Rechenweg, Lösung)* Erklären Sie, warum es zugleich Arbeitslose und offene Stellen gibt.",
            "Erläutern Sie an zwei Merkmalen, inwiefern KI einen *Strukturwandel* auslöst (M3).",
            "Ordnen Sie die Maßnahmen A–C aus M4 jeweils einer Art der *Strukturpolitik* zu. Begründen Sie Ihre Zuordnung.",
            "Erklären Sie anhand von M5, warum auf dem KI-Markt kein *vollkommener Wettbewerb* herrscht.",
            "„Den KI-Wandel sollte der Staat dem Markt überlassen.“\n\nErörtern Sie diese Aussage mithilfe der Materialien (M1–M6).",
        ];
        for (a, t) in e.aufgaben.iter_mut().zip(texte) {
            a.text = t.into();
        }
        e.aufgaben[6].afb = vec![crate::ewh::AfbAnteil {
            afb: Afb::III,
            be: 14.0,
            zusatz: None,
        }];
        p.save_ewh(&e).unwrap();
        // (element, BE, KI-BE, Begründung, Beleg, Randbemerkung)
        let werte: &[(&str, f64, f64, &str, &str, &str)] = &[
            ("1a-1", 4.0, 4.0, "", "Preisniveaustabilität, hoher Beschäftigungsstand, außenwirtschaftliches Gleichgewicht und stetiges Wirtschaftswachstum", ""),
            (
                "1a-2",
                2.0,
                2.0,
                "",
                "Exportüberschuss ist gut für Deutschland",
                "Genauer bei Umweltschutz. Ein hoher Exportüberschuss ist nicht das Ziel.",
            ),
            (
                "1b-1",
                0.5,
                0.5,
                "",
                "Der Tankrabatt hilft gegen die Inflation",
                "Erklären Sie, wen der Tankrabatt entlastet und warum die Inflation sinkt.",
            ),
            (
                "1b-2",
                0.0,
                0.0,
                "",
                "",
                "Zielbeziehung fehlt: Wachstum und Beschäftigung, also Zielkonflikt.",
            ),
            (
                "1b-3",
                0.0,
                0.0,
                "",
                "",
                "Begründen Sie: weniger Exporte kosten Aufträge und Arbeitsplätze.",
            ),
            ("1b-4", 3.0, 3.0, "", "", ""),
            (
                "2-1",
                0.0,
                0.0,
                "",
                "1.250.000 − 1.091.946 + 1.091.946 = 1.250.000",
                "Sie haben die Arbeitslosen doppelt verrechnet. 1.091.946 nur abziehen.",
            ),
            (
                "2-2",
                0.5,
                0.5,
                "",
                "Es fehlen vor allem Fachkräfte",
                "Materialbeleg fehlt: Nennen Sie Helfer- und Fachkräftestellen aus M1.",
            ),
            (
                "2-3",
                2.0,
                2.0,
                "Folgefehler: mit dem eigenen Ergebnis 1.250.000 richtig weitergerechnet.",
                "",
                "",
            ),
            ("3-1", 2.0, 2.0, "", "Das ist ein Strukturwandel, weil sich die Branchen verschieben", ""),
            (
                "3-2",
                1.0,
                1.0,
                "",
                "Viele Betriebe setzen schon KI ein (M3)",
                "Zweiter Materialbeleg fehlt, z. B. 25 % der Betriebe nutzen KI (M3).",
            ),
            ("4-1", 6.0, 6.0, "", "", ""),
            ("5-1", 6.0, 6.0, "", "", ""),
            (
                "6-1",
                1.5,
                1.5,
                "",
                "Marktversagen ist, wenn ein Markt pleitegeht",
                "Marktversagen genauer definieren: kein effizientes Ergebnis.",
            ),
            ("6-2", 4.0, 4.0, "", "dass Unternehmen schneller sind als der Staat und besser wissen, was sie brauchen", ""),
            ("6-3", 3.0, 3.0, "", "dass wenige große Konzerne den KI-Markt beherrschen und die Preise bestimmen können", ""),
            ("6-4", 2.0, 2.0, "", "", ""),
            ("6-5", 2.0, 2.0, "", "Ich finde, der Staat sollte den KI-Wandel nicht allein dem Markt überlassen", ""),
            (
                "6-6",
                0.0,
                0.0,
                "",
                "",
                "Keine Materialbelege: Nutzen Sie Zahlen aus M1 bis M6.",
            ),
        ];
        p.conn()
            .execute(
                "INSERT INTO klausuren (id, bezeichnung) VALUES ('h', 'Helena')",
                [],
            )
            .unwrap();
        for (eid, be, ki, beg, beleg, rand) in werte {
            p.be_setzen("h", &e, eid, *be, true).unwrap();
            p.conn()
                .execute(
                    "UPDATE bewertungen SET ki_be = ?1, begruendung = ?2, beleg = ?3, kommentar = ?4 WHERE klausur_id = 'h' AND element_id = ?5",
                    rusqlite::params![ki, beg, beleg, rand, eid],
                )
                .unwrap();
        }
        // Je BE die Stelle, die sie bringt
        let treffer: &[(&str, &[&str])] = &[
            (
                "1a-1",
                &[
                    "Preisniveaustabilität",
                    "hoher Beschäftigungsstand",
                    "außenwirtschaftliches Gleichgewicht",
                    "stetiges Wirtschaftswachstum",
                ],
            ),
            (
                "1a-2",
                &[
                    "das Ziel ist also fast erreicht",
                    "Das Wachstum war mit 0,2 % sehr schwach",
                ],
            ),
            ("1b-1", &["weil Benzin billiger wird"]),
            (
                "1b-4",
                &[
                    "Höhere Steuern auf Energie machen alles teurer",
                    "schlecht für die Preisniveaustabilität",
                    "aber gut für die Umwelt (Zielkonflikt)",
                ],
            ),
            (
                "2-2",
                &["weil die Arbeitslosen oft nicht die passende Ausbildung haben"],
            ),
            ("2-3", &["Es fehlen also 1.250.000 Fachkräfte"]),
            (
                "3-1",
                &[
                    "viele Berufe fallen weg und neue entstehen",
                    "Das ist ein Strukturwandel, weil sich die Branchen verschieben",
                ],
            ),
            ("3-2", &["Viele Betriebe setzen schon KI ein (M3)"]),
            ("6-1", &["der Staat helfen muss"]),
            (
                "6-2",
                &[
                    "dass Unternehmen schneller sind als der Staat",
                    "besser wissen, was sie brauchen",
                    "kostet staatliche Förderung viel Geld",
                    "Für die Aussage spricht",
                ],
            ),
            (
                "6-3",
                &[
                    "wenige große Konzerne den KI-Markt beherrschen",
                    "Ohne den Staat gibt es keinen Wettbewerb",
                    "verlieren viele Menschen ihre Arbeit",
                ],
            ),
            (
                "6-4",
                &[
                    "weil sonst die Marktmacht zu groß wird",
                    "und brauchen Hilfe",
                ],
            ),
            (
                "6-5",
                &[
                    "der Staat sollte den KI-Wandel nicht allein dem Markt überlassen",
                    "Er sollte aber nur Regeln setzen",
                ],
            ),
        ];
        for (eid, t) in treffer {
            p.conn()
                .execute(
                    "UPDATE bewertungen SET treffer = ?1 WHERE klausur_id = 'h' AND element_id = ?2",
                    rusqlite::params![serde_json::to_string(t).unwrap(), eid],
                )
                .unwrap();
        }
        let texte_h = [
            ("1a", "Die vier Ziele sind Preisniveaustabilität, hoher Beschäftigungsstand, außenwirtschaftliches Gleichgewicht und stetiges Wirtschaftswachstum.\n\nDie Preise sind 2025 um 2,2 % gestiegen, das Ziel ist also fast erreicht. Die Arbeitslosenquote liegt bei 6,3 %, das ist kein hoher Beschäftigungsstand. Exportüberschuss ist gut für Deutschland, deshalb ist das außenwirtschaftliche Gleichgewicht erreicht. Das Wachstum war mit 0,2 % sehr schwach."),
            ("1b", "Fall A: Der Tankrabatt hilft gegen die Inflation, weil Benzin billiger wird. Betroffen sind Preisniveaustabilität und Umweltschutz, Zielkonflikt.\n\nFall B: Das außenwirtschaftliche Gleichgewicht wird besser.\n\nFall C: Höhere Steuern auf Energie machen alles teurer, das ist schlecht für die Preisniveaustabilität, aber gut für die Umwelt (Zielkonflikt)."),
            ("2", "1.250.000 − 1.091.946 + 1.091.946 = 1.250.000\nEs fehlen also 1.250.000 Fachkräfte.\n\nEs fehlen vor allem Fachkräfte, weil die Arbeitslosen oft nicht die passende Ausbildung haben."),
            ("3", "KI verändert die Wirtschaft stark, viele Berufe fallen weg und neue entstehen. Viele Betriebe setzen schon KI ein (M3). Das ist ein Strukturwandel, weil sich die Branchen verschieben."),
            ("6", "Marktversagen ist, wenn ein Markt pleitegeht und der Staat helfen muss.\n\nFür die Aussage spricht, dass Unternehmen schneller sind als der Staat und besser wissen, was sie brauchen. Außerdem kostet staatliche Förderung viel Geld.\n\nDagegen spricht, dass wenige große Konzerne den KI-Markt beherrschen und die Preise bestimmen können. Ohne den Staat gibt es keinen Wettbewerb. Außerdem verlieren viele Menschen ihre Arbeit und brauchen Hilfe.\n\nIch finde, der Staat sollte den KI-Wandel nicht allein dem Markt überlassen, weil sonst die Marktmacht zu groß wird. Er sollte aber nur Regeln setzen und nicht selbst alles bestimmen."),
        ];
        for (nr, t) in texte_h {
            p.abschrift_aendern("h", nr, t).unwrap();
        }
        p.freigeben("h", &e).unwrap();
        p.feedback_speichern(
            "h",
            "**Stärken**\n- Aufgabe 1a: Sie nennen alle vier Ziele des Stabilitätsgesetzes sicher.\n- Aufgabe 4: Die Arten der Strukturpolitik ordnen Sie fehlerfrei zu.\n- Aufgabe 6: Ihr Fazit ist eigenständig und klar begründet.\n\n**Tipps für die nächste Klausur**\n- Belegen Sie jede Aussage mit einer konkreten Zahl aus dem Material, zum Beispiel „25 % der Betriebe (M3)“.\n- Prüfen Sie bei Rechnungen, ob eine Größe schon in einer anderen enthalten ist, bevor Sie addieren.",
            false,
        )
        .unwrap();
        let d = korrekturbogen(
            &p,
            &p.ewh().unwrap().unwrap(),
            &p.meta().unwrap(),
            "h",
            "Name",
            true,
        )
        .unwrap();
        eprintln!(
            "Helena geschätzt: {:?} von {}",
            super::super::seiten::seitenhoehen(&d),
            super::super::seiten::SEITENHOEHE
        );
        let (name, bytes) = korrekturbogen_einzeln(&p, "h").unwrap();
        std::fs::write(Path::new(&ziel).join(name), bytes).unwrap();
        // Sehr lange Klausur: überall Punkte verloren, lange Zitate und Hinweise
        p.conn()
            .execute(
                "INSERT INTO klausuren (id, bezeichnung) VALUES ('l', 'Lang')",
                [],
            )
            .unwrap();
        let zitat_lang = "Der Staat muss eingreifen, weil der Markt das allein nicht schafft und die Menschen sonst keine Arbeit finden, außerdem steigen die Preise immer weiter und niemand kann sich mehr etwas leisten";
        let hinweis_lang = "Sie beschreiben das Problem nur allgemein. Nennen Sie den Fachbegriff, erklären Sie den Zusammenhang Schritt für Schritt und belegen Sie Ihre Aussage mit mindestens einer konkreten Zahl aus dem Material.";
        for (eid, _, _, _, _, _) in werte {
            p.be_setzen("l", &e, eid, 0.0, true).unwrap();
            p.conn()
                .execute(
                    "UPDATE bewertungen SET ki_be = 0, beleg = ?1, kommentar = ?2 WHERE klausur_id = 'l' AND element_id = ?3",
                    rusqlite::params![zitat_lang, hinweis_lang, eid],
                )
                .unwrap();
        }
        p.freigeben("l", &e).unwrap();
        let d = korrekturbogen(
            &p,
            &p.ewh().unwrap().unwrap(),
            &p.meta().unwrap(),
            "l",
            "Name",
            true,
        )
        .unwrap();
        eprintln!(
            "Lang geschätzt: {:?}",
            super::super::seiten::seitenhoehen(&d)
        );
        let (name, bytes) = korrekturbogen_einzeln(&p, "l").unwrap();
        std::fs::write(Path::new(&ziel).join(name), bytes).unwrap();
        // Korrektur auf dem Scan: Seitenbilder und Stellen aus GODGRADER_SCAN
        // (seiteN.jpg und boxen.json, siehe Vorschau im Pull Request)
        let mit_scan = if let Ok(scan) = std::env::var("GODGRADER_SCAN") {
            let j: serde_json::Value = serde_json::from_str(
                &std::fs::read_to_string(Path::new(&scan).join("boxen.json")).unwrap(),
            )
            .unwrap();
            for n in j["seiten"].as_array().unwrap() {
                let n = n.as_u64().unwrap() as i64;
                p.conn()
                    .execute(
                        "INSERT INTO seiten (id, klausur_id, nr, halbteil, original, quelle_seite, datei) VALUES (?1, 'h', ?2, NULL, '', ?2, ?3)",
                        rusqlite::params![
                            format!("h{n}"),
                            n,
                            Path::new(&scan).join(format!("seite{n}.jpg")).display().to_string()
                        ],
                    )
                    .unwrap();
            }
            let bew = p.bewertungen("h").unwrap();
            for b in j["boxen"].as_array().unwrap() {
                let eid = b["element"].as_str().unwrap();
                let r: Vec<f64> = b["box"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|x| x.as_f64().unwrap())
                    .collect();
                let beleg = match b["zitat"].as_str() {
                    Some(z) => z.to_string(),
                    None => bew
                        .iter()
                        .find(|x| x.element_id == eid)
                        .map(|x| zitat(&x.beleg))
                        .unwrap(),
                };
                p.verortung_speichern(
                    "h",
                    &crate::ki::verorten::Verortung {
                        element_id: eid.into(),
                        beleg,
                        seite_id: Some(format!("h{}", b["seite"].as_u64().unwrap())),
                        y0: r[0],
                        x0: r[1],
                        y1: r[2],
                        x1: r[3],
                        ey: b["ende"]
                            .as_array()
                            .map_or(-1.0, |a| a[0].as_f64().unwrap()),
                        ex: b["ende"]
                            .as_array()
                            .map_or(-1.0, |a| a[1].as_f64().unwrap()),
                    },
                )
                .unwrap();
            }
            true
        } else {
            false
        };
        exportieren(
            &p,
            Path::new(&ziel),
            &ExportOptionen {
                pdf_scan: mit_scan,
                handschrift: std::env::var("GODGRADER_HAND").is_ok(),
                pdf_je_schueler: crate::pdfium::pdfium().is_ok(),
                pdf_sammel: crate::pdfium::pdfium().is_ok(),
                pdf_sammel_zwei: crate::pdfium::pdfium().is_ok(),
                ..Default::default()
            },
        )
        .unwrap();
    }
}
