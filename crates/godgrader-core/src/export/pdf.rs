//! PDF aus einem [`Doc`]: eigener Satz mit PDFium und eingebetteter
//! Google Sans (Teilmenge, OFL). Gleiche Seitenränder und Schriftgrößen
//! wie die Word-Ausgaben. Absätze werden zeilenweise, Tabellen
//! zeilenweise auf Folgeseiten umbrochen (Tabellenkopf wird wiederholt).

use pdfium_render::prelude::*;

use super::docx::{
    groesste, zeilenhoehe, Ausrichtung, Block, Doc, Run, Tabelle, Zelle, MINI_ABSATZ, NACH_STANDARD,
};
use super::seiten::{breite_twips, umbrechen, zeilenhoehen, zellraender};
use crate::{Error, Result};

const REGULAR: &[u8] = include_bytes!("../../fonts/GoogleSans-Regular.ttf");
const FETT: &[u8] = include_bytes!("../../fonts/GoogleSans-Bold.ttf");
/// Handschrift für Kommentare (Caveat Medium, Teilmenge, OFL).
const HAND: &[u8] = include_bytes!("../../fonts/Caveat-Medium.ttf");

// A4 und Ränder in Twips (wie docx.rs)
const SEITE_B: u32 = 11906;
const SEITE_H: u32 = 16838;
const RAND_L: u32 = 1134;
const RAND_O: u32 = 567;
const RAND_U: u32 = 567;
const UNTEN: u32 = SEITE_H - RAND_U;

fn fehler(e: PdfiumError) -> Error {
    Error::Ungueltig(format!("PDF konnte nicht erzeugt werden: {e}"))
}

fn pt(tw: f64) -> f32 {
    (tw / 20.0) as f32
}

fn farbe(hex: &str) -> PdfColor {
    PdfColor::from_hex(&format!("#{hex}")).unwrap_or(PdfColor::BLACK)
}

/// Zeichen, die in der Schrift fehlen, ersetzen.
fn zeichen_ersetzen(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '✗' | '✘' => '×',
            '\t' => ' ',
            c if c.is_whitespace() || super::seiten::hat_zeichen(c) => c,
            _ => '?',
        })
        .collect()
}

/// Wie [`zeichen_ersetzen`], für die Handschrift.
fn hand_ersetzen(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\t' => ' ',
            c if c.is_whitespace() || super::seiten::hat_hand_zeichen(c) => c,
            '–' | '—' => '-',
            _ => '?',
        })
        .collect()
}

struct Satz<'a> {
    doc: PdfDocument<'a>,
    seite: Option<PdfPage<'a>>,
    y: u32,
    regular: PdfFontToken,
    fett: PdfFontToken,
    hand: PdfFontToken,
}

