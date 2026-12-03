//! Auswertungs-PowerPoint für die Besprechung mit der Klasse im
//! GodTeacher-Design. Enthält nur Klassenwerte, nie Namen oder Pseudonyme,
//! weil die Folien vor der Klasse gezeigt werden.
//!
//! Folien (jede mit eigenem Layout, keine zwei gleichen hintereinander):
//! Titel, Notenschnitt als Leitzahl, Notenverteilung als Vollbild-Schaubild,
//! Lösungsquote je Aufgabe mit AFB (2/3 zu 1/3), Anforderungsbereiche als
//! Tabelle und zuletzt, wo die meisten Punkte verloren gingen.

use crate::ewh::{Afb, Erwartungshorizont, Stufe};
use crate::export::pptx::{r, Absatz, Anker, Folie, Lauf, Praesentation, BREITE, HOEHE};
use crate::export::statistik::{Quote, Statistik};
use crate::projekt::ProjektMeta;
use crate::Result;

// Hauspalette
const TEXT: &str = "000000";
const LEISE: &str = "595959";
const HELL: &str = "EEEEEE";
const KOPF: &str = "D9D9D9";
const LINIE: &str = "A6A6A6";

// Hausgrößen
const TITEL: f64 = 25.0;
const NORMAL: f64 = 18.0;
const KLEIN: f64 = 15.0;

const RAND: f64 = 0.6;
const TITEL_Y: f64 = 0.45;
const INHALT_Y: f64 = 1.55;
const NUTZ: f64 = BREITE - 2.0 * RAND;

fn zahl(v: f64) -> String {
    let g = (v * 10.0).round() / 10.0;
    if (g - g.round()).abs() < 1e-9 {
        format!("{}", g.round() as i64)
    } else {
        format!("{g:.1}").replace('.', ",")
    }
}

fn pz(v: f64) -> String {
    format!("{} %", v.round() as i64)
}

/// Überschrift „Thema: Aussage“, erster Teil fett.
fn titel(f: &mut Folie, thema: &str, aussage: &str) {
    f.text(
        r(RAND, TITEL_Y, NUTZ, 0.7),
        vec![Absatz::neu(vec![
            Lauf::f(format!("{thema}: "), TITEL),
            Lauf::t(aussage, TITEL),
        ])],
    );
}

/// Klausurtitel ohne „Erwartungshorizont“.
fn klausur_name(ewh: &Erwartungshorizont, meta: &ProjektMeta) -> String {
    let t = ewh.kopf.titel.trim();
    let basis = t
        .trim_end_matches("Erwartungshorizont")
        .trim_end()
        .trim_end_matches(['–', '-', ':'])
        .trim_end();
    if !basis.is_empty() {
        basis.to_string()
    } else if !meta.titel.trim().is_empty() {
        meta.titel.trim().to_string()
    } else {
        "Klausur".into()
    }
}

/// Note zu Notenpunkten (Oberstufe).
fn note_aus_np(np: f64) -> u8 {
    match np.round() as i64 {
        13.. => 1,
        10..=12 => 2,
        7..=9 => 3,
        4..=6 => 4,
        1..=3 => 5,
        _ => 6,
    }
}

fn afb_text(a: Afb) -> &'static str {
    match a {
        Afb::I => "I",
        Afb::II => "II",
        Afb::III => "III",
    }
}

/// „AFB I“ oder „AFB I/II“ für eine Aufgabe.
pub fn afb_label(ewh: &Erwartungshorizont, aufgabe: usize) -> String {
    let Some(a) = ewh.aufgaben.get(aufgabe) else {
        return String::new();
    };
    let mut v: Vec<Afb> = a.afb.iter().filter(|x| x.be > 0.0).map(|x| x.afb).collect();
    if v.is_empty() {
        v = a.elemente.iter().filter_map(|e| e.afb).collect();
    }
    v.sort();
    v.dedup();
    if v.is_empty() {
        String::new()
    } else {
        format!(
            "AFB {}",
            v.iter().map(|x| afb_text(*x)).collect::<Vec<_>>().join("/")
        )
    }
}

fn ohne_markdown(s: &str) -> String {
    s.replace("**", "").replace("__", "").trim().to_string()
}

