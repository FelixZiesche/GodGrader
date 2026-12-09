//! Feste Seitenaufteilung für den Korrekturbogen: Höhen werden mit den
//! Zeichenbreiten von Google Sans und festem Zeilenabstand geschätzt, die
//! Seitenwechsel als harte Umbrüche gesetzt und der Bogen mit Leerseiten auf
//! eine feste Seitenzahl aufgefüllt. So kann man alle Bögen am Stück drucken.

use super::docx::{
    groesste, zeilenhoehe, Block, Doc, Run, Tabelle, BREITE, MINI_ABSATZ, NACH_STANDARD,
};

/// Nutzbare Seitenhöhe in Twips (A4 minus Ränder oben und unten).
pub const SEITENHOEHE: u32 = 16838 - 567 - 567;
/// Davon verplanen wir höchstens so viel. Der Rest ist Reserve für
/// Abweichungen bei Schrift und Umbruch in Word.
pub const BUDGET: u32 = SEITENHOEHE * 90 / 100;
/// Zuschlag auf die geschätzten Textbreiten (Prozent).
const BREITEN_ZUSCHLAG: f64 = 1.06;

// Erzeugt aus fonts/GoogleSans-*.ttf (Regular/Bold), Breite in 1/1000 em.
const ZEICHEN: [(char, u16, u16); 504] = [
    (' ', 232, 234),
    ('!', 236, 284),
    ('"', 320, 395),
    ('#', 640, 670),
    ('$', 540, 570),
    ('%', 828, 858),
    ('&', 623, 658),
    ('\'', 177, 223),
    ('(', 321, 357),
    (')', 321, 357),
    ('*', 425, 462),
    ('+', 556, 581),
    (',', 236, 284),
    ('-', 439, 463),
    ('.', 236, 284),
    ('/', 300, 346),
    ('0', 643, 672),
    ('1', 430, 460),
    ('2', 524, 554),
    ('3', 533, 578),
    ('4', 591, 624),
    ('5', 559, 575),
    ('6', 555, 577),
    ('7', 527, 555),
    ('8', 550, 604),
    ('9', 555, 577),
    (':', 236, 284),
    (';', 236, 284),
    ('<', 495, 529),
    ('=', 566, 593),
    ('>', 495, 529),
    ('?', 487, 512),
    ('@', 882, 895),
    ('A', 670, 722),
    ('B', 600, 641),
    ('C', 736, 745),
    ('D', 701, 736),
    ('E', 544, 586),
    ('F', 529, 571),
    ('G', 806, 818),
    ('H', 696, 733),
    ('I', 243, 297),
    ('J', 530, 567),
    ('K', 627, 685),
    ('L', 505, 547),
    ('M', 864, 899),
    ('N', 706, 741),
    ('O', 822, 838),
    ('P', 574, 608),
    ('Q', 822, 838),
    ('R', 591, 639),
    ('S', 555, 582),
    ('T', 530, 579),
    ('U', 667, 700),
    ('V', 633, 686),
    ('W', 944, 981),
    ('X', 619, 682),
    ('Y', 585, 633),
    ('Z', 570, 608),
    ('[', 316, 365),
    ('\\', 300, 346),
    (']', 316, 365),
    ('^', 463, 513),
    ('_', 476, 499),
    ('`', 397, 443),
    ('a', 531, 560),
    ('b', 600, 628),
    ('c', 540, 567),
    ('d', 600, 628),
    ('e', 561, 584),
    ('f', 362, 392),
    ('g', 595, 622),
    ('h', 562, 600),
    ('i', 209, 257),
    ('j', 209, 257),
    ('k', 504, 557),
    ('l', 209, 257),
    ('m', 873, 908),
    ('n', 559, 597),
    ('o', 594, 613),
    ('p', 600, 628),
    ('q', 600, 628),
    ('r', 370, 421),
    ('s', 471, 503),
    ('t', 364, 415),
    ('u', 559, 597),
    ('v', 508, 572),
    ('w', 775, 832),
    ('x', 473, 522),
    ('y', 508, 570),
    ('z', 486, 508),
    ('{', 311, 335),
    ('|', 235, 282),
    ('}', 311, 335),
    ('~', 534, 563),
    ('\u{a0}', 232, 234),
    ('¡', 236, 284),
    ('¢', 529, 551),
    ('£', 523, 547),
    ('¤', 609, 626),
    ('¥', 570, 636),
    ('¦', 235, 282),
    ('§', 544, 575),
    ('¨', 392, 452),
    ('©', 530, 532),
    ('ª', 472, 493),
    ('«', 546, 608),
    ('¬', 571, 610),
    ('®', 530, 532),
    ('¯', 399, 416),
    ('°', 322, 323),
    ('±', 542, 567),
    ('²', 298, 315),
    ('³', 318, 333),
    ('´', 397, 443),
    ('µ', 629, 675),
    ('¶', 612, 641),
    ('·', 236, 284),
    ('¸', 403, 411),
    ('¹', 233, 270),
    ('º', 513, 533),
    ('»', 546, 608),
    ('¼', 677, 717),
    ('½', 718, 754),
    ('¾', 770, 787),
    ('¿', 462, 487),
    ('À', 670, 722),
    ('Á', 670, 722),
    ('Â', 670, 722),
    ('Ã', 670, 722),
    ('Ä', 670, 722),
    ('Å', 670, 722),
    ('Æ', 953, 1006),
    ('Ç', 736, 745),
    ('È', 544, 586),
    ('É', 544, 586),
    ('Ê', 544, 586),
    ('Ë', 544, 586),
    ('Ì', 243, 297),
    ('Í', 243, 297),
    ('Î', 243, 297),
    ('Ï', 243, 297),
    ('Ð', 713, 752),
    ('Ñ', 706, 741),
    ('Ò', 822, 838),
    ('Ó', 822, 838),
    ('Ô', 822, 838),
    ('Õ', 822, 838),
    ('Ö', 822, 838),
    ('×', 544, 623),
    ('Ø', 822, 838),
    ('Ù', 667, 700),
    ('Ú', 667, 700),
    ('Û', 667, 700),
    ('Ü', 667, 700),
    ('Ý', 585, 633),
    ('Þ', 574, 608),
    ('ß', 553, 584),
    ('à', 531, 560),
    ('á', 531, 560),
    ('â', 531, 560),
    ('ã', 531, 560),
    ('ä', 531, 560),
    ('å', 531, 560),
    ('æ', 919, 920),
    ('ç', 540, 567),
    ('è', 561, 584),
    ('é', 561, 584),
    ('ê', 561, 584),
    ('ë', 561, 584),
    ('ì', 209, 257),
    ('í', 209, 257),
    ('î', 209, 257),
    ('ï', 209, 257),
    ('ð', 566, 575),
    ('ñ', 559, 597),
    ('ò', 594, 613),
    ('ó', 594, 613),
    ('ô', 594, 613),
    ('õ', 594, 613),
    ('ö', 594, 613),
    ('÷', 542, 567),
    ('ø', 594, 613),
    ('ù', 559, 597),
    ('ú', 559, 597),
    ('û', 559, 597),
    ('ü', 559, 597),
    ('ý', 508, 570),
    ('þ', 600, 628),
    ('ÿ', 508, 570),
    ('Ā', 670, 722),
    ('ā', 531, 560),
    ('Ă', 670, 722),
    ('ă', 531, 560),
    ('Ą', 670, 722),
    ('ą', 531, 560),
    ('Ć', 736, 745),
    ('ć', 540, 567),
    ('Ĉ', 736, 745),
    ('ĉ', 540, 567),
    ('Ċ', 736, 745),
    ('ċ', 540, 567),
    ('Č', 736, 745),
    ('č', 540, 567),
    ('Ď', 701, 736),
    ('ď', 600, 628),
    ('Đ', 718, 751),
    ('đ', 600, 628),
    ('Ē', 544, 586),
    ('ē', 561, 584),
    ('Ĕ', 544, 586),
    ('ĕ', 561, 584),
    ('Ė', 544, 586),
    ('ė', 561, 584),
    ('Ę', 544, 586),
    ('ę', 561, 584),
    ('Ě', 544, 586),
    ('ě', 561, 584),
    ('Ĝ', 806, 818),
    ('ĝ', 595, 622),
    ('Ğ', 806, 818),
    ('ğ', 595, 622),
    ('Ġ', 806, 818),
    ('ġ', 595, 622),
    ('Ģ', 806, 818),
    ('ģ', 595, 622),
    ('Ĥ', 696, 733),
    ('ĥ', 562, 600),
    ('Ħ', 696, 741),
    ('ħ', 561, 599),
    ('Ĩ', 243, 297),
    ('ĩ', 209, 257),
    ('Ī', 243, 297),
    ('ī', 209, 257),
    ('Ĭ', 243, 297),
    ('ĭ', 209, 257),
    ('Į', 243, 297),
    ('į', 209, 257),
    ('İ', 243, 297),
    ('ı', 209, 257),
    ('Ĳ', 773, 864),
    ('ĳ', 418, 514),
    ('Ĵ', 530, 567),
    ('ĵ', 209, 257),
    ('Ķ', 627, 685),
    ('ķ', 504, 557),
    ('ĸ', 504, 557),
    ('Ĺ', 505, 547),
    ('ĺ', 209, 257),
    ('Ļ', 505, 547),
    ('ļ', 209, 257),
    ('Ľ', 505, 547),
    ('ľ', 209, 257),
    ('Ŀ', 505, 547),
    ('ŀ', 377, 377),
    ('Ł', 547, 592),
    ('ł', 302, 374),
    ('Ń', 706, 741),
    ('ń', 559, 597),
    ('Ņ', 706, 741),
    ('ņ', 559, 597),
    ('Ň', 706, 741),
    ('ň', 559, 597),
    ('Ŋ', 686, 710),
    ('ŋ', 559, 597),
    ('Ō', 822, 838),
    ('ō', 594, 613),
    ('Ŏ', 822, 838),
    ('ŏ', 594, 613),
    ('Ő', 822, 838),
    ('ő', 594, 613),
    ('Œ', 1158, 1153),
    ('œ', 1001, 996),
    ('Ŕ', 591, 639),
    ('ŕ', 370, 421),
    ('Ŗ', 591, 639),
    ('ŗ', 370, 421),
    ('Ř', 591, 639),
    ('ř', 370, 421),
    ('Ś', 555, 582),
    ('ś', 471, 503),
    ('Ŝ', 555, 582),
    ('ŝ', 471, 503),
    ('Ş', 555, 582),
    ('ş', 471, 503),
    ('Š', 555, 582),
    ('š', 471, 503),
    ('Ţ', 530, 579),
    ('ţ', 364, 415),
    ('Ť', 530, 579),
    ('ť', 364, 415),
    ('Ŧ', 530, 579),
    ('ŧ', 364, 415),
    ('Ũ', 667, 700),
    ('ũ', 559, 597),
    ('Ū', 667, 700),
    ('ū', 559, 597),
    ('Ŭ', 667, 700),
    ('ŭ', 559, 597),
    ('Ů', 667, 700),
    ('ů', 559, 597),
    ('Ű', 667, 700),
    ('ű', 559, 597),
    ('Ų', 667, 700),
    ('ų', 559, 597),
    ('Ŵ', 944, 981),
    ('ŵ', 775, 832),
    ('Ŷ', 585, 633),
    ('ŷ', 508, 570),
    ('Ÿ', 585, 633),
    ('Ź', 570, 608),
    ('ź', 486, 508),
    ('Ż', 570, 608),
    ('ż', 486, 508),
    ('Ž', 570, 608),
    ('ž', 486, 508),
    ('Ɓ', 750, 779),
    ('Ɔ', 736, 745),
    ('Ɗ', 851, 874),
    ('Ə', 779, 816),
    ('Ɛ', 583, 609),
    ('ƒ', 573, 624),
    ('Ƙ', 691, 732),
    ('ƙ', 504, 557),
    ('Ơ', 822, 838),
    ('ơ', 594, 613),
    ('Ư', 679, 736),
    ('ư', 600, 653),
    ('Ƴ', 694, 750),
    ('ƴ', 569, 634),
    ('Ǎ', 670, 722),
    ('ǎ', 531, 560),
    ('Ǻ', 670, 722),
    ('ǻ', 531, 560),
    ('Ǽ', 953, 1006),
    ('ǽ', 919, 920),
    ('Ǿ', 822, 838),
    ('ǿ', 594, 613),
    ('Ș', 555, 582),
    ('ș', 471, 503),
    ('Ț', 530, 579),
    ('ț', 364, 415),
    ('ȷ', 209, 257),
    ('ʹ', 280, 328),
    ('͵', 280, 328),
    ('ͺ', 397, 438),
    (';', 236, 284),
    ('΄', 381, 451),
    ('΅', 489, 558),
    ('Ά', 670, 722),
    ('·', 236, 284),
    ('Έ', 663, 780),
    ('Ή', 815, 927),
    ('Ί', 362, 491),
    ('Ό', 901, 992),
    ('Ύ', 748, 871),
    ('Ώ', 855, 950),
    ('ΐ', 297, 350),
    ('Α', 670, 722),
    ('Β', 600, 641),
    ('Γ', 499, 541),
    ('Δ', 672, 722),
    ('Ε', 544, 586),
    ('Ζ', 570, 608),
    ('Η', 696, 733),
    ('Θ', 822, 838),
    ('Ι', 243, 297),
    ('Κ', 616, 673),
    ('Λ', 670, 722),
    ('Μ', 864, 899),
    ('Ν', 706, 741),
    ('Ξ', 572, 610),
    ('Ο', 822, 838),
    ('Π', 679, 721),
    ('Ρ', 574, 608),
    ('Σ', 560, 600),
    ('Τ', 530, 579),
    ('Υ', 585, 633),
    ('Φ', 792, 855),
    ('Χ', 619, 682),
    ('Ψ', 753, 808),
    ('Ω', 766, 786),
    ('Ϊ', 243, 297),
    ('Ϋ', 585, 633),
    ('ά', 667, 702),
    ('έ', 500, 512),
    ('ή', 559, 597),
    ('ί', 297, 350),
    ('ΰ', 555, 593),
    ('α', 667, 702),
    ('β', 601, 628),
    ('γ', 508, 572),
    ('δ', 569, 592),
    ('ε', 500, 512),
    ('ζ', 460, 494),
    ('η', 559, 597),
    ('θ', 591, 615),
    ('ι', 297, 350),
    ('κ', 504, 557),
    ('λ', 507, 570),
    ('μ', 629, 675),
    ('ν', 508, 572),
    ('ξ', 476, 492),
    ('ο', 594, 613),
    ('π', 695, 730),
    ('ρ', 596, 624),
    ('ς', 537, 564),
    ('σ', 625, 644),
    ('τ', 486, 539),
    ('υ', 555, 593),
    ('φ', 715, 760),
    ('χ', 488, 549),
    ('ψ', 703, 763),
    ('ω', 824, 833),
    ('ϊ', 297, 350),
    ('ϋ', 555, 593),
    ('ό', 594, 613),
    ('ύ', 555, 593),
    ('ώ', 824, 833),
    ('Ϗ', 627, 700),
    ('ϗ', 515, 576),
    ('‐', 441, 465),
    ('‑', 441, 465),
    ('–', 600, 625),
    ('—', 900, 931),
    ('―', 1032, 1070),
    ('‘', 222, 267),
    ('’', 222, 267),
    ('‚', 222, 267),
    ('“', 391, 486),
    ('”', 391, 486),
    ('„', 391, 476),
    ('†', 432, 461),
    ('‡', 432, 461),
    ('•', 379, 419),
    ('…', 696, 768),
    ('‰', 1093, 1114),
    ('‱', 1358, 1370),
    ('′', 272, 340),
    ('″', 452, 544),
    ('‹', 346, 385),
    ('›', 346, 385),
    ('‼', 456, 533),
    ('⁂', 865, 912),
    ('⁃', 392, 416),
    ('⁄', 171, 190),
    ('⁇', 949, 987),
    ('⁈', 706, 774),
    ('⁉', 695, 761),
    ('⁎', 425, 462),
    ('⁏', 229, 260),
    ('⁑', 399, 446),
    ('⁕', 652, 685),
    ('⁰', 367, 383),
    ('⁴', 338, 360),
    ('⁵', 310, 319),
    ('⁶', 318, 328),
    ('⁷', 293, 307),
    ('⁸', 311, 322),
    ('⁹', 318, 328),
    ('₀', 367, 383),
    ('₁', 233, 270),
    ('₂', 298, 315),
    ('₃', 318, 333),
    ('₄', 338, 360),
    ('₅', 310, 319),
    ('₆', 318, 328),
    ('₇', 293, 307),
    ('₈', 311, 322),
    ('₉', 318, 328),
    ('€', 634, 662),
    ('←', 1074, 1123),
    ('↑', 451, 559),
    ('→', 1074, 1123),
    ('↓', 451, 559),
    ('↖', 762, 792),
    ('↗', 762, 792),
    ('↘', 762, 792),
    ('↙', 762, 792),
    ('⇄', 1092, 1142),
    ('∂', 565, 576),
    ('∆', 662, 704),
    ('∏', 672, 712),
    ('∑', 570, 608),
    ('−', 556, 581),
    ('∕', 300, 346),
    ('√', 678, 730),
    ('∞', 737, 748),
    ('∫', 341, 355),
    ('≈', 534, 563),
    ('≠', 566, 593),
    ('≤', 495, 529),
    ('≥', 495, 529),
    ('⋅', 268, 314),
    ('⋯', 698, 770),
    ('■', 856, 860),
    ('□', 856, 860),
    ('▲', 870, 870),
    ('△', 870, 870),
    ('◊', 529, 553),
    ('○', 834, 836),
    ('◌', 687, 687),
    ('●', 834, 836),
    ('✓', 934, 934),
];