impl<'a> Satz<'a> {
    fn neue_seite(&mut self) -> Result<()> {
        self.seite_abschliessen()?;
        let mut s = self
            .doc
            .pages_mut()
            .create_page_at_end(PdfPagePaperSize::a4())
            .map_err(fehler)?;
        s.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::AutomaticOnDrop);
        self.seite = Some(s);
        self.y = RAND_O;
        Ok(())
    }

    /// Inhalt der aktuellen Seite in das Dokument schreiben.
    fn seite_abschliessen(&mut self) -> Result<()> {
        if let Some(mut s) = self.seite.take() {
            s.regenerate_content().map_err(fehler)?;
        }
        Ok(())
    }

    fn platz(&mut self, h: u32) -> Result<()> {
        if self.seite.is_none() || (self.y + h > UNTEN && self.y > RAND_O) {
            self.neue_seite()?;
        }
        Ok(())
    }

    /// Eine Zeile aus Runs zeichnen; `x` und `oben` in Twips. ✓ und ✗
    /// werden wie von Hand gezeichnet (siehe [`Satz::handzeichen`]).
    fn zeile(&mut self, runs: &[Run], x: f64, oben: u32, hp: u32) -> Result<()> {
        let grundlinie = oben as f64 + hp as f64 * 10.0 * 0.99;
        let mut x = x;
        for r in runs {
            // In Stücke teilen: Text und einzelne Haken bzw. Kreuze
            let mut stueck = String::new();
            let mut teile: Vec<String> = Vec::new();
            for c in r.text.chars() {
                if matches!(c, '✓' | '✗' | '✘') {
                    if !stueck.is_empty() {
                        teile.push(std::mem::take(&mut stueck));
                    }
                    teile.push(c.to_string());
                } else {
                    stueck.push(c);
                }
            }
            if !stueck.is_empty() {
                teile.push(stueck);
            }
            for t in teile {
                let teil = Run {
                    text: t,
                    ..r.clone()
                };
                let breite = breite_twips(&teil);
                let groesse = r.groesse.unwrap_or(22) as f32 / 2.0;
                let f = farbe(r.farbe.as_deref().unwrap_or("000000"));
                match teil.text.as_str() {
                    "✓" => self.handzeichen(true, x, grundlinie, groesse, f)?,
                    "✗" | "✘" => self.handzeichen(false, x, grundlinie, groesse, f)?,
                    _ => self.text_bei(&teil, x, grundlinie, groesse, f)?,
                }
                x += breite;
            }
        }
        Ok(())
    }

    fn text_bei(
        &mut self,
        r: &Run,
        x: f64,
        grundlinie: f64,
        groesse: f32,
        f: PdfColor,
    ) -> Result<()> {
        let text = if r.hand {
            hand_ersetzen(&r.text)
        } else {
            zeichen_ersetzen(&r.text)
        };
        if text.trim().is_empty() {
            return Ok(());
        }
        // Führenden Leerraum selbst vorrücken: PDFium setzt ihn nicht mit
        let vorne: String = text.chars().take_while(|c| c.is_whitespace()).collect();
        let x = x + breite_twips(&Run {
            text: vorne.clone(),
            ..r.clone()
        });
        let text = text[vorne.len()..].to_string();
        let font = if r.hand {
            self.hand
        } else if r.fett {
            self.fett
        } else {
            self.regular
        };
        let mut obj = PdfPageTextObject::new(&self.doc, &text, font, PdfPoints::new(groesse))
            .map_err(fehler)?;
        obj.set_fill_color(f).map_err(fehler)?;
        if r.kursiv {
            obj.skew_degrees(0.0, 12.0).map_err(fehler)?;
        }
        obj.translate(
            PdfPoints::new(pt(x)),
            PdfPoints::new(pt(SEITE_H as f64 - grundlinie)),
        )
        .map_err(fehler)?;
        self.seite
            .as_mut()
            .expect("Seite")
            .objects_mut()
            .add_text_object(obj)
            .map_err(fehler)?;
        Ok(())
    }

    /// Haken (`haken`) oder Kreuz wie mit dem Stift gezeichnet: geschwungene
    /// Striche mit runden Enden, jedes Zeichen etwas anders (abhängig von
    /// der Position). `x` und `grundlinie` in Twips, `groesse` in pt.
    fn handzeichen(
        &mut self,
        haken: bool,
        x: f64,
        grundlinie: f64,
        groesse: f32,
        f: PdfColor,
    ) -> Result<()> {
        let s = groesse;
        let x0 = pt(x);
        let y0 = pt(SEITE_H as f64 - grundlinie);
        // kleine, feste Abweichung je Zeichen
        let h = ((x * 7.0 + grundlinie * 13.0) as i64).rem_euclid(97) as f32 / 97.0;
        let w = |a: f32| (a - 0.5) * 0.04 * s;
        let p = |dx: f32, dy: f32| (PdfPoints::new(x0 + dx * s), PdfPoints::new(y0 + dy * s));
        let mut obj = PdfPagePathObject::new(
            &self.doc,
            p(0.0, 0.0).0,
            p(0.0, 0.0).1,
            Some(f),
            Some(PdfPoints::new((0.1 * s).max(0.8))),
            None,
        )
        .map_err(fehler)?;
        let q = |dx: f32, dy: f32, ex: f32, ey: f32| p(dx + ex, dy + ey);
        if haken {
            let (ax, ay) = q(0.08, 0.38, w(h), w(1.0 - h));
            let (bx, by) = q(0.32, 0.0, w(1.0 - h) * 0.5, 0.0);
            let (cx, cy) = q(0.86, 0.84, w(h), w(h));
            obj.move_to(ax, ay).map_err(fehler)?;
            let (k1x, k1y) = q(0.16, 0.26, 0.0, 0.0);
            let (k2x, k2y) = q(0.25, 0.06, 0.0, 0.0);
            obj.bezier_to(bx, by, k1x, k1y, k2x, k2y).map_err(fehler)?;
            let (k3x, k3y) = q(0.46, 0.28, w(h), 0.0);
            let (k4x, k4y) = q(0.66, 0.60, 0.0, w(h));
            obj.bezier_to(cx, cy, k3x, k3y, k4x, k4y).map_err(fehler)?;
        } else {
            let (ax, ay) = q(0.12, 0.80, w(h), w(1.0 - h));
            let (bx, by) = q(0.86, 0.02, w(1.0 - h), 0.0);
            obj.move_to(ax, ay).map_err(fehler)?;
            let (k1x, k1y) = q(0.38, 0.58, 0.0, 0.0);
            let (k2x, k2y) = q(0.62, 0.20, 0.0, 0.0);
            obj.bezier_to(bx, by, k1x, k1y, k2x, k2y).map_err(fehler)?;
            let (cx, cy) = q(0.84, 0.86, w(h), w(h));
            let (dx, dy) = q(0.08, 0.0, w(1.0 - h), 0.0);
            obj.move_to(cx, cy).map_err(fehler)?;
            let (k3x, k3y) = q(0.56, 0.62, 0.0, w(h));
            let (k4x, k4y) = q(0.34, 0.24, 0.0, 0.0);
            obj.bezier_to(dx, dy, k3x, k3y, k4x, k4y).map_err(fehler)?;
        }
        obj.set_line_cap(PdfPageObjectLineCap::Round)
            .map_err(fehler)?;
        obj.set_line_join(PdfPageObjectLineJoin::Round)
            .map_err(fehler)?;
        obj.set_fill_and_stroke_mode(PdfPathFillMode::None, true)
            .map_err(fehler)?;
        self.seite
            .as_mut()
            .expect("Seite")
            .objects_mut()
            .add_path_object(obj)
            .map_err(fehler)?;
        Ok(())
    }

    fn rechteck(
        &mut self,
        l: f64,
        o: f64,
        r: f64,
        u: f64,
        fuellung: Option<&str>,
        linie: bool,
    ) -> Result<()> {
        let rect =
            PdfRect::new_from_values(pt(SEITE_H as f64 - u), pt(l), pt(SEITE_H as f64 - o), pt(r));
        let (strich, breite) = if linie {
            (Some(farbe("A6A6A6")), Some(PdfPoints::new(0.5)))
        } else {
            (None, None)
        };
        self.seite
            .as_mut()
            .expect("Seite")
            .objects_mut()
            .create_path_object_rect(rect, strich, breite, fuellung.map(farbe))
            .map_err(fehler)?;
        Ok(())
    }

    fn absatz(
        &mut self,
        runs: &[Run],
        ausrichtung: Ausrichtung,
        vor: u32,
        nach: Option<u32>,
        breite: u32,
    ) -> Result<()> {
        let hp = groesste(runs);
        let lh = zeilenhoehe(hp);
        let zeilen = umbrechen(runs, breite);
        self.platz(vor + lh)?;
        self.y += vor;
        for z in &zeilen {
            self.platz(lh)?;
            let w: f64 = z.iter().map(breite_twips).sum();
            let x = RAND_L as f64
                + match ausrichtung {
                    Ausrichtung::Links => 0.0,
                    Ausrichtung::Mitte => (breite as f64 - w) / 2.0,
                    Ausrichtung::Rechts => breite as f64 - w,
                };
            let oben = self.y;
            self.zeile(z, x, oben, hp)?;
            self.y += lh;
        }
        self.y += nach.unwrap_or(NACH_STANDARD);
        Ok(())
    }

    fn tabellenzeile(&mut self, t: &Tabelle, zellen: &[Zelle], kopf: bool, h: u32) -> Result<()> {
        let (lr, ob) = zellraender(t);
        let mut spalte = 0usize;
        let mut x = RAND_L as f64;
        let oben = self.y;
        for c in zellen {
            let span = c.spannen.max(1) as usize;
            let w: u32 = t.breiten.iter().skip(spalte).take(span).sum();
            spalte += span;
            let fuellung = c.farbe.clone().or_else(|| kopf.then(|| "E6E6E6".into()));
            if fuellung.is_some() || !t.ohne_linien {
                self.rechteck(
                    x,
                    oben as f64,
                    x + w as f64,
                    (oben + h) as f64,
                    fuellung.as_deref(),
                    !t.ohne_linien,
                )?;
            }
            let runs: Vec<Run> = c
                .runs
                .iter()
                .cloned()
                .map(|mut r| {
                    r.fett |= kopf;
                    r
                })
                .collect();
            let hp = groesste(&runs);
            let lh = zeilenhoehe(hp);
            let innen = w.saturating_sub(2 * lr);
            let mut y = oben + ob;
            for z in umbrechen(&runs, innen) {
                let zw: f64 = z.iter().map(breite_twips).sum();
                let zx = x
                    + lr as f64
                    + match c.ausrichtung {
                        Ausrichtung::Links => 0.0,
                        Ausrichtung::Mitte => (innen as f64 - zw) / 2.0,
                        Ausrichtung::Rechts => innen as f64 - zw,
                    };
                self.zeile(&z, zx, y, hp)?;
                y += lh;
            }
            x += w as f64;
        }
        self.y = oben + h;
        Ok(())
    }

    fn tabelle(&mut self, t: &Tabelle) -> Result<()> {
        let (k, z) = zeilenhoehen(t);
        // Kleine Tabellen (z. B. ein Kasten je Bewertungselement) nicht
        // zerreißen, große zwischen den Zeilen umbrechen
        self.platz(tabelle_anfang(t))?;
        if let Some(kh) = k {
            self.tabellenzeile(t, &t.kopf, true, kh)?;
        }
        for (zeile, &h) in t.zeilen.iter().zip(&z) {
            if self.y + h > UNTEN && self.y > RAND_O {
                self.neue_seite()?;
                if let Some(kh) = k {
                    self.tabellenzeile(t, &t.kopf, true, kh)?;
                }
            }
            self.tabellenzeile(t, zeile, false, h)?;
        }
        self.y += MINI_ABSATZ;
        Ok(())
    }
}