fn label_kurz(l: &str) -> String {
    // „07“ → „7“, Noten bleiben, wie sie sind
    match l.parse::<u8>() {
        Ok(n) => n.to_string(),
        Err(_) => l.to_string(),
    }
}

// ---------------------------------------------------------------- Folien

fn folie_titel(ewh: &Erwartungshorizont, meta: &ProjektMeta, st: &Statistik) -> Folie {
    let mut f = Folie::neu();
    let name = klausur_name(ewh, meta);
    let thema = ewh
        .kopf
        .thema
        .clone()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| name.clone());
    f.text(
        r(RAND, 2.35, NUTZ * 0.75, 1.5),
        vec![
            Absatz::neu(vec![Lauf::f(&thema, 44.0)]).nach(10.0),
            Absatz::neu(vec![Lauf::t("Auswertung der Klausur", TITEL)]),
        ],
    );
    let mut zeile = Vec::new();
    if thema != name {
        zeile.push(name);
    }
    if let Some(d) = ewh.kopf.datum.clone().filter(|d| !d.trim().is_empty()) {
        zeile.push(format!("geschrieben am {d}"));
    }
    let mut abs = Vec::new();
    if !zeile.is_empty() {
        abs.push(Absatz::neu(vec![Lauf::t(zeile.join(", "), NORMAL).farbe(LEISE)]).nach(4.0));
    }
    abs.push(Absatz::neu(vec![Lauf::t(
        format!(
            "{} {} ausgewertet",
            st.anzahl,
            if st.anzahl == 1 {
                "Klausur"
            } else {
                "Klausuren"
            }
        ),
        NORMAL,
    )
    .farbe(LEISE)]));
    f.text(r(RAND, 4.55, NUTZ * 0.75, 1.0), abs);
    f.notiz("Titelfolie. Die Folien zeigen nur Klassenwerte, keine Namen.");
    if !st.nicht_freigegeben.is_empty() {
        f.notiz(format!(
            "Achtung: {} noch nicht freigegebene Klausur(en) fehlen in der Auswertung.",
            st.nicht_freigegeben.len()
        ));
    }
    f
}