/// Ist das Zeichen in der eingebetteten Schrift vorhanden?
pub fn hat_zeichen(c: char) -> bool {
    ZEICHEN.binary_search_by(|(z, _, _)| z.cmp(&c)).is_ok()
}

/// Zeichenbreite in 1/1000 em.
fn zeichen(c: char, fett: bool) -> u32 {
    // ✗ zeichnet die PDF wie von Hand, so breit wie ✓ (siehe pdf::handzeichen)
    let c = if matches!(c, '✗' | '✘') { '✓' } else { c };
    match ZEICHEN.binary_search_by(|(z, _, _)| z.cmp(&c)) {
        Ok(i) => {
            let (_, r, b) = ZEICHEN[i];
            (if fett { b } else { r }) as u32
        }
        // ✗ und andere Symbole kommen aus Ersatzschriften
        Err(_) => 950,
    }
}

/// Ist das Zeichen in der Handschrift vorhanden?
pub fn hat_hand_zeichen(c: char) -> bool {
    super::hand_breiten::HAND_ZEICHEN
        .binary_search_by(|(z, _)| z.cmp(&c))
        .is_ok()
}

/// Breite eines Zeichens eines Runs in Twips (ohne Zuschlag), auch für
/// Handschrift.
pub fn zeichen_twips_run(c: char, r: &Run, halbpunkte: u32) -> f64 {
    if r.hand && !matches!(c, '✓' | '✗' | '✘' | '\t') {
        let t = super::hand_breiten::HAND_ZEICHEN;
        if let Ok(i) = t.binary_search_by(|(z, _)| z.cmp(&c)) {
            return t[i].1 as f64 / 1000.0 * halbpunkte as f64 * 10.0;
        }
    }
    zeichen_twips(c, r.fett, halbpunkte)
}