/// Kleine Tabellen bleiben ganz auf einer Seite.
const KLEINE_TABELLE: u32 = (UNTEN - RAND_O) / 3;

/// Höhe, die von einer Tabelle auf derselben Seite stehen muss: kleine
/// Tabellen ganz, sonst Kopf und erste Zeile.
fn tabelle_anfang(t: &Tabelle) -> u32 {
    let (k, z) = zeilenhoehen(t);
    let ganz = k.unwrap_or(0) + z.iter().sum::<u32>();
    if ganz <= KLEINE_TABELLE {
        ganz
    } else {
        k.unwrap_or(0) + z.first().copied().unwrap_or(0)
    }
}

/// Platzbedarf eines Absatzes, der mit dem nächsten zusammengehalten wird:
/// er selbst, alle folgenden Absätze, die ebenfalls zusammengehalten werden
/// (Überschrift → Aufgabenstellung → „Ihr Text“), und der Anfang des ersten
/// Bausteins danach.
fn kette_bedarf(bloecke: &[Block], i: usize) -> u32 {
    let mut bedarf = super::seiten::hoehe(&bloecke[i]);
    for n in &bloecke[i + 1..] {
        match n {
            Block::Absatz {
                mit_naechstem: true,
                ..
            } => bedarf += super::seiten::hoehe(n),
            Block::Absatz { runs, .. } => {
                bedarf += 2 * zeilenhoehe(groesste(runs));
                break;
            }
            Block::Tabelle(t) => {
                bedarf += tabelle_anfang(t);
                break;
            }
            _ => break,
        }
    }
    bedarf
}

