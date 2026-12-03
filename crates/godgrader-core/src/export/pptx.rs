//! Kleiner PowerPoint-Schreiber (16:9) für die Auswertungsfolien im
//! GodTeacher-Stil: Google Sans, weißer Hintergrund, Graustufen, Formen
//! statt Diagrammobjekten, Klick-Animationen (Verblassen 0,4 s) und Notizen.
//!
//! Maße in Zoll (f64), intern in EMU umgerechnet.

use std::io::Write;

use zip::write::SimpleFileOptions;

use crate::Result;

pub const BREITE: f64 = 13.333;
pub const HOEHE: f64 = 7.5;

const EMU: f64 = 914_400.0;

fn emu(zoll: f64) -> i64 {
    (zoll * EMU).round() as i64
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c if (c as u32) < 0x20 && c != '\t' => {}
            c => o.push(c),
        }
    }
    o
}

/// Ein Textstück.
#[derive(Debug, Clone)]
pub struct Lauf {
    pub text: String,
    pub pt: f64,
    pub fett: bool,
    /// Hex ohne #.
    pub farbe: &'static str,
}

impl Lauf {
    pub fn t(s: impl Into<String>, pt: f64) -> Self {
        Lauf {
            text: s.into(),
            pt,
            fett: false,
            farbe: "000000",
        }
    }
    pub fn f(s: impl Into<String>, pt: f64) -> Self {
        Lauf {
            fett: true,
            ..Lauf::t(s, pt)
        }
    }
    pub fn farbe(mut self, f: &'static str) -> Self {
        self.farbe = f;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ausrichtung {
    #[default]
    Links,
    Mitte,
    Rechts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Anker {
    #[default]
    Oben,
    Mitte,
    Unten,
}

/// Ein Absatz aus Läufen.
#[derive(Debug, Clone, Default)]
pub struct Absatz {
    pub laeufe: Vec<Lauf>,
    pub ausrichtung: Ausrichtung,
    /// Abstand nach dem Absatz in pt.
    pub nach: f64,
}

impl Absatz {
    pub fn neu(laeufe: Vec<Lauf>) -> Self {
        Absatz {
            laeufe,
            ..Default::default()
        }
    }
    pub fn rechts(mut self) -> Self {
        self.ausrichtung = Ausrichtung::Rechts;
        self
    }
    pub fn mitte(mut self) -> Self {
        self.ausrichtung = Ausrichtung::Mitte;
        self
    }
    pub fn nach(mut self, pt: f64) -> Self {
        self.nach = pt;
        self
    }

    fn xml(&self) -> String {
        let algn = match self.ausrichtung {
            Ausrichtung::Links => "l",
            Ausrichtung::Mitte => "ctr",
            Ausrichtung::Rechts => "r",
        };
        let spc = if self.nach > 0.0 {
            format!(
                "<a:spcAft><a:spcPts val=\"{}\"/></a:spcAft>",
                (self.nach * 100.0).round() as i64
            )
        } else {
            String::new()
        };
        let mut o = format!("<a:p><a:pPr algn=\"{algn}\">{spc}<a:buNone/></a:pPr>");
        let mut letzte_pt = 18.0;
        for l in &self.laeufe {
            letzte_pt = l.pt;
            o.push_str(&format!(
                "<a:r><a:rPr lang=\"de-DE\" sz=\"{}\" b=\"{}\" dirty=\"0\"><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill><a:latin typeface=\"Google Sans\"/><a:cs typeface=\"Google Sans\"/></a:rPr><a:t>{}</a:t></a:r>",
                (l.pt * 100.0).round() as i64,
                if l.fett { 1 } else { 0 },
                l.farbe,
                esc(&l.text)
            ));
        }
        o.push_str(&format!(
            "<a:endParaRPr lang=\"de-DE\" sz=\"{}\" dirty=\"0\"><a:latin typeface=\"Google Sans\"/></a:endParaRPr></a:p>",
            (letzte_pt * 100.0).round() as i64
        ));
        o
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rahmen {
    pub x: f64,
    pub y: f64,
    pub b: f64,
    pub h: f64,
}

pub fn r(x: f64, y: f64, b: f64, h: f64) -> Rahmen {
    Rahmen { x, y, b, h }
}

#[derive(Debug, Clone, Default)]
struct Form {
    id: u32,
    name: String,
    rahmen: Option<Rahmen>,
    /// Preset-Geometrie (rect, roundRect, line, ellipse).
    geo: &'static str,
    /// Eckenradius in Zoll (nur roundRect).
    radius: f64,
    fuellung: Option<&'static str>,
    linie: Option<(&'static str, f64)>,
    absaetze: Vec<Absatz>,
    anker: Anker,
    flipv: bool,
    /// Innenabstand in Zoll.
    innen: f64,
}

impl Form {
    fn xml(&self) -> String {
        let rh = self.rahmen.unwrap_or(r(0.0, 0.0, 0.0, 0.0));
        let geo = if self.geo == "roundRect" {
            let kurz = rh.b.min(rh.h).max(0.001);
            let adj = ((self.radius / kurz) * 50_000.0)
                .round()
                .clamp(0.0, 50_000.0) as i64;
            format!("<a:prstGeom prst=\"roundRect\"><a:avLst><a:gd name=\"adj\" fmla=\"val {adj}\"/></a:avLst></a:prstGeom>")
        } else {
            format!("<a:prstGeom prst=\"{}\"><a:avLst/></a:prstGeom>", self.geo)
        };
        let fill = match self.fuellung {
            Some(f) => format!("<a:solidFill><a:srgbClr val=\"{f}\"/></a:solidFill>"),
            None => "<a:noFill/>".into(),
        };
        let ln = match self.linie {
            Some((f, pt)) => format!(
                "<a:ln w=\"{}\"><a:solidFill><a:srgbClr val=\"{f}\"/></a:solidFill></a:ln>",
                (pt * 12_700.0).round() as i64
            ),
            None => "<a:ln><a:noFill/></a:ln>".into(),
        };
        let flip = if self.flipv { " flipV=\"1\"" } else { "" };
        let anker = match self.anker {
            Anker::Oben => "t",
            Anker::Mitte => "ctr",
            Anker::Unten => "b",
        };
        let txt = if self.absaetze.is_empty() {
            "<a:p><a:endParaRPr lang=\"de-DE\" dirty=\"0\"/></a:p>".to_string()
        } else {
            self.absaetze.iter().map(Absatz::xml).collect()
        };
        format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>\
             <p:spPr><a:xfrm{flip}><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>{geo}{fill}{ln}</p:spPr>\
             <p:txBody><a:bodyPr wrap=\"square\" lIns=\"{ins}\" tIns=\"{ins}\" rIns=\"{ins}\" bIns=\"{ins}\" anchor=\"{anker}\" rtlCol=\"0\"><a:noAutofit/></a:bodyPr><a:lstStyle/>{txt}</p:txBody></p:sp>",
            id = self.id,
            name = esc(&self.name),
            x = emu(rh.x),
            y = emu(rh.y),
            cx = emu(rh.b).max(0),
            cy = emu(rh.h).max(0),
            ins = emu(self.innen),
        )
    }
}

/// Eine Folie. Formen ohne Klick sind sofort sichtbar.
#[derive(Debug, Clone, Default)]
pub struct Folie {
    formen: Vec<Form>,
    /// Je Klick die Form-IDs, die zusammen erscheinen.
    klicks: Vec<Vec<u32>>,
    pub notizen: Vec<String>,
}

impl Folie {
    pub fn neu() -> Self {
        Folie::default()
    }

    fn naechste_id(&self) -> u32 {
        self.formen.len() as u32 + 2
    }

    fn hinzu(&mut self, mut f: Form) -> u32 {
        f.id = self.naechste_id();
        if f.name.is_empty() {
            f.name = format!("Form {}", f.id);
        }
        let id = f.id;
        self.formen.push(f);
        id
    }

    /// Textfeld ohne Füllung.
    pub fn text(&mut self, rh: Rahmen, absaetze: Vec<Absatz>) -> u32 {
        self.text_anker(rh, absaetze, Anker::Oben)
    }

    pub fn text_anker(&mut self, rh: Rahmen, absaetze: Vec<Absatz>, anker: Anker) -> u32 {
        self.hinzu(Form {
            name: "Text".into(),
            rahmen: Some(rh),
            geo: "rect",
            absaetze,
            anker,
            ..Default::default()
        })
    }

    /// Fläche mit Füllung (ohne Linie) oder mit Linie (ohne Füllung).
    pub fn flaeche(
        &mut self,
        rh: Rahmen,
        fuellung: Option<&'static str>,
        linie: Option<(&'static str, f64)>,
        radius: f64,
    ) -> u32 {
        self.hinzu(Form {
            name: "Fläche".into(),
            rahmen: Some(rh),
            geo: if radius > 0.0 { "roundRect" } else { "rect" },
            radius,
            fuellung,
            linie,
            ..Default::default()
        })
    }

    /// Fläche mit Text darin.
    pub fn flaeche_text(
        &mut self,
        rh: Rahmen,
        fuellung: &'static str,
        absaetze: Vec<Absatz>,
        anker: Anker,
    ) -> u32 {
        self.hinzu(Form {
            name: "Fläche".into(),
            rahmen: Some(rh),
            geo: "rect",
            fuellung: Some(fuellung),
            absaetze,
            anker,
            ..Default::default()
        })
    }

    pub fn kreis(&mut self, rh: Rahmen, fuellung: &'static str) -> u32 {
        self.hinzu(Form {
            name: "Kreis".into(),
            rahmen: Some(rh),
            geo: "ellipse",
            fuellung: Some(fuellung),
            ..Default::default()
        })
    }

    /// Linie von (x1, y1) nach (x2, y2).
    pub fn linie(
        &mut self,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        farbe: &'static str,
        pt: f64,
    ) -> u32 {
        let flipv = (y2 < y1) != (x2 < x1);
        self.hinzu(Form {
            name: "Linie".into(),
            rahmen: Some(r(x1.min(x2), y1.min(y2), (x2 - x1).abs(), (y2 - y1).abs())),
            geo: "line",
            linie: Some((farbe, pt)),
            flipv,
            ..Default::default()
        })
    }

    /// Diese Formen erscheinen beim nächsten Klick gemeinsam.
    pub fn klick(&mut self, ids: Vec<u32>) {
        if !ids.is_empty() {
            self.klicks.push(ids);
        }
    }

    /// Innenabstand einer Fläche mit Text.
    pub fn innenabstand(&mut self, id: u32, zoll: f64) {
        if let Some(f) = self.formen.iter_mut().find(|f| f.id == id) {
            f.innen = zoll;
        }
    }

    pub fn notiz(&mut self, s: impl Into<String>) {
        self.notizen.push(s.into());
    }

    pub fn anzahl_klicks(&self) -> usize {
        self.klicks.len()
    }

    /// Alle Texte der Folie (für Tests).
    pub fn texte(&self) -> Vec<String> {
        self.formen
            .iter()
            .flat_map(|f| f.absaetze.iter())
            .map(|a| a.laeufe.iter().map(|l| l.text.as_str()).collect::<String>())
            .filter(|s| !s.is_empty())
            .collect()
    }

    fn timing(&self) -> String {
        if self.klicks.is_empty() {
            return String::new();
        }
        let mut n = 2u32;
        let mut id = || {
            n += 1;
            n
        };
        let mut gruppen = String::new();
        let mut bld = String::new();
        for k in &self.klicks {
            let (aussen, innen) = (id(), id());
            let mut eff = String::new();
            for (i, spid) in k.iter().enumerate() {
                let node = if i == 0 { "clickEffect" } else { "withEffect" };
                let (a, b, c) = (id(), id(), id());
                eff.push_str(&format!(
                    "<p:par><p:cTn id=\"{a}\" presetID=\"10\" presetClass=\"entr\" presetSubtype=\"0\" fill=\"hold\" grpId=\"0\" nodeType=\"{node}\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst><p:childTnLst>\
                     <p:set><p:cBhvr><p:cTn id=\"{b}\" dur=\"1\" fill=\"hold\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst></p:cTn><p:tgtEl><p:spTgt spid=\"{spid}\"/></p:tgtEl><p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val=\"visible\"/></p:to></p:set>\
                     <p:animEffect transition=\"in\" filter=\"fade\"><p:cBhvr><p:cTn id=\"{c}\" dur=\"400\"/><p:tgtEl><p:spTgt spid=\"{spid}\"/></p:tgtEl></p:cBhvr></p:animEffect></p:childTnLst></p:cTn></p:par>"
                ));
                bld.push_str(&format!(
                    "<p:bldP spid=\"{spid}\" grpId=\"0\" animBg=\"1\"/>"
                ));
            }
            gruppen.push_str(&format!(
                "<p:par><p:cTn id=\"{aussen}\" fill=\"hold\"><p:stCondLst><p:cond delay=\"indefinite\"/></p:stCondLst><p:childTnLst>\
                 <p:par><p:cTn id=\"{innen}\" fill=\"hold\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst><p:childTnLst>{eff}</p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par>"
            ));
        }
        format!(
            "<p:timing><p:tnLst><p:par><p:cTn id=\"1\" dur=\"indefinite\" restart=\"never\" nodeType=\"tmRoot\"><p:childTnLst>\
             <p:seq concurrent=\"1\" nextAc=\"seek\"><p:cTn id=\"2\" dur=\"indefinite\" nodeType=\"mainSeq\"><p:childTnLst>{gruppen}</p:childTnLst></p:cTn>\
             <p:prevCondLst><p:cond evt=\"onPrev\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:prevCondLst>\
             <p:nextCondLst><p:cond evt=\"onNext\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:nextCondLst></p:seq>\
             </p:childTnLst></p:cTn></p:par></p:tnLst><p:bldLst>{bld}</p:bldLst></p:timing>"
        )
    }

    fn xml(&self) -> String {
        let formen: String = self.formen.iter().map(Form::xml).collect();
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<p:sld {NS}><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>{formen}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>{}</p:sld>",
            self.timing()
        )
    }

    fn notizen_xml(&self) -> String {
        let absaetze: String = if self.notizen.is_empty() {
            "<a:p><a:endParaRPr lang=\"de-DE\" dirty=\"0\"/></a:p>".into()
        } else {
            self.notizen
                .iter()
                .map(|z| {
                    format!(
                        "<a:p><a:r><a:rPr lang=\"de-DE\" dirty=\"0\"/><a:t>{}</a:t></a:r></a:p>",
                        esc(z)
                    )
                })
                .collect()
        };
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<p:notes {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>\
             <p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Folienbild\"/><p:cNvSpPr><a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"sldImg\" idx=\"2\"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp>\
             <p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Notizen\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"body\" idx=\"3\" sz=\"quarter\"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{absaetze}</p:txBody></p:sp>\
             </p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"
        )
    }
}

const NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const CT: &str = "application/vnd.openxmlformats-officedocument.presentationml";

/// Eine Präsentation aus Folien.
#[derive(Debug, Clone, Default)]
pub struct Praesentation {
    pub titel: String,
    pub folien: Vec<Folie>,
}

fn rels(eintraege: &[(&str, String)]) -> String {
    let mut o = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
    for (i, (typ, ziel)) in eintraege.iter().enumerate() {
        let typ = if typ.starts_with("http") {
            typ.to_string()
        } else {
            format!("{REL}/{typ}")
        };
        o.push_str(&format!(
            "<Relationship Id=\"rId{}\" Type=\"{typ}\" Target=\"{ziel}\"/>",
            i + 1
        ));
    }
    o.push_str("</Relationships>");
    o
}

impl Praesentation {
    pub fn bytes(&self) -> Result<Vec<u8>> {
        let n = self.folien.len();
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let o =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            let mut datei = |name: &str, inhalt: &str| -> Result<()> {
                z.start_file(name, o)
                    .map_err(|e| crate::Error::Ungueltig(e.to_string()))?;
                z.write_all(inhalt.as_bytes())?;
                Ok(())
            };

            // Inhaltstypen
            let mut ct = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>");
            for (teil, typ) in [
                (
                    "/ppt/presentation.xml",
                    format!("{CT}.presentation.main+xml"),
                ),
                (
                    "/ppt/slideMasters/slideMaster1.xml",
                    format!("{CT}.slideMaster+xml"),
                ),
                (
                    "/ppt/slideLayouts/slideLayout1.xml",
                    format!("{CT}.slideLayout+xml"),
                ),
                (
                    "/ppt/notesMasters/notesMaster1.xml",
                    format!("{CT}.notesMaster+xml"),
                ),
                ("/ppt/presProps.xml", format!("{CT}.presProps+xml")),
                ("/ppt/viewProps.xml", format!("{CT}.viewProps+xml")),
                ("/ppt/tableStyles.xml", format!("{CT}.tableStyles+xml")),
                (
                    "/ppt/theme/theme1.xml",
                    "application/vnd.openxmlformats-officedocument.theme+xml".into(),
                ),
                (
                    "/ppt/theme/theme2.xml",
                    "application/vnd.openxmlformats-officedocument.theme+xml".into(),
                ),
                (
                    "/docProps/core.xml",
                    "application/vnd.openxmlformats-package.core-properties+xml".into(),
                ),
                (
                    "/docProps/app.xml",
                    "application/vnd.openxmlformats-officedocument.extended-properties+xml".into(),
                ),
            ] {
                ct.push_str(&format!(
                    "<Override PartName=\"{teil}\" ContentType=\"{typ}\"/>"
                ));
            }
            for i in 1..=n {
                ct.push_str(&format!("<Override PartName=\"/ppt/slides/slide{i}.xml\" ContentType=\"{CT}.slide+xml\"/><Override PartName=\"/ppt/notesSlides/notesSlide{i}.xml\" ContentType=\"{CT}.notesSlide+xml\"/>"));
            }
            ct.push_str("</Types>");
            datei("[Content_Types].xml", &ct)?;

            datei(
                "_rels/.rels",
                &rels(&[
                    ("officeDocument", "ppt/presentation.xml".into()),
                    ("http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties", "docProps/core.xml".into()),
                    ("extended-properties", "docProps/app.xml".into()),
                ]),
            )?;
            datei(
                "docProps/core.xml",
                &format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><dc:title>{}</dc:title><dc:creator>GodGrader</dc:creator></cp:coreProperties>", esc(&self.titel)),
            )?;
            datei(
                "docProps/app.xml",
                &format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"><Application>GodGrader</Application><Slides>{n}</Slides><Notes>{n}</Notes></Properties>"),
            )?;

            // presentation.xml: rId1 Master, rId2 Notizenmaster, rId3–5 Props/Theme, ab rId10 Folien
            let mut pr: Vec<(&str, String)> = vec![
                ("slideMaster", "slideMasters/slideMaster1.xml".into()),
                ("notesMaster", "notesMasters/notesMaster1.xml".into()),
                ("presProps", "presProps.xml".into()),
                ("viewProps", "viewProps.xml".into()),
                ("theme", "theme/theme1.xml".into()),
                ("tableStyles", "tableStyles.xml".into()),
            ];
            let erste = pr.len() + 1;
            for i in 1..=n {
                pr.push(("slide", format!("slides/slide{i}.xml")));
            }
            datei("ppt/_rels/presentation.xml.rels", &rels(&pr))?;
            let sld_ids: String = (0..n)
                .map(|i| format!("<p:sldId id=\"{}\" r:id=\"rId{}\"/>", 256 + i, erste + i))
                .collect();
            datei(
                "ppt/presentation.xml",
                &format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<p:presentation {NS} saveSubsetFonts=\"1\"><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst><p:notesMasterIdLst><p:notesMasterId r:id=\"rId2\"/></p:notesMasterIdLst><p:sldIdLst>{sld_ids}</p:sldIdLst><p:sldSz cx=\"12192000\" cy=\"6858000\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/><p:defaultTextStyle><a:defPPr><a:defRPr lang=\"de-DE\"/></a:defPPr></p:defaultTextStyle></p:presentation>"),
            )?;

            datei(
                "ppt/slideMasters/slideMaster1.xml",
                include_str!("pptx_vorlage/slideMaster1.xml"),
            )?;
            datei(
                "ppt/slideMasters/_rels/slideMaster1.xml.rels",
                &rels(&[
                    ("slideLayout", "../slideLayouts/slideLayout1.xml".into()),
                    ("theme", "../theme/theme1.xml".into()),
                ]),
            )?;
            datei(
                "ppt/slideLayouts/slideLayout1.xml",
                include_str!("pptx_vorlage/slideLayout1.xml"),
            )?;
            datei(
                "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
                &rels(&[("slideMaster", "../slideMasters/slideMaster1.xml".into())]),
            )?;
            datei(
                "ppt/notesMasters/notesMaster1.xml",
                include_str!("pptx_vorlage/notesMaster1.xml"),
            )?;
            datei(
                "ppt/notesMasters/_rels/notesMaster1.xml.rels",
                &rels(&[("theme", "../theme/theme2.xml".into())]),
            )?;
            datei(
                "ppt/theme/theme1.xml",
                include_str!("pptx_vorlage/theme1.xml"),
            )?;
            datei(
                "ppt/theme/theme2.xml",
                include_str!("pptx_vorlage/theme2.xml"),
            )?;
            datei(
                "ppt/presProps.xml",
                include_str!("pptx_vorlage/presProps.xml"),
            )?;
            datei(
                "ppt/viewProps.xml",
                include_str!("pptx_vorlage/viewProps.xml"),
            )?;
            datei(
                "ppt/tableStyles.xml",
                include_str!("pptx_vorlage/tableStyles.xml"),
            )?;

            for (i, f) in self.folien.iter().enumerate() {
                let i = i + 1;
                datei(&format!("ppt/slides/slide{i}.xml"), &f.xml())?;
                datei(
                    &format!("ppt/slides/_rels/slide{i}.xml.rels"),
                    &rels(&[
                        ("slideLayout", "../slideLayouts/slideLayout1.xml".into()),
                        ("notesSlide", format!("../notesSlides/notesSlide{i}.xml")),
                    ]),
                )?;
                datei(
                    &format!("ppt/notesSlides/notesSlide{i}.xml"),
                    &f.notizen_xml(),
                )?;
                datei(
                    &format!("ppt/notesSlides/_rels/notesSlide{i}.xml.rels"),
                    &rels(&[
                        ("notesMaster", "../notesMasters/notesMaster1.xml".into()),
                        ("slide", format!("../slides/slide{i}.xml")),
                    ]),
                )?;
            }
            z.finish()
                .map_err(|e| crate::Error::Ungueltig(e.to_string()))?;
        }
        Ok(buf.into_inner())
    }
}