fn folie_schnitt(st: &Statistik) -> Folie {
    let mut f = Folie::neu();
    let ober = st.stufe == Stufe::Oberstufe;
    let schnitt = st.durchschnitt.unwrap_or(0.0);
    titel(&mut f, "Notenschnitt", "So hat die Klasse abgeschnitten");

    // Leitzahl links
    let einheit = if ober {
        format!(
            "Punkte im Durchschnitt, das ist etwa Note {}",
            note_aus_np(schnitt)
        )
    } else {
        "ist der Notendurchschnitt".to_string()
    };
    let mut abs = vec![
        Absatz::neu(vec![Lauf::f(zahl(schnitt), 96.0)]),
        Absatz::neu(vec![Lauf::t(einheit, NORMAL)]).nach(14.0),
    ];
    if let Some(p) = st.durchschnitt_prozent {
        abs.push(
            Absatz::neu(vec![Lauf::t(
                format!("Im Schnitt wurden {} der möglichen BE erreicht.", pz(p)),
                KLEIN,
            )
            .farbe(LEISE)])
            .nach(4.0),
        );
    }
    let leitzahl = f.text(r(RAND, 2.0, 5.6, 3.6), abs);

    // Rechts: Skala mit Durchschnitt, Minimum und Maximum
    let (x0, x1, y) = (7.0, BREITE - RAND - 0.2, 4.0);
    let (lo, hi) = if ober { (0.0, 15.0) } else { (6.0, 1.0) };
    let pos = |v: f64| x0 + (v - lo) / (hi - lo) * (x1 - x0);
    let mut skala = vec![f.linie(x0, y, x1, y, LINIE, 1.5)];
    let schritte: Vec<f64> = if ober {
        (0..=15).step_by(3).map(|v| v as f64).collect()
    } else {
        (1..=6).map(|v| v as f64).collect()
    };
    for v in schritte {
        let x = pos(v);
        skala.push(f.linie(x, y - 0.08, x, y + 0.08, LINIE, 1.0));
        skala.push(f.text(
            r(x - 0.4, y + 0.18, 0.8, 0.35),
            vec![Absatz::neu(vec![Lauf::t(zahl(v), KLEIN).farbe(LEISE)]).mitte()],
        ));
    }
    if let (Some(mn), Some(mx)) = (st.minimum, st.maximum) {
        let (a, b) = (pos(mn).min(pos(mx)), pos(mn).max(pos(mx)));
        skala.push(f.flaeche(
            r(a, y - 0.07, (b - a).max(0.02), 0.14),
            Some(KOPF),
            None,
            0.0,
        ));
    }
    skala.push(f.text(
        r(x0, y + 0.6, x1 - x0, 0.4),
        vec![Absatz::neu(vec![Lauf::t(
            if ober {
                "Notenpunkte von 0 bis 15, grau: schwächste bis beste Klausur"
            } else {
                "Noten von 6 bis 1, grau: schwächste bis beste Klausur"
            },
            KLEIN,
        )
        .farbe(LEISE)])],
    ));
    let xs = pos(schnitt);
    let marke = vec![
        f.kreis(r(xs - 0.13, y - 0.13, 0.26, 0.26), TEXT),
        f.text(
            r(xs - 1.0, y - 0.75, 2.0, 0.45),
            vec![Absatz::neu(vec![Lauf::f(format!("Ø {}", zahl(schnitt)), NORMAL)]).mitte()],
        ),
    ];
    f.klick(vec![leitzahl]);
    f.klick(skala);
    f.klick(marke);

    f.notiz(format!(
        "Durchschnitt {}{}, Median {}, Spannweite {} bis {}.",
        zahl(schnitt),
        if ober { " NP" } else { "" },
        st.median.map(zahl).unwrap_or_else(|| "–".into()),
        st.minimum.map(zahl).unwrap_or_else(|| "–".into()),
        st.maximum.map(zahl).unwrap_or_else(|| "–".into()),
    ));
    if let Some(p) = st.schlecht_prozent {
        f.notiz(format!(
            "Nur für dich: {} ({}) {}.",
            pz(p),
            st.schlecht_anzahl,
            if ober {
                "unter 5 NP"
            } else {
                "mit Note 5 oder 6"
            }
        ));
    }
    f.notiz(
        "Klick 1: Leitzahl, Klick 2: Skala mit Spannweite, Klick 3: Durchschnitt auf der Skala.",
    );
    f
}