/// Setzt das Dokument als PDF. Feste Seitenwechsel aus dem Dokument
/// werden übernommen.
pub fn doc_zu_pdf(d: &Doc) -> Result<Vec<u8>> {
    let pdfium = crate::pdfium::pdfium()?;
    let mut doc = pdfium.create_new_pdf().map_err(fehler)?;
    let regular = doc
        .fonts_mut()
        .load_true_type_from_bytes(REGULAR, true)
        .map_err(fehler)?;
    let fett = doc
        .fonts_mut()
        .load_true_type_from_bytes(FETT, true)
        .map_err(fehler)?;
    let hand = doc
        .fonts_mut()
        .load_true_type_from_bytes(HAND, true)
        .map_err(fehler)?;
    let mut s = Satz {
        doc,
        seite: None,
        y: RAND_O,
        regular,
        fett,
        hand,
    };
    let breite = SEITE_B - RAND_L - 851;
    let bloecke = &d.bloecke;
    for (i, b) in bloecke.iter().enumerate() {
        match b {
            Block::Absatz {
                runs,
                ausrichtung,
                vor,
                nach,
                mit_naechstem,
            } => {
                if *mit_naechstem {
                    // Überschrift mit allem, was an ihr hängt, und dem Anfang
                    // des Folgenden zusammenhalten
                    s.platz(kette_bedarf(bloecke, i).min(UNTEN - RAND_O))?;
                }
                s.absatz(runs, *ausrichtung, *vor, *nach, breite)?;
            }
            Block::Tabelle(t) => s.tabelle(t)?,
            Block::Seitenumbruch | Block::Seitenanfang => s.neue_seite()?,
        }
    }
    if s.seite.is_none() {
        s.neue_seite()?;
    }
    s.seite_abschliessen()?;
    s.doc.save_to_bytes().map_err(fehler)
}

/// Seiten je Blatt beim beidseitigen Druck mit 2 Seiten pro Blattseite.
pub const SEITEN_JE_BLATT: usize = 4;