/// Breite eines Zeichens in Twips (ohne Zuschlag).
pub fn zeichen_twips(c: char, fett: bool, halbpunkte: u32) -> f64 {
    if c == '\t' {
        return 709.0;
    }
    zeichen(c, fett) as f64 / 1000.0 * halbpunkte as f64 * 10.0
}

/// Breite eines Runs in Twips (ohne Zuschlag), z. B. zum Zeichnen.
pub fn breite_twips(r: &Run) -> f64 {
    let hp = r.groesse.unwrap_or(22);
    r.text.chars().map(|c| zeichen_twips_run(c, r, hp)).sum()
}

/// Bricht die Runs in Zeilen für eine Spalte der Breite `breite` (Twips) um,
/// wie Word an Leerzeichen. Jede Zeile besteht aus Runs mit derselben
/// Auszeichnung wie die Eingabe. `\n` beginnt eine neue Zeile.
pub fn umbrechen(runs: &[Run], breite: u32) -> Vec<Vec<Run>> {
    let breite = breite.max(200) as f64;
    let mut zeilen: Vec<Vec<Run>> = vec![vec![]];
    let mut zeile_b = 0.0;
    let mut wort: Vec<(char, f64, usize)> = Vec::new();
    // Zeichen an die letzte Zeile hängen (gleiche Auszeichnung zusammenfassen)
    fn anhaengen(zeile: &mut Vec<Run>, r: &Run, c: char) {
        if let Some(letzt) = zeile.last_mut() {
            if letzt.fett == r.fett
                && letzt.kursiv == r.kursiv
                && letzt.groesse == r.groesse
                && letzt.farbe == r.farbe
                && letzt.hand == r.hand
            {
                letzt.text.push(c);
                return;
            }
        }
        zeile.push(Run {
            text: c.to_string(),
            ..r.clone()
        });
    }
    fn ende_trimmen(zeile: &mut Vec<Run>) {
        while let Some(l) = zeile.last_mut() {
            let t = l.text.trim_end_matches(' ').len();
            l.text.truncate(t);
            if l.text.is_empty() {
                zeile.pop();
            } else {
                break;
            }
        }
    }
    let wort_setzen =
        |wort: &mut Vec<(char, f64, usize)>, zeilen: &mut Vec<Vec<Run>>, zeile_b: &mut f64| {
            if wort.is_empty() {
                return;
            }
            let wb: f64 = wort.iter().map(|w| w.1).sum();
            if *zeile_b > 0.0 && *zeile_b + wb > breite {
                ende_trimmen(zeilen.last_mut().unwrap());
                zeilen.push(vec![]);
                *zeile_b = 0.0;
            }
            for &(c, w, ri) in wort.iter() {
                // Überlange Wörter brechen hart
                if *zeile_b > 0.0 && *zeile_b + w > breite {
                    zeilen.push(vec![]);
                    *zeile_b = 0.0;
                }
                anhaengen(zeilen.last_mut().unwrap(), &runs[ri], c);
                *zeile_b += w;
            }
            wort.clear();
        };
    for (ri, r) in runs.iter().enumerate() {
        let hp = r.groesse.unwrap_or(22);
        for c in r.text.chars() {
            let w = zeichen_twips_run(c, r, hp) * BREITEN_ZUSCHLAG;
            match c {
                '\n' => {
                    wort_setzen(&mut wort, &mut zeilen, &mut zeile_b);
                    ende_trimmen(zeilen.last_mut().unwrap());
                    zeilen.push(vec![]);
                    zeile_b = 0.0;
                }
                ' ' => {
                    wort_setzen(&mut wort, &mut zeilen, &mut zeile_b);
                    if zeile_b > 0.0 {
                        anhaengen(zeilen.last_mut().unwrap(), r, ' ');
                        zeile_b += w;
                    }
                }
                _ => wort.push((c, w, ri)),
            }
        }
    }
    wort_setzen(&mut wort, &mut zeilen, &mut zeile_b);
    ende_trimmen(zeilen.last_mut().unwrap());
    zeilen
}

