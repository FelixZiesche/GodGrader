//! Bewertungsstrenge je Anforderungsbereich.
//!
//! Die Lehrkraft stellt für AFB I, II und III je eine Stufe von „deutlich
//! großzügiger“ (−2) bis „deutlich strenger“ (+2) ein. Die KI bekommt dazu
//! eine Anweisung im Nutzertext der Bewertung und vergibt die BE neu. Es
//! wird nichts pauschal hochgerechnet.

use serde::{Deserialize, Serialize};

use crate::ewh::Afb;

/// Stufe je AFB: −2 deutlich großzügiger … 0 normal … +2 deutlich strenger.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct Strenge {
    pub afb_i: i8,
    pub afb_ii: i8,
    pub afb_iii: i8,
}

impl Strenge {
    pub fn stufe(&self, afb: Afb) -> i8 {
        match afb {
            Afb::I => self.afb_i,
            Afb::II => self.afb_ii,
            Afb::III => self.afb_iii,
        }
        .clamp(-2, 2)
    }

    pub fn begrenzt(self) -> Self {
        Strenge {
            afb_i: self.afb_i.clamp(-2, 2),
            afb_ii: self.afb_ii.clamp(-2, 2),
            afb_iii: self.afb_iii.clamp(-2, 2),
        }
    }

    pub fn ist_normal(&self) -> bool {
        self.begrenzt() == Strenge::default()
    }
}

/// Kurzname der Stufe, wie in der Oberfläche.
pub fn stufe_name(stufe: i8) -> &'static str {
    match stufe.clamp(-2, 2) {
        -2 => "deutlich großzügiger",
        -1 => "etwas großzügiger",
        0 => "normal",
        1 => "etwas strenger",
        _ => "deutlich strenger",
    }
}

/// Anweisung an das Bewerten-Modell für eine Stufe. `None` bei „normal“.
pub fn anweisung(stufe: i8) -> Option<&'static str> {
    match stufe.clamp(-2, 2) {
        -2 => Some(
            "Deutlich großzügiger werten. Ist der Kern der erwarteten Leistung erkennbar, gibt es die volle BE, auch wenn Begründung, Fachsprache, Gewichtung oder Urteil knapp, unvollständig oder unbeholfen formuliert sind. Teilleistungen großzügig anrechnen und im Zweifel zugunsten des Schülers entscheiden. Ein eigenständiges, nachvollziehbar begründetes Urteil ist voll zu werten, auch wenn es vom Erwartungshorizont abweicht.",
        ),
        -1 => Some(
            "Etwas großzügiger werten. Kleine Lücken in Begründung, Fachsprache oder Struktur kosten keine BE, solange der Gedanke erkennbar und sachlich richtig ist. Teilleistungen eher aufrunden. Ein nachvollziehbar begründetes eigenes Urteil zählt wie das erwartete.",
        ),
        0 => None,
        1 => Some(
            "Etwas strenger werten. Volle BE nur, wenn die Leistung vollständig, fachsprachlich korrekt und begründet ist. Behauptungen ohne Begründung oder ohne Bezug zum Material bekommen höchstens die Hälfte der BE.",
        ),
        _ => Some(
            "Deutlich strenger werten. Volle BE nur bei vollständiger, präziser, fachsprachlich sicherer und schlüssig begründeter Leistung mit Materialbezug. Jede Lücke, Ungenauigkeit oder fehlende Begründung kostet BE. Teilleistungen eher abrunden.",
        ),
    }
}

/// Abschnitt für den Nutzertext der Bewertung. Leer, wenn für alle
/// betroffenen AFB „normal“ gilt.
pub fn abschnitt(strenge: &Strenge, afbs: &[Afb]) -> String {
    let zeilen: Vec<String> = afbs
        .iter()
        .filter_map(|&a| anweisung(strenge.stufe(a)).map(|t| format!("- AFB {a:?}: {t}")))
        .collect();
    if zeilen.is_empty() {
        return String::new();
    }
    let mut t = String::from(
        "\n## Bewertungsstrenge der Lehrkraft\n\nDie Lehrkraft wünscht für diese Anforderungsbereiche einen anderen Maßstab als üblich. Vergib die BE der betroffenen Elemente entsprechend neu:\n",
    );
    for z in zeilen {
        t.push_str(&z);
        t.push('\n');
    }
    t.push_str("Auch großzügig gilt: BE nur für Inhalte, die in der Abschrift tatsächlich stehen. Was fehlt, wird nicht ergänzt.\n");
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_ergibt_keinen_abschnitt() {
        let s = Strenge::default();
        assert!(s.ist_normal());
        assert!(abschnitt(&s, &[Afb::I, Afb::II, Afb::III]).is_empty());
    }

    #[test]
    fn nur_betroffene_afb() {
        let s = Strenge {
            afb_iii: -1,
            afb_i: 2,
            ..Default::default()
        };
        let t = abschnitt(&s, &[Afb::II, Afb::III]);
        assert!(t.contains("AFB III: Etwas großzügiger"));
        assert!(!t.contains("AFB I:"));
        assert!(!t.contains("AFB II:"));
        assert!(t.contains("tatsächlich stehen"));
        assert!(abschnitt(&s, &[Afb::II]).is_empty());
    }

    #[test]
    fn werte_werden_begrenzt() {
        let s = Strenge {
            afb_iii: -9,
            ..Default::default()
        };
        assert_eq!(s.stufe(Afb::III), -2);
        assert_eq!(s.begrenzt().afb_iii, -2);
        assert_eq!(stufe_name(5), "deutlich strenger");
    }
}