/// Sammel-PDF zum Drucken: alle Einzel-PDFs hintereinander, jedes mit
/// Leerseiten auf ein Vielfaches von 4 Seiten aufgefüllt. So beginnt beim
/// beidseitigen Druck mit 2 Seiten pro Blattseite jeder Schüler auf einem
/// neuen Blatt. `zwei_pro_blatt`: GodGrader setzt selbst je 2 Seiten
/// verkleinert (A5) nebeneinander auf A4 quer, dann muss am Drucker nur
/// „beidseitig, kurze Kante“ eingestellt werden.
pub fn sammeln(einzeln: &[Vec<u8>], zwei_pro_blatt: bool) -> Result<Vec<u8>> {
    let pdfium = crate::pdfium::pdfium()?;
    let mut ziel = pdfium.create_new_pdf().map_err(fehler)?;
    for bytes in einzeln {
        let quelle = pdfium
            .load_pdf_from_byte_slice(bytes, None)
            .map_err(fehler)?;
        ziel.pages_mut().append(&quelle).map_err(fehler)?;
        while !(ziel.pages().len() as usize).is_multiple_of(SEITEN_JE_BLATT) {
            ziel.pages_mut()
                .create_page_at_end(PdfPagePaperSize::a4())
                .map_err(fehler)?;
        }
    }
    if ziel.pages().is_empty() {
        ziel.pages_mut()
            .create_page_at_end(PdfPagePaperSize::a4())
            .map_err(fehler)?;
    }
    if zwei_pro_blatt {
        let quer = ziel
            .pages()
            .tile_into_new_document(1, 2, PdfPagePaperSize::a4().rotate())
            .map_err(fehler)?;
        quer.save_to_bytes().map_err(fehler)
    } else {
        ziel.save_to_bytes().map_err(fehler)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Testdokument mit `n` Seiten, jede Seite mit „Schüler x Seite y“.
    fn testdokument(schueler: &str, n: usize) -> Vec<u8> {
        let mut d = Doc::neu();
        for i in 1..=n {
            if i > 1 {
                d.seitenumbruch();
            }
            d.absatz(&[Run::t(format!("{schueler} Seite {i}"))]);
        }
        doc_zu_pdf(&d).unwrap()
    }

    #[test]
    fn sammel_pdf_jeder_schueler_auf_neuem_blatt() {
        if crate::pdfium::pdfium().is_err() {
            eprintln!("PDFium fehlt, Test übersprungen");
            return;
        }
        let einzeln = vec![
            testdokument("Anna", 5),
            testdokument("Ben", 4),
            testdokument("Cem", 1),
        ];
        let pdfium = crate::pdfium::pdfium().unwrap();
        // Normale Seiten: 5 → 8, 4 → 4, 1 → 4
        let normal = sammeln(&einzeln, false).unwrap();
        let doc = pdfium.load_pdf_from_byte_vec(normal, None).unwrap();
        assert_eq!(doc.pages().len(), 16);
        let text = |i: i32| doc.pages().get(i).unwrap().text().unwrap().all();
        assert!(text(0).contains("Anna Seite 1"));
        assert!(text(4).contains("Anna Seite 5"));
        assert!(text(5).trim().is_empty() && text(7).trim().is_empty());
        assert!(text(8).contains("Ben Seite 1"));
        assert!(text(12).contains("Cem Seite 1"));
        // Zwei pro Blatt: halb so viele Seiten, A4 quer, nie zwei Schüler
        // auf einem Blatt (= 2 aufeinanderfolgende Seiten ab gerader Zahl)
        let zwei = sammeln(&einzeln, true).unwrap();
        if let Ok(z) = std::env::var("GODGRADER_PDF_TEST") {
            std::fs::write(z, &zwei).unwrap();
        }
        let doc = pdfium.load_pdf_from_byte_vec(zwei, None).unwrap();
        assert_eq!(doc.pages().len(), 8);
        let seite = doc.pages().get(0).unwrap();
        assert!(seite.width().value > seite.height().value, "A4 quer");
        let blaetter: Vec<String> = (0..8)
            .step_by(2)
            .map(|i| {
                let t = |j: i32| doc.pages().get(j).unwrap().text().unwrap().all();
                format!("{} {}", t(i), t(i + 1))
            })
            .collect();
        for blatt in &blaetter {
            let namen = ["Anna", "Ben", "Cem"]
                .iter()
                .filter(|n| blatt.contains(*n))
                .count();
            assert!(namen <= 1, "zwei Schüler auf einem Blatt: {blatt}");
        }
        assert!(blaetter[0].contains("Anna Seite 1") && blaetter[0].contains("Anna Seite 4"));
        assert!(blaetter[2].contains("Ben Seite 1"));
        assert!(blaetter[3].contains("Cem Seite 1"));
    }

    /// Kleine Tabellen werden nicht zerrissen, Überschriften bleiben mit
    /// allem zusammen, was an ihnen hängt.
    #[test]
    fn kaesten_und_ueberschriften_nicht_zerreissen() {
        if crate::pdfium::pdfium().is_err() {
            eprintln!("PDFium fehlt, Test übersprungen");
            return;
        }
        let breite = super::super::docx::BREITE;
        let kasten = |name: &str| Tabelle {
            breiten: vec![breite / 2, breite - breite / 2],
            zeilen: vec![
                vec![Zelle::f(format!("Kopf {name}")).spannen(2)],
                vec![Zelle::t("links\nzwei\ndrei"), Zelle::t("rechts")],
                vec![Zelle::t(format!("Ende {name}")).spannen(2)],
            ],
            ..Default::default()
        };
        let mut d = Doc::neu();
        for i in 0..400 {
            d.absatz(&[Run::t(format!("Zeile {i}"))]);
            let t = kasten(&i.to_string());
            d.tabelle(&t);
            if i % 7 == 0 {
                d.ueberschrift(&format!("Überschrift {i}"));
                d.absatz_mit_naechstem(&[Run::t(format!("Hängt an {i}"))]);
            }
        }
        let bytes = doc_zu_pdf(&d).unwrap();
        let pdfium = crate::pdfium::pdfium().unwrap();
        let geladen = pdfium.load_pdf_from_byte_vec(bytes, None).unwrap();
        assert!(geladen.pages().len() > 3);
        for seite in geladen.pages().iter() {
            let text = seite.text().unwrap().all();
            let zeilen: Vec<&str> = text.lines().map(str::trim).collect();
            let hat = |s: String| zeilen.contains(&s.as_str());
            for i in 0..400 {
                assert_eq!(
                    hat(format!("Kopf {i}")),
                    hat(format!("Ende {i}")),
                    "Kasten {i} zerrissen:\n{text}"
                );
                if hat(format!("Überschrift {i}")) {
                    assert!(hat(format!("Hängt an {i}")), "{text}");
                }
            }
        }
    }

    #[test]
    fn pdf_mit_text_und_tabelle() {
        if crate::pdfium::pdfium().is_err() {
            eprintln!("PDFium fehlt, Test übersprungen");
            return;
        }
        let mut d = Doc::neu();
        d.titel("Auswertung – Übersicht");
        d.absatz(&[Run::f("Fett "), Run::k("kursiv „Zitat“ → ✓ ✗")]);
        d.tabelle(&Tabelle {
            breiten: vec![2000, super::super::docx::BREITE - 2000],
            kopf: vec![Zelle::t("A"), Zelle::t("B")],
            zeilen: (0..80)
                .map(|i| vec![Zelle::t(format!("{i}")), Zelle::t("Zeile mit Text")])
                .collect(),
            ..Default::default()
        });
        let bytes = doc_zu_pdf(&d).unwrap();
        if let Ok(z) = std::env::var("GODGRADER_PDF_TEST") {
            std::fs::write(z, &bytes).unwrap();
        }
        assert_eq!(&bytes[..5], b"%PDF-");
        let pdfium = crate::pdfium::pdfium().unwrap();
        let geladen = pdfium.load_pdf_from_byte_vec(bytes, None).unwrap();
        assert!(geladen.pages().len() >= 2, "Tabelle läuft über zwei Seiten");
        let text = geladen.pages().get(0).unwrap().text().unwrap().all();
        assert!(
            text.contains("Übersicht") && text.contains("Zitat"),
            "{text}"
        );
    }
}

// ------------------------------------------------------------------
// Korrektur auf dem Scan
// ------------------------------------------------------------------

/// Eine Markierung auf einem Seitenbild. Rahmen in Bildanteilen (0..1),
/// oben links = (0, 0).
#[derive(Debug, Clone)]
pub struct ScanMarke {
    pub y0: f64,
    pub x0: f64,
    pub y1: f64,
    pub x1: f64,
    /// Punkt hinter dem letzten Wort; negativ = unbekannt (dann Rahmenende).
    pub ey: f64,
    pub ex: f64,
    /// Volle BE: grüner Haken, sonst rote Unterstreichung und rotes Kreuz.
    pub voll: bool,
    /// Grüne Haken, die an dieser Stelle stehen (einer je BE, die sie bringt).
    pub haken: String,
    /// Randnotiz, z. B. „2 BE“ oder „✗ 1 von 2 BE“; leer = keine Randnotiz
    /// (nur ein Haken an einer Treffer-Stelle).
    pub zeichen: String,
    /// Alle Haken des Elements für die Randnotiz.
    pub rand_haken: String,
    /// Aufgabennummer für die Randnotiz.
    pub aufgabe: String,
    /// Kurze Begründung (rot), leer bei vollen BE.
    pub grund: String,
}

/// Ein Seitenbild (JPEG) mit seinen Markierungen.
#[derive(Debug, Clone)]
pub struct ScanSeite {
    pub jpeg: Vec<u8>,
    pub breite_px: u32,
    pub hoehe_px: u32,
    pub marken: Vec<ScanMarke>,
}

/// Breite der Randspalte für Notizen (Twips, etwa 4,6 cm).
const SCAN_SPALTE: u32 = 2600;
const SCAN_RAND: u32 = 400;
/// Schriftgröße der Randnotizen (pt).
const SCAN_PT: u32 = 8;

impl Satz<'_> {
    fn linie(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, hex: &str, staerke: f32) -> Result<()> {
        self.seite
            .as_mut()
            .expect("Seite")
            .objects_mut()
            .create_path_object_line(
                PdfPoints::new(pt(x1)),
                PdfPoints::new(pt(SEITE_H as f64 - y1)),
                PdfPoints::new(pt(x2)),
                PdfPoints::new(pt(SEITE_H as f64 - y2)),
                farbe(hex),
                PdfPoints::new(staerke),
            )
            .map_err(fehler)?;
        Ok(())
    }

    /// Runs umbrochen ab (`x`, `y`) in der Breite `breite`; gibt die neue
    /// Unterkante zurück.
    fn block_bei(&mut self, runs: &[Run], x: f64, y: u32, breite: u32) -> Result<u32> {
        let hp = groesste(runs);
        let lh = zeilenhoehe(hp);
        let mut y = y;
        for z in umbrechen(runs, breite) {
            self.zeile(&z, x, y, hp)?;
            y += lh;
        }
        Ok(y)
    }
}