fn folie_verteilung(st: &Statistik) -> Folie {
    let mut f = Folie::neu();
    let ober = st.stufe == Stufe::Oberstufe;
    let max = st.notenspiegel.iter().map(|n| n.anzahl).max().unwrap_or(0);
    let haeufigste: Vec<String> = st
        .notenspiegel
        .iter()
        .filter(|n| max > 0 && n.anzahl == max)
        .map(|n| label_kurz(&n.label))
        .collect();
    let aussage = match (haeufigste.len(), ober) {
        (0, _) => "Noch keine Noten".to_string(),
        (1, true) => format!("Am häufigsten {} Punkte", haeufigste[0]),
        (1, false) => format!("Am häufigsten die Note {}", haeufigste[0]),
        (2, true) => format!(
            "Am häufigsten {} und {} Punkte",
            haeufigste[0], haeufigste[1]
        ),
        (2, false) => format!(
            "Am häufigsten die Noten {} und {}",
            haeufigste[0], haeufigste[1]
        ),
        _ => "So verteilen sich die Ergebnisse".to_string(),
    };
    titel(&mut f, "Notenverteilung", &aussage);

    let n = st.notenspiegel.len().max(1);
    let (top, basis) = (2.0, if ober { 5.75 } else { 6.0 });
    let slot = NUTZ / n as f64;
    let bw = slot * if ober { 0.62 } else { 0.5 };
    let mut balken = Vec::new();
    let mut achse = vec![f.linie(RAND, basis, BREITE - RAND, basis, TEXT, 0.75)];
    for (i, s) in st.notenspiegel.iter().enumerate() {
        let xm = RAND + slot * (i as f64 + 0.5);
        achse.push(f.text(
            r(xm - slot / 2.0, basis + 0.1, slot, 0.35),
            vec![Absatz::neu(vec![Lauf::t(label_kurz(&s.label), KLEIN)]).mitte()],
        ));
        if s.anzahl == 0 {
            continue;
        }
        let h = (basis - top - 0.4) * s.anzahl as f64 / max.max(1) as f64;
        let farbe = if s.anzahl == max { TEXT } else { LINIE };
        balken.push(f.flaeche(r(xm - bw / 2.0, basis - h, bw, h), Some(farbe), None, 0.0));
        balken.push(f.text(
            r(xm - slot / 2.0, basis - h - 0.38, slot, 0.35),
            vec![Absatz::neu(vec![Lauf::t(s.anzahl.to_string(), KLEIN)]).mitte()],
        ));
    }
    if ober {
        // Notenpunkte zu Noten gruppieren (15–13 = 1, …, 0 = 6)
        for (note, (von, bis)) in [
            (1, (15, 13)),
            (2, (12, 10)),
            (3, (9, 7)),
            (4, (6, 4)),
            (5, (3, 1)),
            (6, (0, 0)),
        ] {
            let idx = |np: i32| {
                st.notenspiegel
                    .iter()
                    .position(|s| s.label.parse::<i32>().ok() == Some(np))
            };
            if let (Some(a), Some(b)) = (idx(von), idx(bis)) {
                let (a, b) = (a.min(b), a.max(b));
                let xa = RAND + slot * a as f64 + 0.08;
                let xb = RAND + slot * (b + 1) as f64 - 0.08;
                achse.push(f.linie(xa, basis + 0.55, xb, basis + 0.55, LINIE, 0.75));
                let (lx, lb) = if xb - xa < 1.1 {
                    ((xa + xb) / 2.0 - 0.55, 1.1)
                } else {
                    (xa, xb - xa)
                };
                achse.push(
                    f.text(
                        r(lx, basis + 0.62, lb, 0.35),
                        vec![Absatz::neu(
                            vec![Lauf::t(format!("Note {note}"), KLEIN).farbe(LEISE)],
                        )
                        .mitte()],
                    ),
                );
            }
        }
    }
    f.klick(balken);
    f.notiz(format!(
        "Verteilung über {} Klausuren. Schwarz: die häufigste Stufe.",
        st.anzahl
    ));
    for s in &st.notenspiegel {
        if s.anzahl > 0 {
            f.notiz(format!(
                "{} {}: {}",
                if ober { "NP" } else { "Note" },
                label_kurz(&s.label),
                s.anzahl
            ));
        }
    }
    f.notiz("Klick 1: Balken.");
    f
}

