//! Word (.docx) → Blöcke. Liest `word/document.xml` direkt (zip + quick-xml).

use std::io::Read;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use super::blocks::{Block, Cell, Para, Run, Table};
use crate::{Error, Result};

/// Minimaler XML-Baum.
#[derive(Debug, Default)]
struct Node {
    name: String,
    attrs: Vec<(String, String)>,
    children: Vec<Node>,
    text: String,
}

impl Node {
    fn attr(&self, key: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
    fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }
    fn find(&self, path: &[&str]) -> Option<&Node> {
        let mut n = self;
        for p in path {
            n = n.child(p)?;
        }
        Some(n)
    }
}

fn start_node(e: &BytesStart) -> Node {
    let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
    let attrs = e
        .attributes()
        .flatten()
        .map(|a| {
            (
                String::from_utf8_lossy(a.key.as_ref()).into_owned(),
                a.unescape_value()
                    .map(|v| v.into_owned())
                    .unwrap_or_default(),
            )
        })
        .collect();
    Node {
        name,
        attrs,
        ..Default::default()
    }
}

fn parse_xml(xml: &str) -> Result<Node> {
    let mut reader = Reader::from_str(xml);
    let mut stack: Vec<Node> = vec![Node::default()];
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => stack.push(start_node(&e)),
            Ok(Event::Empty(e)) => {
                let n = start_node(&e);
                stack.last_mut().expect("Wurzel").children.push(n);
            }
            Ok(Event::End(_)) => {
                let n = stack.pop().expect("Element");
                stack
                    .last_mut()
                    .ok_or_else(|| Error::Ungueltig("Word-Datei ist beschädigt.".into()))?
                    .children
                    .push(n);
            }
            Ok(Event::Text(t)) => {
                if let Some(n) = stack.last_mut() {
                    let text = t.unescape().map_err(|e| Error::Ungueltig(e.to_string()))?;
                    n.text.push_str(&text);
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(Error::Ungueltig(format!("Word-Datei nicht lesbar: {e}"))),
            _ => {}
        }
    }
    stack
        .pop()
        .ok_or_else(|| Error::Ungueltig("Word-Datei ist leer.".into()))
}

fn on(n: Option<&Node>) -> bool {
    match n {
        None => false,
        Some(n) => !matches!(n.attr("w:val"), Some("0" | "false" | "none")),
    }
}

fn collect_runs(node: &Node, out: &mut Vec<Run>) {
    for c in &node.children {
        match c.name.as_str() {
            "w:r" => {
                let rpr = c.child("w:rPr");
                let bold = on(rpr.and_then(|r| r.child("w:b")));
                let italic = on(rpr.and_then(|r| r.child("w:i")));
                let mut text = String::new();
                for rc in &c.children {
                    match rc.name.as_str() {
                        "w:t" => text.push_str(&rc.text),
                        "w:tab" | "w:ptab" => text.push('\t'),
                        "w:br" | "w:cr" => text.push(' '),
                        "w:noBreakHyphen" => text.push('-'),
                        "w:softHyphen" => {}
                        "w:sym" => text.push('•'),
                        _ => {}
                    }
                }
                if !text.is_empty() {
                    out.push(Run { text, bold, italic });
                }
            }
            // Gelöschtes (Änderungsverfolgung) ignorieren
            "w:del" | "w:pPr" | "w:rPr" => {}
            // Hyperlinks, Einfügungen, Smart Tags, Felder: Inhalt übernehmen
            _ => collect_runs(c, out),
        }
    }
}

/// Ebene einer Word-Liste aus `numbering.xml`.
#[derive(Debug, Clone, Default)]
struct Ebene {
    format: String,
    text: String,
    start: u32,
}

/// Automatische Word-Nummerierung: rechnet die angezeigten Nummern nach,
/// damit „1.“, „a)“ usw. im Text stehen wie bei getippten Nummern.
#[derive(Debug, Default)]
struct Nummerierung {
    /// numId → Ebenen (ilvl 0–8)
    listen: std::collections::HashMap<String, Vec<Ebene>>,
    /// numId → Zähler je Ebene
    zaehler: std::collections::HashMap<String, [u32; 9]>,
    /// Formatvorlage (styleId) → (numId, ilvl), z. B. „Listennummer“
    vorlagen: std::collections::HashMap<String, (String, usize)>,
}

fn roemisch(mut n: u32) -> String {
    let t = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut s = String::new();
    for (w, z) in t {
        while n >= w {
            s.push_str(z);
            n -= w;
        }
    }
    s
}

fn buchstabe(n: u32) -> String {
    if n == 0 {
        return String::new();
    }
    let c = (b'a' + ((n - 1) % 26) as u8) as char;
    c.to_string().repeat(((n - 1) / 26 + 1) as usize)
}