/// Setzt die Seitenbilder einer Klausur als PDF, wie bei einer Korrektur mit
/// Rotstift: an jeder gefundenen Stelle ein grüner Haken (volle BE) oder
/// eine rote Unterstreichung mit rotem Kreuz (fehlende BE), am rechten Rand
/// die BE und eine kurze rote Begründung. `kopf`: Zeile oben auf der ersten
/// Seite. `rest`: Bewertungen ohne gefundene Stelle, auf einer Seite am Ende.
/// `handschrift`: Randnotizen in Handschrift statt Druckschrift.
pub fn scan_mit_haken(
    kopf: &[Run],
    seiten: &[ScanSeite],
    rest: &[Vec<Run>],
    handschrift: bool,
) -> Result<Vec<u8>> {
    use super::haken::{GRUEN, ROT};
    let pdfium = crate::pdfium::pdfium()?;
    let mut doc = pdfium.create_new_pdf().map_err(fehler)?;
    let regular = doc
        .fonts_mut()
        .load_true_type_from_bytes(REGULAR, true)
        .map_err(fehler)?;
    let fett = doc
        .fonts_mut()
        .load_true_type_from_bytes(FETT, true)
        .map_err(fehler)?;
    let hand = doc
        .fonts_mut()
        .load_true_type_from_bytes(HAND, true)
        .map_err(fehler)?;
    let mut s = Satz {
        doc,
        seite: None,
        y: RAND_O,
        regular,
        fett,
        hand,
    };
    let spalte_x = (SEITE_B - SCAN_RAND - SCAN_SPALTE) as f64;
    let bild_breite_max = SEITE_B - 2 * SCAN_RAND - SCAN_SPALTE - 150;
    for (i, seite) in seiten.iter().enumerate() {
        s.neue_seite()?;
        let mut oben = SCAN_RAND;
        if i == 0 && !kopf.is_empty() {
            oben = s.block_bei(kopf, SCAN_RAND as f64, SCAN_RAND, SEITE_B - 2 * SCAN_RAND)? + 120;
        }
        let hoehe_max = SEITE_H - oben - SCAN_RAND;
        let verh = seite.hoehe_px.max(1) as f64 / seite.breite_px.max(1) as f64;
        let mut bw = bild_breite_max as f64;
        let mut bh = bw * verh;
        if bh > hoehe_max as f64 {
            bh = hoehe_max as f64;
            bw = bh / verh;
        }
        let bx = SCAN_RAND as f64;
        let by = oben as f64;
        {
            let mut obj =
                PdfPageImageObject::new_from_jpeg_reader(&s.doc, std::io::Cursor::new(&seite.jpeg))
                    .map_err(fehler)?;
            obj.scale(pt(bw), pt(bh)).map_err(fehler)?;
            obj.translate(
                PdfPoints::new(pt(bx)),
                PdfPoints::new(pt(SEITE_H as f64 - (by + bh))),
            )
            .map_err(fehler)?;
            s.seite
                .as_mut()
                .expect("Seite")
                .objects_mut()
                .add_image_object(obj)
                .map_err(fehler)?;
        }
        // Dünne Linie zwischen Scan und Randspalte
        s.linie(spalte_x - 80.0, by, spalte_x - 80.0, by + bh, "D9D9D9", 0.5)?;
        let mut marken: Vec<&ScanMarke> = seite.marken.iter().collect();
        marken.sort_by(|a, b| a.y0.total_cmp(&b.y0));
        let mut frei_ab = by as u32;
        for m in marken {
            let x0 = bx + m.x0.clamp(0.0, 1.0) * bw;
            let x1 = bx + m.x1.clamp(0.0, 1.0) * bw;
            let y0 = by + m.y0.clamp(0.0, 1.0) * bh;
            let y1 = by + m.y1.clamp(0.0, 1.0) * bh;
            let f = if m.voll { GRUEN } else { ROT };
            // Haken (einer je BE) und Kreuz wie von Hand, etwas über der Zeile,
            // damit sie die Schrift möglichst nicht verdecken
            // Viele Haken etwas kleiner, damit die Reihe kurz bleibt
            let groesse = if m.haken.chars().count() > 3 { 10 } else { 12 };
            let hp = groesse * 2;
            let mut gruppe = Vec::new();
            if !m.haken.is_empty() {
                gruppe.push(Run {
                    farbe: Some(GRUEN.into()),
                    ..Run::f(m.haken.clone()).pt(groesse)
                });
            }
            let unterstreichen = !m.voll && !m.zeichen.is_empty();
            if unterstreichen {
                gruppe.push(Run {
                    farbe: Some(ROT.into()),
                    ..Run::f("✗").pt(groesse)
                });
            }
            let gw: f64 = gruppe.iter().map(breite_twips).sum();
            let rechts_max = spalte_x - 150.0 - gw;
            // Ende der Stelle: Punkt hinter dem letzten Wort, sonst Rahmenecke
            let (ende_x, ende_y) = if m.ex >= 0.0 && m.ey >= 0.0 {
                (
                    bx + m.ex.clamp(0.0, 1.0) * bw,
                    by + m.ey.clamp(0.0, 1.0) * bh,
                )
            } else {
                (x1, y1 - 150.0)
            };
            if !unterstreichen {
                // wie ein Lehrer: leicht erhöht über das Ende der Stelle
                let x = (ende_x - 20.0).min(rechts_max).max(bx);
                let oben = (ende_y - 290.0).max(0.0);
                s.zeile(&gruppe, x, oben as u32, hp)?;
            } else {
                if (m.y1 - m.y0) > 0.04 {
                    // Mehrere Zeilen: senkrechter Strich links neben der Stelle
                    let x = (x0 - 70.0).max(bx + 20.0);
                    s.linie(x, y0, x, y1, f, 1.6)?;
                } else {
                    s.linie(x0, y1 + 20.0, x1, y1 + 20.0, f, 1.4)?;
                }
                let x = (ende_x - 60.0).min(rechts_max).max(bx);
                s.zeile(&gruppe, x, (ende_y - 290.0).max(0.0) as u32, hp)?;
            }
            if m.zeichen.is_empty() {
                continue;
            }
            // Randnotiz auf Höhe der Stelle, ohne Überlappung
            let ziel = (y0 as u32).max(frei_ab);
            let mut runs = vec![Run::f(format!("{} ", m.aufgabe)).pt(SCAN_PT)];
            if !m.rand_haken.is_empty() {
                runs.push(Run {
                    farbe: Some(GRUEN.into()),
                    ..Run::f(format!("{} ", m.rand_haken)).pt(SCAN_PT)
                });
            }
            let h = |r: Run| if handschrift { r.hand() } else { r };
            runs.push(Run {
                farbe: Some(f.into()),
                ..h(Run::f(m.zeichen.clone()).pt(SCAN_PT))
            });
            if !m.grund.is_empty() {
                runs.push(Run {
                    farbe: Some(ROT.into()),
                    ..h(Run::t(format!(": {}", m.grund)).pt(SCAN_PT))
                });
            }
            frei_ab = s.block_bei(&runs, spalte_x, ziel, SCAN_SPALTE)? + 80;
        }
    }
    if !rest.is_empty() {
        s.neue_seite()?;
        let mut y = SCAN_RAND + 200;
        let ueberschrift =
            [Run::f("Weitere Bewertungen (Stelle auf dem Scan nicht gefunden)").pt(11)];
        y = s.block_bei(&ueberschrift, RAND_L as f64, y, SEITE_B - 2 * RAND_L)? + 120;
        for runs in rest {
            if y + 400 > UNTEN {
                s.neue_seite()?;
                y = RAND_O;
            }
            y = s.block_bei(runs, RAND_L as f64, y, SEITE_B - 2 * RAND_L)? + 80;
        }
    }
    if s.seite.is_none() {
        s.neue_seite()?;
    }
    s.seite_abschliessen()?;
    s.doc.save_to_bytes().map_err(fehler)
}