fn folie_aufgaben(ewh: &Erwartungshorizont, st: &Statistik) -> Folie {
    let mut f = Folie::neu();
    let q = &st.je_aufgabe;
    let schwerste = q
        .iter()
        .enumerate()
        .min_by(|a, b| a.1.quote.total_cmp(&b.1.quote))
        .map(|(i, _)| i);
    let nr = |i: usize| {
        ewh.aufgaben
            .get(i)
            .map(|a| a.nr.clone())
            .unwrap_or_else(|| q[i].name.trim_start_matches("Aufgabe ").to_string())
    };
    let aussage = match schwerste {
        Some(i) => format!("Aufgabe {} war am schwersten", nr(i)),
        None => "So wurden die Aufgaben gelöst".into(),
    };
    titel(&mut f, "Lösungsquote", &aussage);

    // Links 2/3: Balken je Aufgabe, AFB neben der Aufgabe
    let breite = 8.1;
    let n = q.len().max(1);
    let zeile = ((HOEHE - INHALT_Y - 0.9) / n as f64).min(0.62);
    let (lab_b, afb_b, pz_b) = (0.85, 1.25, 0.95);
    let bx = RAND + lab_b + afb_b;
    let bb = breite - lab_b - afb_b - pz_b;
    let bh = (zeile * 0.32).clamp(0.12, 0.2);
    let mut zeilen = Vec::new();
    for (i, x) in q.iter().enumerate() {
        let y = INHALT_Y + 0.25 + zeile * i as f64;
        let mitte = y + zeile / 2.0;
        let akzent = Some(i) == schwerste;
        let mut ids = vec![
            f.text_anker(
                r(RAND, y, lab_b, zeile),
                vec![Absatz::neu(vec![if akzent {
                    Lauf::f(nr(i), NORMAL)
                } else {
                    Lauf::t(nr(i), NORMAL)
                }])],
                Anker::Mitte,
            ),
            f.text_anker(
                r(RAND + lab_b, y, afb_b, zeile),
                vec![Absatz::neu(vec![
                    Lauf::t(afb_label(ewh, i), KLEIN).farbe(LEISE)
                ])],
                Anker::Mitte,
            ),
            f.flaeche(r(bx, mitte - bh / 2.0, bb, bh), Some(HELL), None, bh / 2.0),
        ];
        let w = bb * (x.quote / 100.0).clamp(0.0, 1.0);
        if w > 0.01 {
            ids.push(f.flaeche(
                r(bx, mitte - bh / 2.0, w.max(bh), bh),
                Some(if akzent { TEXT } else { LINIE }),
                None,
                bh / 2.0,
            ));
        }
        ids.push(f.text_anker(
            r(bx + bb, y, pz_b, zeile),
            vec![Absatz::neu(vec![if akzent {
                Lauf::f(pz(x.quote), NORMAL)
            } else {
                Lauf::t(pz(x.quote), NORMAL)
            }])
            .rechts()],
            Anker::Mitte,
        ));
        zeilen.extend(ids);
    }

    // Rechts 1/3: Erklärung auf heller Fläche
    let rx = RAND + breite + 0.6;
    let rb = BREITE - RAND - rx;
    let erklaerung = f.flaeche_text(
        r(rx, INHALT_Y + 0.25, rb, 3.3),
        HELL,
        vec![
            Absatz::neu(vec![Lauf::f("Lösungsquote", KLEIN)]).nach(2.0),
            Absatz::neu(vec![Lauf::t(
                "Anteil der Punkte, die die ganze Klasse bei einer Aufgabe erreicht hat.",
                KLEIN,
            )])
            .nach(12.0),
            Absatz::neu(vec![Lauf::f("AFB", KLEIN)]).nach(2.0),
            Absatz::neu(vec![Lauf::t(
                "Anforderungsbereich: I wiedergeben, II anwenden und erklären, III beurteilen.",
                KLEIN,
            )]),
        ],
        Anker::Oben,
    );
    f.klick(zeilen);
    f.klick(vec![erklaerung]);
    // Innenabstand über die Geometrie: Text in der Fläche einrücken
    f.innenabstand(erklaerung, 0.25);

    for (i, x) in q.iter().enumerate() {
        f.notiz(format!(
            "Aufgabe {} ({}): {} von {} BE, {}",
            nr(i),
            afb_label(ewh, i),
            zahl(x.erreicht),
            zahl(x.moeglich),
            pz(x.quote)
        ));
    }
    f.notiz("Klick 1: alle Aufgaben, die schwerste schwarz. Klick 2: Erklärung.");
    f
}

fn afb_beschreibung(name: &str) -> (&'static str, &'static str, &'static str) {
    match name {
        "AFB I" => ("I", "Wissen wiedergeben", "nennen, beschreiben, darstellen"),
        "AFB II" => (
            "II",
            "Wissen anwenden und erklären",
            "erklären, analysieren, vergleichen",
        ),
        _ => (
            "III",
            "beurteilen und eigene Position begründen",
            "beurteilen, erörtern, Stellung nehmen",
        ),
    }
}