/// Anzahl Zeilen, die die Runs in einer Spalte der Breite `breite`
/// (Twips) brauchen.
pub fn zeilen(runs: &[Run], breite: u32) -> u32 {
    (umbrechen(runs, breite).len() as u32).max(1)
}

pub fn zellraender(t: &Tabelle) -> (u32, u32) {
    if t.eng {
        (40, 10)
    } else {
        (85, 30)
    }
}

/// Höhen der Tabellenzeilen (Kopf zuerst, wenn vorhanden).
pub fn zeilenhoehen(t: &Tabelle) -> (Option<u32>, Vec<u32>) {
    let (lr, ob) = zellraender(t);
    let zeile = |zellen: &[super::docx::Zelle], kopf: bool| -> u32 {
        let mut spalte = 0usize;
        let mut max = 0;
        for c in zellen {
            let span = c.spannen.max(1) as usize;
            let w: u32 = t.breiten.iter().skip(spalte).take(span).sum();
            spalte += span;
            let runs: Vec<Run> = c
                .runs
                .iter()
                .cloned()
                .map(|mut r| {
                    r.fett |= kopf;
                    r
                })
                .collect();
            let h = zeilen(&runs, w.saturating_sub(2 * lr)) * zeilenhoehe(groesste(&runs));
            max = max.max(h);
        }
        // Zellränder und Linie
        max + 2 * ob + 15
    };
    let kopf = (!t.kopf.is_empty()).then(|| zeile(&t.kopf, true));
    (kopf, t.zeilen.iter().map(|z| zeile(z, false)).collect())
}

