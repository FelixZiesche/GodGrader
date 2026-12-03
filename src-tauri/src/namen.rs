//! Commands für Klassenliste und automatische Namenserkennung.

use std::collections::HashMap;

use godgrader_core::ki::namen_lesen;
use godgrader_core::ki::speicher::Aufruf;
use godgrader_core::namen::{self, NamenErgebnis, NamenOptionen, NamenStatus, Schueler};
use godgrader_core::projekt::Projekt;
use godgrader_core::scans::Fortschritt;
use godgrader_core::slots::SlotKind;
use godgrader_core::{Error, Result};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::commands::blocking;
use crate::state::AppState;

#[derive(Serialize)]
pub struct NamenDaten {
    klassenliste: Vec<Schueler>,
    optionen: NamenOptionen,
    ergebnisse: HashMap<String, NamenErgebnis>,
}

#[tauri::command]
pub fn namen_daten(state: State<'_, AppState>, project_id: String) -> Result<NamenDaten> {
    let p = Projekt::open(&state.paths, &project_id)?;
    Ok(NamenDaten {
        klassenliste: p.klassenliste()?,
        optionen: p.namen_optionen()?,
        ergebnisse: p.namen_alle()?,
    })
}

#[tauri::command]
pub fn klassenliste_importieren(
    state: State<'_, AppState>,
    project_id: String,
    path: String,
) -> Result<Vec<Schueler>> {
    Projekt::open(&state.paths, &project_id)?.klassenliste_importieren(std::path::Path::new(&path))
}

#[tauri::command]
pub fn klassenliste_leeren(state: State<'_, AppState>, project_id: String) -> Result<()> {
    Projekt::open(&state.paths, &project_id)?.klassenliste_leeren()
}

#[tauri::command]
pub fn namen_optionen_setzen(
    state: State<'_, AppState>,
    project_id: String,
    optionen: NamenOptionen,
) -> Result<()> {
    Projekt::open(&state.paths, &project_id)?.set_namen_optionen(&optionen)
}

#[tauri::command]
pub fn namen_zuordnen(
    state: State<'_, AppState>,
    project_id: String,
    klausur_id: String,
    schueler_id: Option<String>,
) -> Result<HashMap<String, NamenErgebnis>> {
    let p = Projekt::open(&state.paths, &project_id)?;
    p.namen_zuordnen(&klausur_id, schueler_id.as_deref())?;
    p.namen_alle()
}

#[tauri::command]
pub async fn namensfelder_vorschau(
    state: State<'_, AppState>,
    project_id: String,
    klausur_id: String,
) -> Result<Vec<(u32, String)>> {
    let paths = state.paths.clone();
    blocking(move || Projekt::open(&paths, &project_id)?.namensfelder_vorschau(&klausur_id)).await
}

#[derive(Serialize)]
pub struct NamenLauf {
    sicher: usize,
    offen: usize,
    fehler: Vec<String>,
    kosten: f64,
}

/// Liest die Namensfelder der gewählten Klausuren (bereits von Hand
/// zugeordnete werden übersprungen) und gleicht sie lokal ab.
#[tauri::command]
pub async fn namen_erkennen(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    klausur_ids: Vec<String>,
) -> Result<NamenLauf> {
    let paths = state.paths.clone();
    let s = state.settings();
    let modelle = crate::ki::modelle(&state);
    let slot = s.slots.get(SlotKind::Abschreiben).clone();
    let info = modelle.iter().find(|m| m.id == slot.model).cloned();
    {
        let p = Projekt::open(&paths, &project_id)?;
        if p.klassenliste()?.is_empty() {
            return Err(Error::Ungueltig(
                "Bitte zuerst eine Klassenliste importieren.".into(),
            ));
        }
        if !p.namen_optionen()?.ki_lesen {
            return Err(Error::Ungueltig(
                "Das Lesen der Namensfelder durch die KI ist ausgeschaltet. Bitte von Hand zuordnen.".into(),
            ));
        }
    }
    let client = state.client(true)?;
    let gesamt = klausur_ids.len();
    let mut lauf = NamenLauf {
        sicher: 0,
        offen: 0,
        fehler: vec![],
        kosten: 0.0,
    };
    for (i, kid) in klausur_ids.iter().enumerate() {
        let (bezeichnung, ausschnitte) = {
            let paths = paths.clone();
            let (pid, kid) = (project_id.clone(), kid.clone());
            blocking(move || {
                let p = Projekt::open(&paths, &pid)?;
                let k = p.klausur(&kid)?;
                let manuell = p
                    .namen_ergebnis(&kid)?
                    .map(|e| e.status == NamenStatus::Manuell)
                    .unwrap_or(false);
                let a = if manuell {
                    None
                } else {
                    Some(p.namensfelder(&kid)?)
                };
                Ok((k.bezeichnung, a))
            })
            .await?
        };
        let _ = app.emit(
            "namen-fortschritt",
            Fortschritt {
                fertig: i,
                gesamt,
                text: format!("Namen lesen: {bezeichnung}"),
            },
        );
        let Some(ausschnitte) = ausschnitte else {
            lauf.sicher += 1;
            continue;
        };
        let start = std::time::Instant::now();
        match namen_lesen::lesen(&client, &slot, info.as_ref(), &ausschnitte, s.zdr_only).await {
            Ok((funde, nutzung, modell)) => {
                lauf.kosten += nutzung.kosten;
                let paths = paths.clone();
                let (pid, kid2) = (project_id.clone(), kid.clone());
                let e = blocking(move || {
                    let p = Projekt::open(&paths, &pid)?;
                    p.aufruf_protokollieren(&Aufruf {
                        klausur_id: Some(kid2.clone()),
                        art: "namen".into(),
                        aufgabe: None,
                        modell,
                        tokens_ein: nutzung.tokens_ein,
                        tokens_aus: nutzung.tokens_aus,
                        kosten: nutzung.kosten,
                        geschaetzt: nutzung.geschaetzt,
                        dauer_ms: start.elapsed().as_millis() as u64,
                        ok: true,
                    })?;
                    let e = namen::auswerten(&funde, &p.klassenliste()?);
                    p.namen_erkannt(&kid2, e)
                })
                .await?;
                if e.status == NamenStatus::Sicher {
                    lauf.sicher += 1;
                } else {
                    lauf.offen += 1;
                }
            }
            Err(e) => {
                lauf.offen += 1;
                lauf.fehler.push(format!("{bezeichnung}: {e}"));
            }
        }
    }
    let _ = app.emit(
        "namen-fortschritt",
        Fortschritt {
            fertig: gesamt,
            gesamt,
            text: "fertig".into(),
        },
    );
    // Konflikte nachträglich zählen
    let p = Projekt::open(&paths, &project_id)?;
    let alle = p.namen_alle()?;
    lauf.sicher = klausur_ids
        .iter()
        .filter(|k| alle.get(*k).map(|e| e.status.gilt()).unwrap_or(false))
        .count();
    lauf.offen = klausur_ids.len() - lauf.sicher;
    Ok(lauf)
}