fn folie_afb(st: &Statistik) -> Folie {
    let mut f = Folie::neu();
    let schwach = st
        .je_afb
        .iter()
        .min_by(|a, b| a.quote.total_cmp(&b.quote))
        .map(|q| afb_beschreibung(&q.name));
    let aussage = match schwach {
        Some(("I", ..)) => "Beim Wiedergeben fehlten die meisten Punkte",
        Some(("II", ..)) => "Beim Anwenden fehlten die meisten Punkte",
        Some(_) => "Beim Beurteilen fehlten die meisten Punkte",
        None => "So lief es je Bereich",
    };
    titel(&mut f, "Anforderungsbereiche", aussage);

    let spalten = [1.3, 4.3, 4.0, NUTZ - 1.3 - 4.3 - 4.0];
    let xs: Vec<f64> = spalten
        .iter()
        .scan(RAND, |x, b| {
            let a = *x;
            *x += b;
            Some(a)
        })
        .collect();
    let (y0, kh, zh) = (INHALT_Y + 0.35, 0.55, 0.95);
    let pad = 0.15;
    f.flaeche(r(RAND, y0, NUTZ, kh), Some(KOPF), None, 0.0);
    for (i, t) in [
        "Bereich",
        "Was verlangt war",
        "Typische Operatoren",
        "Lösungsquote",
    ]
    .iter()
    .enumerate()
    {
        f.text_anker(
            r(xs[i] + pad, y0, spalten[i] - 2.0 * pad, kh),
            vec![Absatz::neu(vec![Lauf::f(*t, KLEIN)])],
            Anker::Mitte,
        );
    }
    let min = st
        .je_afb
        .iter()
        .map(|q| q.quote)
        .fold(f64::INFINITY, f64::min);
    for (z, q) in st.je_afb.iter().enumerate() {
        let (stufe, was, ops) = afb_beschreibung(&q.name);
        let y = y0 + kh + zh * z as f64;
        let akzent = (q.quote - min).abs() < 1e-9;
        let mut ids = vec![
            f.text_anker(
                r(xs[0] + pad, y, spalten[0] - 2.0 * pad, zh),
                vec![Absatz::neu(vec![Lauf::f(stufe, NORMAL)])],
                Anker::Mitte,
            ),
            f.text_anker(
                r(xs[1] + pad, y, spalten[1] - 2.0 * pad, zh),
                vec![Absatz::neu(vec![Lauf::t(was, KLEIN)])],
                Anker::Mitte,
            ),
            f.text_anker(
                r(xs[2] + pad, y, spalten[2] - 2.0 * pad, zh),
                vec![Absatz::neu(vec![Lauf::t(ops, KLEIN).farbe(LEISE)])],
                Anker::Mitte,
            ),
        ];
        // Wert und Minibalken
        let wx = xs[3] + pad;
        ids.push(f.text_anker(
            r(wx, y, 0.9, zh),
            vec![Absatz::neu(vec![if akzent {
                Lauf::f(pz(q.quote), NORMAL)
            } else {
                Lauf::t(pz(q.quote), NORMAL)
            }])],
            Anker::Mitte,
        ));
        let bx = wx + 1.0;
        let bb = spalten[3] - 2.0 * pad - 1.0;
        let bh = 0.16;
        ids.push(f.flaeche(
            r(bx, y + zh / 2.0 - bh / 2.0, bb, bh),
            Some(HELL),
            None,
            bh / 2.0,
        ));
        let w = bb * (q.quote / 100.0).clamp(0.0, 1.0);
        if w > 0.01 {
            ids.push(f.flaeche(
                r(bx, y + zh / 2.0 - bh / 2.0, w.max(bh), bh),
                Some(if akzent { TEXT } else { LINIE }),
                None,
                bh / 2.0,
            ));
        }
        ids.push(f.linie(RAND, y + zh, BREITE - RAND, y + zh, LINIE, 0.75));
        f.klick(ids);
        f.notiz(format!(
            "{}: {} von {} BE, {}",
            q.name,
            zahl(q.erreicht),
            zahl(q.moeglich),
            pz(q.quote)
        ));
    }
    f.notiz("Je Klick ein Anforderungsbereich. Frage an die Klasse: Woran liegt es, dass ein Bereich schwächer ausfällt?");
    f
}