/// Geschätzte Höhe eines Bausteins in Twips.
pub fn hoehe(b: &Block) -> u32 {
    match b {
        Block::Absatz {
            runs, vor, nach, ..
        } => {
            vor + nach.unwrap_or(NACH_STANDARD) + zeilen(runs, BREITE) * zeilenhoehe(groesste(runs))
        }
        Block::Tabelle(t) => {
            let (k, z) = zeilenhoehen(t);
            k.unwrap_or(0) + z.iter().sum::<u32>() + MINI_ABSATZ
        }
        Block::Seitenumbruch | Block::Seitenanfang => MINI_ABSATZ,
    }
}

/// Mindesthöhe, die vom Baustein auf derselben Seite stehen muss
/// (bei Tabellen Kopf und erste Zeile).
fn mindesthoehe(b: &Block) -> u32 {
    match b {
        Block::Tabelle(t) => {
            let (k, z) = zeilenhoehen(t);
            k.unwrap_or(0) + z.first().copied().unwrap_or(0) + MINI_ABSATZ
        }
        _ => hoehe(b),
    }
}

/// Teilt die Bausteine in Seiten auf. Tabellen werden zwischen Zeilen
/// geteilt, der Tabellenkopf wird wiederholt.
pub fn seiten(bloecke: &[Block]) -> Vec<Vec<Block>> {
    let mut seiten: Vec<Vec<Block>> = vec![vec![]];
    let mut h = 0u32;
    let neue_seite = |seiten: &mut Vec<Vec<Block>>, h: &mut u32| {
        seiten.push(vec![]);
        *h = MINI_ABSATZ;
    };
    let mut i = 0;
    while i < bloecke.len() {
        let b = &bloecke[i];
        match b {
            Block::Seitenumbruch | Block::Seitenanfang => {
                neue_seite(&mut seiten, &mut h);
            }
            Block::Absatz { mit_naechstem, .. } => {
                let mut bedarf = hoehe(b);
                if *mit_naechstem {
                    // Überschriften nicht allein unten auf der Seite lassen
                    let mut j = i + 1;
                    while let Some(n) = bloecke.get(j) {
                        let mit = matches!(
                            n,
                            Block::Absatz {
                                mit_naechstem: true,
                                ..
                            }
                        );
                        bedarf += if mit { hoehe(n) } else { mindesthoehe(n) };
                        if !mit {
                            break;
                        }
                        j += 1;
                    }
                }
                if h + bedarf > BUDGET && !seiten.last().unwrap().is_empty() {
                    neue_seite(&mut seiten, &mut h);
                }
                h += hoehe(b);
                seiten.last_mut().unwrap().push(b.clone());
            }
            Block::Tabelle(t) => {
                let (k, z) = zeilenhoehen(t);
                let k = k.unwrap_or(0);
                let mut rest: Vec<usize> = (0..t.zeilen.len()).collect();
                loop {
                    let mut stueck = Vec::new();
                    let mut hh = k + MINI_ABSATZ;
                    for &r in &rest {
                        if h + hh + z[r] > BUDGET && !(stueck.is_empty() && h <= MINI_ABSATZ) {
                            break;
                        }
                        hh += z[r];
                        stueck.push(r);
                    }
                    if stueck.is_empty() {
                        // Passt nicht einmal eine Zeile: neue Seite
                        neue_seite(&mut seiten, &mut h);
                        continue;
                    }
                    rest.drain(..stueck.len());
                    let mut teil = t.clone();
                    teil.zeilen = stueck.iter().map(|&r| t.zeilen[r].clone()).collect();
                    seiten.last_mut().unwrap().push(Block::Tabelle(teil));
                    h += hh;
                    if rest.is_empty() {
                        break;
                    }
                    neue_seite(&mut seiten, &mut h);
                }
            }
        }
        i += 1;
    }
    seiten
}