impl Nummerierung {
    fn lesen(xml: &str) -> Self {
        let Ok(root) = parse_xml(xml) else {
            return Self::default();
        };
        let Some(num) = root.child("w:numbering") else {
            return Self::default();
        };
        let mut abstrakt: std::collections::HashMap<String, Vec<Ebene>> = Default::default();
        for a in num.children.iter().filter(|c| c.name == "w:abstractNum") {
            let Some(id) = a.attr("w:abstractNumId") else {
                continue;
            };
            let mut ebenen = vec![Ebene::default(); 9];
            for l in a.children.iter().filter(|c| c.name == "w:lvl") {
                let i = l
                    .attr("w:ilvl")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                if i < 9 {
                    ebenen[i] = Ebene {
                        format: l
                            .child("w:numFmt")
                            .and_then(|n| n.attr("w:val"))
                            .unwrap_or("decimal")
                            .to_string(),
                        text: l
                            .child("w:lvlText")
                            .and_then(|n| n.attr("w:val"))
                            .unwrap_or("")
                            .to_string(),
                        start: l
                            .child("w:start")
                            .and_then(|n| n.attr("w:val"))
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(1),
                    };
                }
            }
            abstrakt.insert(id.to_string(), ebenen);
        }
        let mut listen = std::collections::HashMap::new();
        for n in num.children.iter().filter(|c| c.name == "w:num") {
            let (Some(id), Some(aid)) = (
                n.attr("w:numId"),
                n.child("w:abstractNumId").and_then(|a| a.attr("w:val")),
            ) else {
                continue;
            };
            if let Some(mut e) = abstrakt.get(aid).cloned() {
                for o in n.children.iter().filter(|c| c.name == "w:lvlOverride") {
                    let i = o
                        .attr("w:ilvl")
                        .and_then(|v| v.parse::<usize>().ok())
                        .unwrap_or(0);
                    if let (Some(s), true) = (
                        o.child("w:startOverride")
                            .and_then(|s| s.attr("w:val"))
                            .and_then(|v| v.parse().ok()),
                        i < 9,
                    ) {
                        e[i].start = s;
                    }
                }
                listen.insert(id.to_string(), e);
            }
        }
        Nummerierung {
            listen,
            ..Default::default()
        }
    }

    /// Nummerierung aus Formatvorlagen (`styles.xml`).
    fn vorlagen_lesen(&mut self, xml: &str) {
        let Ok(root) = parse_xml(xml) else { return };
        let Some(styles) = root.child("w:styles") else {
            return;
        };
        let mut basis: std::collections::HashMap<String, String> = Default::default();
        for st in styles.children.iter().filter(|c| c.name == "w:style") {
            let Some(id) = st.attr("w:styleId") else {
                continue;
            };
            if let Some(b) = st.child("w:basedOn").and_then(|b| b.attr("w:val")) {
                basis.insert(id.to_string(), b.to_string());
            }
            let Some(np) = st.find(&["w:pPr", "w:numPr"]) else {
                continue;
            };
            let Some(num_id) = np.child("w:numId").and_then(|n| n.attr("w:val")) else {
                continue;
            };
            let ilvl = np
                .child("w:ilvl")
                .and_then(|n| n.attr("w:val"))
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            self.vorlagen
                .insert(id.to_string(), (num_id.to_string(), ilvl));
        }
        // Vererbung über basedOn (eine Ebene reicht in der Praxis meist; bis 5)
        for _ in 0..5 {
            let neu: Vec<(String, (String, usize))> = basis
                .iter()
                .filter(|(id, _)| !self.vorlagen.contains_key(*id))
                .filter_map(|(id, b)| self.vorlagen.get(b).map(|v| (id.clone(), v.clone())))
                .collect();
            if neu.is_empty() {
                break;
            }
            self.vorlagen.extend(neu);
        }
    }

    /// Nummer für einen Listenabsatz. `None` bei Aufzählungspunkten.
    fn naechste(&mut self, num_id: &str, ilvl: usize) -> Option<String> {
        let ebenen = self.listen.get(num_id)?;
        let ilvl = ilvl.min(8);
        let e = &ebenen[ilvl];
        if matches!(e.format.as_str(), "bullet" | "none" | "") {
            return None;
        }
        let z = self.zaehler.entry(num_id.to_string()).or_insert([0; 9]);
        z[ilvl] = if z[ilvl] == 0 { e.start } else { z[ilvl] + 1 };
        for t in z.iter_mut().skip(ilvl + 1) {
            *t = 0;
        }
        let mut label = e.text.clone();
        for k in 0..=ilvl {
            let wert = if z[k] == 0 { ebenen[k].start } else { z[k] };
            let s = match ebenen[k].format.as_str() {
                "lowerLetter" => buchstabe(wert),
                "upperLetter" => buchstabe(wert).to_uppercase(),
                "lowerRoman" => roemisch(wert),
                "upperRoman" => roemisch(wert).to_uppercase(),
                _ => wert.to_string(),
            };
            label = label.replace(&format!("%{}", k + 1), &s);
        }
        let label = label.trim().to_string();
        (!label.is_empty()).then_some(label)
    }
}

