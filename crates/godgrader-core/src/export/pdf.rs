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

struct Satz<'a> {
    doc: PdfDocument<'a>,
    seite: Option<PdfPage<'a>>,
    y: u32,
    regular: PdfFontToken,
    fett: PdfFontToken,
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

    /// Eine Zeile aus Runs zeichnen; `x` und `oben` in Twips.
    fn zeile(&mut self, runs: &[Run], x: f64, oben: u32, hp: u32) -> Result<()> {
        let grundlinie = oben as f64 + hp as f64 * 10.0 * 0.99;
        let mut x = x;
        for r in runs {
            let text = zeichen_ersetzen(&r.text);
            let breite = breite_twips(r);
            if !text.trim().is_empty() {
                let font = if r.fett { self.fett } else { self.regular };
                let groesse = r.groesse.unwrap_or(22) as f32 / 2.0;
                let mut obj =
                    PdfPageTextObject::new(&self.doc, &text, font, PdfPoints::new(groesse))
                        .map_err(fehler)?;
                obj.set_fill_color(farbe(r.farbe.as_deref().unwrap_or("000000")))
                    .map_err(fehler)?;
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
            }
            x += breite;
        }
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
    let mut s = Satz {
        doc,
        seite: None,
        y: RAND_O,
        regular,
        fett,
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