fn folie_schwerpunkte(ewh: &Erwartungshorizont, st: &Statistik) -> Folie {
    let mut f = Folie::neu();
    titel(
        &mut f,
        "Besprechung",
        "Hier gingen die meisten Punkte verloren",
    );
    let breite = 7.6;
    let mut y = INHALT_Y + 0.45;
    let mut liste: Vec<&Quote> = st.schwaechste.iter().collect();
    liste.truncate(3);
    for q in &liste {
        let aufgabe = q.zusatz.clone().unwrap_or_default();
        let id = f.text(
            r(RAND, y, breite, 1.0),
            vec![
                Absatz::neu(vec![Lauf::f(&q.name, NORMAL)]).nach(3.0),
                Absatz::neu(vec![Lauf::t(
                    format!(
                        "Aufgabe {aufgabe}, im Schnitt {} der Punkte erreicht",
                        pz(q.quote)
                    ),
                    KLEIN,
                )
                .farbe(LEISE)]),
            ],
        );
        f.klick(vec![id]);
        y += 1.45;
        // Erwartung aus dem Erwartungshorizont als Notiz für die Lehrkraft
        let el = ewh
            .aufgaben
            .iter()
            .filter(|a| a.nr == aufgabe)
            .flat_map(|a| a.elemente.iter())
            .find(|e| e.titel == q.name);
        f.notiz(format!("{} (Aufgabe {aufgabe}, {}):", q.name, pz(q.quote)));
        if let Some(e) = el {
            f.notiz(format!("Erwartet: {}", ohne_markdown(&e.text)));
        }
    }
    let rx = RAND + breite + 0.6;
    let frage = f.flaeche_text(
        r(rx, INHALT_Y + 0.45, BREITE - RAND - rx, 2.0),
        HELL,
        vec![Absatz::neu(vec![Lauf::t(
            "Was hätte in einer vollständigen Antwort stehen müssen?",
            NORMAL,
        )])],
        Anker::Mitte,
    );
    f.innenabstand(frage, 0.3);
    f.klick(vec![frage]);
    f.notiz("Je Klick ein Schwerpunkt, zuletzt die Frage an die Klasse. Erwartungen oben aus dem Erwartungshorizont.");
    f
}

/// Die Auswertungs-PowerPoint als Datei.
pub fn auswertung_pptx(
    ewh: &Erwartungshorizont,
    meta: &ProjektMeta,
    st: &Statistik,
) -> Result<Vec<u8>> {
    auswertung(ewh, meta, st).bytes()
}