fn para(node: &Node, nr: &mut Nummerierung) -> Para {
    let ppr = node.child("w:pPr");
    let num_pr = ppr.and_then(|p| p.child("w:numPr"));
    let aus_vorlage = ppr
        .and_then(|p| p.child("w:pStyle"))
        .and_then(|s| s.attr("w:val"))
        .and_then(|s| nr.vorlagen.get(s).cloned());
    let num_id: Option<String> = num_pr
        .and_then(|n| n.child("w:numId"))
        .and_then(|n| n.attr("w:val"))
        .map(str::to_string)
        .or_else(|| aus_vorlage.as_ref().map(|v| v.0.clone()))
        .filter(|v| v != "0");
    let ilvl = num_pr
        .and_then(|n| n.child("w:ilvl"))
        .and_then(|n| n.attr("w:val"))
        .and_then(|v| v.parse::<usize>().ok())
        .or_else(|| aus_vorlage.as_ref().map(|v| v.1))
        .unwrap_or(0);
    let label = num_id.as_deref().and_then(|id| nr.naechste(id, ilvl));
    let bullet = num_id.is_some() && label.is_none();
    let centered = matches!(
        ppr.and_then(|p| p.child("w:jc"))
            .and_then(|j| j.attr("w:val")),
        Some("center")
    );
    let indent = ppr
        .and_then(|p| p.child("w:ind"))
        .and_then(|i| i.attr("w:left").or(i.attr("w:start")))
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(0);
    let hanging = ppr
        .and_then(|p| p.child("w:ind"))
        .and_then(|i| i.attr("w:hanging"))
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(0);
    let mut runs = Vec::new();
    collect_runs(node, &mut runs);
    let numbered = label.is_some() && !runs.is_empty();
    if let (Some(l), true) = (label, numbered) {
        runs.insert(
            0,
            Run {
                text: format!("{l}\t"),
                bold: false,
                italic: false,
            },
        );
    }
    Para {
        runs,
        bullet,
        centered,
        at_margin: indent - hanging <= 0 || (numbered && ilvl == 0),
        numbered,
    }
}

fn table(node: &Node, nr: &mut Nummerierung) -> Table {
    let mut rows = Vec::new();
    for tr in node.children.iter().filter(|c| c.name == "w:tr") {
        let mut cells = Vec::new();
        for tc in tr.children.iter().filter(|c| c.name == "w:tc") {
            let tcpr = tc.child("w:tcPr");
            let fill = tcpr
                .and_then(|p| p.child("w:shd"))
                .and_then(|s| s.attr("w:fill"))
                .unwrap_or("auto");
            let shaded = !matches!(fill.to_ascii_lowercase().as_str(), "auto" | "ffffff" | "");
            // Vertikal verbundene Fortsetzungszellen bleiben leer
            let mut paras = Vec::new();
            for c in &tc.children {
                match c.name.as_str() {
                    "w:p" => paras.push(para(c, nr)),
                    "w:tbl" => {
                        // verschachtelte Tabelle: als Textabsätze übernehmen
                        for row in table(c, nr).rows {
                            let t: Vec<String> = row.iter().map(|x| x.text()).collect();
                            paras.push(Para::plain(t.join(" | ")));
                        }
                    }
                    _ => {}
                }
            }
            let cell = Cell { paras, shaded };
            let span = tcpr
                .and_then(|p| p.child("w:gridSpan"))
                .and_then(|g| g.attr("w:val"))
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1);
            cells.push(cell);
            // verbundene Spalten als leere Zellen auffüllen, damit Spalten passen
            for _ in 1..span {
                cells.push(Cell::default());
            }
        }
        rows.push(cells);
    }
    Table { rows }
}

fn body_blocks(node: &Node, nr: &mut Nummerierung, out: &mut Vec<Block>) {
    for c in &node.children {
        match c.name.as_str() {
            "w:p" => out.push(Block::Para(para(c, nr))),
            "w:tbl" => out.push(Block::Table(table(c, nr))),
            "w:sdt" => {
                if let Some(content) = c.child("w:sdtContent") {
                    body_blocks(content, nr, out);
                }
            }
            _ => {}
        }
    }
}

/// Liest eine .docx-Datei aus Bytes.
pub fn read_docx(bytes: &[u8]) -> Result<Vec<Block>> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|_| Error::Ungueltig("Keine gültige Word-Datei (.docx).".into()))?;
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .map_err(|_| Error::Ungueltig("Word-Datei ohne Dokumentinhalt.".into()))?
        .read_to_string(&mut xml)?;
    let mut nr = String::new();
    let gelesen = match zip.by_name("word/numbering.xml") {
        Ok(mut f) => f.read_to_string(&mut nr).is_ok(),
        Err(_) => false,
    };
    let mut nummerierung = if gelesen {
        Nummerierung::lesen(&nr)
    } else {
        Nummerierung::default()
    };
    let mut st = String::new();
    let styles_ok = match zip.by_name("word/styles.xml") {
        Ok(mut f) => f.read_to_string(&mut st).is_ok(),
        Err(_) => false,
    };
    if styles_ok {
        nummerierung.vorlagen_lesen(&st);
    }
    let root = parse_xml(&xml)?;
    let body = root
        .find(&["w:document", "w:body"])
        .ok_or_else(|| Error::Ungueltig("Word-Datei ohne Textkörper.".into()))?;
    let mut out = Vec::new();
    body_blocks(body, &mut nummerierung, &mut out);
    Ok(out)
}