/// Setzt feste Seitenwechsel und füllt mit Leerseiten auf ein Vielfaches
/// von `je` Seiten auf. Gibt die Zahl der Seiten mit Inhalt zurück.
pub fn fest_aufteilen(d: &mut Doc, je: usize) -> usize {
    let s = seiten(&d.bloecke);
    let n = s.len();
    let mut neu = Vec::new();
    for (i, seite) in s.into_iter().enumerate() {
        if i > 0 {
            neu.push(Block::Seitenanfang);
        }
        neu.extend(seite);
    }
    let ziel = n.div_ceil(je.max(1)) * je.max(1);
    for _ in n..ziel {
        neu.push(Block::Seitenanfang);
    }
    d.bloecke = neu;
    d.exakt = true;
    n
}

/// Geschätzte Höhe je Seite eines fest aufgeteilten Dokuments (für Tests).
pub fn seitenhoehen(d: &Doc) -> Vec<u32> {
    let mut v = vec![0];
    for b in &d.bloecke {
        if matches!(b, Block::Seitenanfang) {
            v.push(MINI_ABSATZ);
        } else {
            *v.last_mut().unwrap() += hoehe(b);
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::docx::Zelle;

    #[test]
    fn zeichentabelle_sortiert() {
        assert!(ZEICHEN.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn zeilen_umbrechen() {
        assert_eq!(zeilen(&[Run::t("kurz")], BREITE), 1);
        assert_eq!(zeilen(&[Run::t("a\nb\nc")], BREITE), 3);
        let lang = "Wort ".repeat(200);
        let n = zeilen(&[Run::t(lang.clone())], BREITE);
        // 11 pt, ~2,6 mm je Zeichen: etwa 65 Zeichen je Zeile
        assert!((12..=20).contains(&n), "{n}");
        assert!(zeilen(&[Run::t(lang)], BREITE / 2) > n);
    }

    #[test]
    fn auffuellen_auf_vier_seiten() {
        let mut d = Doc::neu();
        d.titel("Titel");
        d.text("Ein Absatz");
        assert_eq!(fest_aufteilen(&mut d, 4), 1);
        let anfaenge = d
            .bloecke
            .iter()
            .filter(|b| matches!(b, Block::Seitenanfang))
            .count();
        assert_eq!(anfaenge, 3);
        assert!(d.exakt);
    }

    #[test]
    fn lange_tabelle_wird_geteilt() {
        let mut d = Doc::neu();
        d.tabelle(&Tabelle {
            breiten: vec![BREITE],
            kopf: vec![Zelle::t("Kopf")],
            zeilen: (0..120)
                .map(|i| vec![Zelle::t(format!("Zeile {i}"))])
                .collect(),
            ..Default::default()
        });
        let s = seiten(&d.bloecke);
        assert!(s.len() >= 2);
        for seite in &s {
            let h: u32 = seite.iter().map(hoehe).sum();
            assert!(h <= BUDGET, "{h}");
            // Kopf auf jeder Seite
            assert!(matches!(&seite[0], Block::Tabelle(t) if !t.kopf.is_empty()));
        }
        let zeilen_gesamt: usize = s
            .iter()
            .flatten()
            .map(|b| match b {
                Block::Tabelle(t) => t.zeilen.len(),
                _ => 0,
            })
            .sum();
        assert_eq!(zeilen_gesamt, 120);
    }
}
