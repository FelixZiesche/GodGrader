//! Haken und Kreuze wie bei einer Korrektur mit Rotstift: Jedes
//! Bewertungselement wird an der Stelle der Schülerantwort markiert, auf die
//! sich die Bewertung stützt (das wörtliche Zitat „beleg“ der KI). Volle BE:
//! grüner Haken mit BE. Fehlende BE: rotes Kreuz mit BE und kurzer roter
//! Begründung.

/// Grün für Haken, Rot für Fehler und Begründungen.
pub const GRUEN: &str = "1E8E3E";
pub const ROT: &str = "C5221F";

/// Ein Wort der Antwort: Byte-Bereich im Text und vergleichbare Form.
struct Wort {
    start: usize,
    ende: usize,
    norm: String,
}

/// Vergleichbare Form: Kleinbuchstaben, nur Buchstaben und Ziffern,
/// ß = ss, damit kleine Abweichungen beim Zitieren nicht stören.
fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect::<String>()
        .replace('ß', "ss")
}

fn woerter(text: &str) -> Vec<Wort> {
    let mut v = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in text.char_indices() {
        if c.is_whitespace() || is_trenner(c) {
            if let Some(s) = start.take() {
                push_wort(&mut v, text, s, i);
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        push_wort(&mut v, text, s, text.len());
    }
    v
}

/// Zeichen, an denen ein Wort endet (außer Leerraum). Bindestriche und
/// Punkte in Zahlen bleiben Teil des Wortes.
fn is_trenner(c: char) -> bool {
    matches!(
        c,
        '„' | '“'
            | '”'
            | '"'
            | '‚'
            | '‘'
            | '’'
            | '('
            | ')'
            | '['
            | ']'
            | '{'
            | '}'
            | '…'
            | ';'
            | ':'
            | '!'
            | '?'
            | '|'
            | '*'
    )
}

fn push_wort(v: &mut Vec<Wort>, text: &str, s: usize, e: usize) {
    let n = norm(&text[s..e]);
    if !n.is_empty() {
        v.push(Wort {
            start: s,
            ende: e,
            norm: n,
        });
    }
}

/// Sucht das Zitat `beleg` im Text und gibt den Byte-Bereich zurück.
/// Erst wörtlich (Wort für Wort, ohne Satzzeichen und Groß-/Kleinschreibung),
/// sonst die Stelle mit den meisten Wörtern des Zitats in derselben
/// Reihenfolge. Mindestens 60 % der Wörter müssen passen, bei kurzen Zitaten
/// alle (bis 2 Wörter) bzw. alle bis auf eines (bis 4 Wörter).
pub fn stelle_finden(text: &str, beleg: &str) -> Option<(usize, usize)> {
    let (a, e) = stelle_roh(text, beleg)?;
    // Schließende Klammern und Anführungszeichen gehören noch zur Stelle
    let rest = &text[e..];
    let dazu: usize = rest
        .chars()
        .take_while(|c| {
            matches!(
                c,
                ')' | ']' | '“' | '”' | '"' | '’' | '.' | ',' | ';' | ':' | '!' | '?'
            )
        })
        .map(char::len_utf8)
        .sum();
    Some((a, e + dazu))
}

fn stelle_roh(text: &str, beleg: &str) -> Option<(usize, usize)> {
    let t = woerter(text);
    let b: Vec<String> = woerter(beleg).into_iter().map(|w| w.norm).collect();
    let n = b.len();
    if n == 0 || t.is_empty() {
        return None;
    }
    // Wörtlich
    if n <= t.len() {
        for i in 0..=t.len() - n {
            if t[i..i + n].iter().zip(&b).all(|(w, z)| &w.norm == z) {
                return Some((t[i].start, t[i + n - 1].ende));
            }
        }
    }
    let noetig = match n {
        1 | 2 => n,
        3 | 4 => n - 1,
        _ => ((n as f64) * 0.6).ceil() as usize,
    };
    let fenster = n + n / 2 + 2;
    let mut best: Option<(usize, usize, usize)> = None; // (Treffer, erstes, letztes)
    for i in 0..t.len() {
        if t[i].norm != b[0] && !b.iter().any(|z| z == &t[i].norm) {
            continue;
        }
        let mut j = 0; // Position im Zitat
        let mut treffer = 0;
        let mut letztes = i;
        for (k, w) in t.iter().enumerate().skip(i).take(fenster) {
            // nächstes passendes Zitatwort ab j suchen (Lücken im Zitat erlaubt)
            if let Some(pos) = b[j..].iter().position(|z| z == &w.norm) {
                j += pos + 1;
                treffer += 1;
                letztes = k;
                if j >= n {
                    break;
                }
            }
        }
        if treffer >= noetig && best.is_none_or(|(bt, _, _)| treffer > bt) {
            best = Some((treffer, i, letztes));
        }
    }
    best.map(|(_, a, z)| (t[a].start, t[z].ende))
}

/// Kürzt auf höchstens `max` Wörter. Gibt zurück, ob gekürzt wurde.
pub fn kurz(s: &str, max: usize) -> (String, bool) {
    let s = s.trim();
    // Nur den ersten Satz, wenn er allein schon reicht
    let woerter: Vec<&str> = s.split_whitespace().collect();
    if woerter.len() <= max {
        return (s.to_string(), false);
    }
    if let Some(p) = s.find(['.', '!', '?']) {
        let erster = &s[..=p];
        let n = erster.split_whitespace().count();
        if n >= 3 && n <= max {
            return (erster.to_string(), true);
        }
    }
    let mut t = woerter[..max].join(" ");
    t = t
        .trim_end_matches([',', ';', ':', '–', '-', ' '])
        .to_string();
    t.push_str(" …");
    (t, true)
}

/// So viele Haken wie erreichte BE, bei einer halben BE zusätzlich „½“.
pub fn haken_fuer(be: f64) -> String {
    let ganz = (be + 1e-9).floor().max(0.0) as usize;
    let mut s = "✓".repeat(ganz);
    if be - ganz as f64 >= 0.5 - 1e-9 {
        s.push('½');
    }
    s
}

/// Absätze eines Textes (durch Leerzeilen getrennt) mit ihren Byte-Bereichen.
pub fn absaetze(text: &str) -> Vec<(usize, usize)> {
    let mut v = Vec::new();
    let mut pos = 0;
    for teil in text.split("\n\n") {
        let s = pos;
        let e = pos + teil.len();
        pos = e + 2;
        let lead = teil.len() - teil.trim_start().len();
        let trail = teil.len() - teil.trim_end().len();
        if teil.trim().is_empty() {
            continue;
        }
        v.push((s + lead, e - trail));
    }
    v
}

/// Eine Markierung im Text: Bereich der Stelle und was dahinter steht.
#[derive(Debug, Clone)]
pub struct Marke {
    pub start: usize,
    pub ende: usize,
    /// Volle BE: grüner Haken, sonst rotes Kreuz und rote Stelle.
    pub voll: bool,
    /// Grüne Haken, einer je erreichter BE (siehe [`haken_fuer`]).
    pub haken: String,
    /// Text hinter den Haken, z. B. „2 BE“ oder „✗ 1 von 2 BE“.
    pub zeichen: String,
    /// Kurze Begründung (nur bei fehlenden BE), rot.
    pub grund: String,
}

/// Teilt den Text in Absätze und setzt die Markierungen als farbige Runs:
/// falsche oder unvollständige Stellen rot, dahinter ✓ (grün) bzw. ✗ mit
/// Begründung (rot). `pt`: Schriftgröße.
pub fn markierte_absaetze(
    text: &str,
    marken: &[Marke],
    pt: u32,
    hand: bool,
) -> Vec<Vec<super::docx::Run>> {
    use super::docx::Run;
    let farbig = |r: Run, f: &str| Run {
        farbe: Some(f.to_string()),
        ..r
    };
    let mut aus = Vec::new();
    for (a, e) in absaetze(text) {
        let mut schnitte = vec![a, e];
        for m in marken {
            for x in [m.start, m.ende] {
                if x > a && x < e {
                    schnitte.push(x);
                }
            }
        }
        schnitte.sort_unstable();
        schnitte.dedup();
        let mut runs: Vec<Run> = Vec::new();
        for w in schnitte.windows(2) {
            let (s, z) = (w[0], w[1]);
            let teil = &text[s..z];
            let rot = marken
                .iter()
                .any(|m| !m.voll && m.start <= s && m.ende >= z);
            let r = Run::t(teil).pt(pt);
            runs.push(if rot { farbig(r, ROT) } else { r });
            // Markierungen, deren Stelle hier endet (bzw. im Absatz endet)
            for m in marken
                .iter()
                .filter(|m| m.ende == z && m.ende > a && m.ende <= e)
            {
                let f = if m.voll { GRUEN } else { ROT };
                if !m.haken.is_empty() {
                    runs.push(farbig(Run::f(format!(" {}", m.haken)).pt(pt), GRUEN));
                }
                if !m.zeichen.is_empty() {
                    let r = Run::f(format!(" {}", m.zeichen)).pt(pt);
                    runs.push(farbig(if hand { r.hand() } else { r }, f));
                }
                if !m.grund.is_empty() {
                    let r = Run::t(format!(": {}", m.grund)).pt(pt);
                    runs.push(farbig(if hand { r.hand() } else { r }, ROT));
                }
            }
        }
        aus.push(runs);
    }
    aus
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn findet_woertlich_und_ungefaehr() {
        let t = "Die Inflation steigt, weil die Nachfrage größer ist als das Angebot.\n\nDaher sinkt die Kaufkraft.";
        let (a, e) = stelle_finden(t, "„die Nachfrage größer ist“").unwrap();
        assert_eq!(&t[a..e], "die Nachfrage größer ist");
        // Satzzeichen und Großschreibung egal
        let (a, e) = stelle_finden(t, "daher sinkt die kaufkraft").unwrap();
        assert_eq!(&t[a..e], "Daher sinkt die Kaufkraft.");
        // Kleine Abweichung (ein Wort anders)
        let (a, e) =
            stelle_finden(t, "weil die Nachfrage viel größer ist als das Angebot").unwrap();
        assert_eq!(&t[a..e], "weil die Nachfrage größer ist als das Angebot.");
        // Nicht vorhanden
        assert!(stelle_finden(t, "Arbeitslosigkeit sinkt deutlich").is_none());
        assert!(stelle_finden(t, "").is_none());
        // Mit Auslassung
        let (a, e) = stelle_finden(t, "Die Inflation steigt … Angebot").unwrap();
        assert!(t[a..e].starts_with("Die Inflation"));
    }

    #[test]
    fn klammer_gehoert_zur_stelle() {
        let t = "Viele Betriebe nutzen KI (M3). Gut (Zielkonflikt).";
        let (a, e) = stelle_finden(t, "Viele Betriebe nutzen KI (M3)").unwrap();
        assert_eq!(&t[a..e], "Viele Betriebe nutzen KI (M3).");
        let (a, e) = stelle_finden(t, "Gut (Zielkonflikt)").unwrap();
        assert_eq!(&t[a..e], "Gut (Zielkonflikt).");
    }

    #[test]
    fn zahlen_bleiben_ganz() {
        let t = "Die Quote liegt bei 5,7 % (M2), also 2.600.000 Arbeitslose.";
        let (a, e) = stelle_finden(t, "2.600.000 Arbeitslose").unwrap();
        assert_eq!(&t[a..e], "2.600.000 Arbeitslose.");
    }

    #[test]
    fn kuerzen() {
        assert_eq!(kurz("Kurz und gut.", 5), ("Kurz und gut.".into(), false));
        let (k, g) = kurz(
            "Der Fachbegriff fehlt. Nennen Sie außerdem eine Zahl aus M3, zum Beispiel 25 %.",
            6,
        );
        assert!(g);
        assert_eq!(k, "Der Fachbegriff fehlt.");
        let (k, _) = kurz("eins zwei drei vier fünf sechs sieben acht", 4);
        assert_eq!(k, "eins zwei drei vier …");
    }

    #[test]
    fn marken_als_runs() {
        let t = "Die Preise steigen.\n\nDie Kaufkraft steigt auch.";
        let m1 = stelle_finden(t, "Die Preise steigen").unwrap();
        let m2 = stelle_finden(t, "Kaufkraft steigt").unwrap();
        let marken = vec![
            Marke {
                start: m1.0,
                ende: m1.1,
                voll: true,
                haken: "✓".into(),
                zeichen: "1 BE".into(),
                grund: String::new(),
            },
            Marke {
                start: m2.0,
                ende: m2.1,
                voll: false,
                haken: String::new(),
                zeichen: "✗ 0 von 1 BE".into(),
                grund: "Sie sinkt.".into(),
            },
        ];
        let a = markierte_absaetze(t, &marken, 9, false);
        assert_eq!(a.len(), 2);
        let txt =
            |r: &Vec<super::super::docx::Run>| r.iter().map(|x| x.text.clone()).collect::<String>();
        assert_eq!(txt(&a[0]), "Die Preise steigen. ✓ 1 BE");
        assert_eq!(
            txt(&a[1]),
            "Die Kaufkraft steigt ✗ 0 von 1 BE: Sie sinkt. auch."
        );
        let rot: Vec<&str> = a[1]
            .iter()
            .filter(|r| r.farbe.as_deref() == Some(ROT))
            .map(|r| r.text.as_str())
            .collect();
        assert_eq!(
            rot,
            vec!["Kaufkraft steigt", " ✗ 0 von 1 BE", ": Sie sinkt."]
        );
        assert_eq!(a[0][1].farbe.as_deref(), Some(GRUEN));
        assert_eq!(a[0][2].farbe.as_deref(), Some(GRUEN));
    }

    #[test]
    fn so_viele_haken_wie_be() {
        assert_eq!(haken_fuer(0.0), "");
        assert_eq!(haken_fuer(2.0), "✓✓");
        assert_eq!(haken_fuer(1.5), "✓½");
        assert_eq!(haken_fuer(0.5), "½");
    }

    #[test]
    fn absaetze_mit_bereichen() {
        let t = "Erster.\n\n  Zweiter Absatz \n\n\n\nDritter";
        let v: Vec<&str> = absaetze(t).iter().map(|&(a, e)| &t[a..e]).collect();
        assert_eq!(v, vec!["Erster.", "Zweiter Absatz", "Dritter"]);
    }
}