pub fn auswertung(ewh: &Erwartungshorizont, meta: &ProjektMeta, st: &Statistik) -> Praesentation {
    let mut folien = vec![folie_titel(ewh, meta, st)];
    if st.anzahl > 0 {
        folien.push(folie_schnitt(st));
        folien.push(folie_verteilung(st));
        if !st.je_aufgabe.is_empty() {
            folien.push(folie_aufgaben(ewh, st));
        }
        if !st.je_afb.is_empty() {
            folien.push(folie_afb(st));
        }
        if !st.schwaechste.is_empty() {
            folien.push(folie_schwerpunkte(ewh, st));
        }
    }
    Praesentation {
        titel: format!("{} – Auswertung", klausur_name(ewh, meta)),
        folien,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::statistik;
    use std::io::Read;

    #[test]
    fn auswertung_ohne_namen_mit_afb() {
        let dir = tempfile::tempdir().unwrap();
        let p = super::super::testdaten::projekt(dir.path());
        let e = super::super::testdaten::ewh();
        let (_, st) = statistik::berechnen(&p, &e).unwrap();
        let pr = auswertung(&e, &p.meta().unwrap(), &st);
        assert_eq!(pr.folien.len(), 6);
        let alle: Vec<String> = pr.folien.iter().flat_map(|f| f.texte()).collect();
        let text = alle.join("\n");
        for name in ["Edler Kranich", "Kluger Dachs", "Stiller Uhu"] {
            assert!(!text.contains(name), "Name auf Folie: {name}");
        }
        assert!(text.contains("AFB I"));
        assert!(text.contains("AFB III"));
        assert!(text.contains("Soziale Marktwirtschaft"));
        // Jede Inhaltsfolie hat Klicks und Notizen
        for f in &pr.folien[1..] {
            assert!(f.anzahl_klicks() > 0);
            assert!(!f.notizen.is_empty());
        }

        let bytes = auswertung_pptx(&e, &p.meta().unwrap(), &st).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut s = String::new();
        z.by_name("ppt/slides/slide4.xml")
            .unwrap()
            .read_to_string(&mut s)
            .unwrap();
        assert!(s.contains("Google Sans"));
        assert!(s.contains("<p:timing>"));
        assert!(z.by_name("ppt/notesSlides/notesSlide6.xml").is_ok());
    }

    #[test]
    fn afb_label_und_zahlen() {
        let e = super::super::testdaten::ewh();
        assert_eq!(afb_label(&e, 0), "AFB I");
        assert_eq!(afb_label(&e, 1), "AFB III");
        assert_eq!(zahl(8.0), "8");
        assert_eq!(zahl(8.44), "8,4");
        assert_eq!(note_aus_np(8.4), 3);
        assert_eq!(note_aus_np(12.6), 1);
    }

    /// Beispieldeck zum Ansehen: `GG_PPTX_BEISPIEL=/pfad/x.pptx cargo test beispieldeck -- --ignored`
    #[test]
    #[ignore]
    fn beispieldeck() {
        use crate::ewh::{AfbAnteil, Aufgabe, Element, ElementArt};
        use crate::export::statistik::Notenstufe;
        let Ok(ziel) = std::env::var("GG_PPTX_BEISPIEL") else {
            return;
        };
        let mut e = super::super::testdaten::ewh();
        let daten = [
            ("1a", Afb::I, 84.0, "Ziele des Stabilitätsgesetzes"),
            ("1b", Afb::II, 48.0, "Zielkonflikt erklären"),
            ("2", Afb::II, 76.0, "Karikatur beschreiben"),
            ("3", Afb::II, 65.0, "Konjunkturphase bestimmen"),
            ("4", Afb::II, 62.0, "Maßnahme zuordnen"),
            ("5", Afb::III, 30.0, "Argumente abwägen"),
            ("6", Afb::III, 45.0, "Eigenes Urteil begründen"),
        ];
        e.aufgaben = daten
            .iter()
            .map(|(nr, afb, _, t)| Aufgabe {
                nr: nr.to_string(),
                text: String::new(),
                max_be: 6.0,
                loesung: String::new(),
                elemente: vec![Element {
                    id: format!("{nr}-1"),
                    titel: t.to_string(),
                    text: format!("Lösung zu **{t}**"),
                    max_be: 6.0,
                    art: ElementArt::Element,
                    afb: None,
                }],
                afb: vec![AfbAnteil {
                    afb: *afb,
                    be: 6.0,
                    zusatz: None,
                }],
                hat_raster: false,
            })
            .collect();
        let n = 24.0;
        let q = |name: String, z: Option<String>, quote: f64| Quote {
            name,
            zusatz: z,
            erreicht: quote / 100.0 * 6.0 * n,
            moeglich: 6.0 * n,
            quote,
        };
        let mut st = Statistik {
            anzahl: 24,
            durchschnitt: Some(8.4),
            median: Some(9.0),
            minimum: Some(2.0),
            maximum: Some(14.0),
            durchschnitt_prozent: Some(58.6),
            schlecht_anzahl: 3,
            schlecht_prozent: Some(12.5),
            ..Default::default()
        };
        let verteilung = [0, 1, 1, 2, 3, 2, 4, 3, 2, 2, 1, 1, 1, 1, 0, 0];
        st.notenspiegel = (0..16)
            .map(|i| Notenstufe {
                label: format!("{:02}", 15 - i),
                anzahl: verteilung[i],
            })
            .collect();
        st.je_aufgabe = daten
            .iter()
            .map(|(nr, _, p, _)| q(format!("Aufgabe {nr}"), None, *p))
            .collect();
        st.je_afb = vec![
            q("AFB I".into(), None, 84.0),
            q("AFB II".into(), None, 63.0),
            q("AFB III".into(), None, 37.5),
        ];
        st.schwaechste = vec![
            q("Argumente abwägen".into(), Some("5".into()), 30.0),
            q("Eigenes Urteil begründen".into(), Some("6".into()), 45.0),
            q("Zielkonflikt erklären".into(), Some("1b".into()), 48.0),
        ];
        let meta = ProjektMeta {
            titel: "11.1 Klausur".into(),
            ..Default::default()
        };
        std::fs::write(ziel, auswertung_pptx(&e, &meta, &st).unwrap()).unwrap();
    }
}
