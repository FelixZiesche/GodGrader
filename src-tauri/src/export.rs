//! Commands für Feedback, Statistik und Exporte (Meilenstein 6).

use godgrader_core::export::ausgabe::{self, ExportBericht, ExportOptionen};
use godgrader_core::export::statistik::{self, KlausurZeile, Statistik};
use godgrader_core::ki::feedback::{self, FeedbackErgebnis, FeedbackZeile};
use godgrader_core::ki::verorten;
use godgrader_core::projekt::Projekt;
use godgrader_core::scans::KlausurStatus;
use godgrader_core::{Error, Result};
use serde::Serialize;
use tauri::State;

use crate::state::AppState;

#[derive(Serialize)]
pub struct StatistikAntwort {
    zeilen: Vec<KlausurZeile>,
    statistik: Statistik,
    label: &'static str,
    aufgaben: Vec<String>,
}

#[tauri::command]
pub fn statistik(state: State<'_, AppState>, project_id: String) -> Result<StatistikAntwort> {
    let p = Projekt::open(&state.paths, &project_id)?;
    let ewh = p
        .ewh()?
        .ok_or_else(|| Error::Ungueltig("Kein Erwartungshorizont im Projekt.".into()))?;
    let (zeilen, statistik) = statistik::berechnen(&p, &ewh)?;
    Ok(StatistikAntwort {
        zeilen,
        statistik,
        label: ausgabe::bezeichnungs_label(&p)?,
        aufgaben: ewh.aufgabennummern(),
    })
}

#[derive(Serialize)]
pub struct FeedbackEintrag {
    klausur_id: String,
    bezeichnung: String,
    status: KlausurStatus,
    feedback: Option<FeedbackZeile>,
}

#[tauri::command]
pub fn feedback_liste(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<Vec<FeedbackEintrag>> {
    let p = Projekt::open(&state.paths, &project_id)?;
    p.klausuren()?
        .into_iter()
        .map(|k| {
            Ok(FeedbackEintrag {
                feedback: p.feedback(&k.id)?,
                klausur_id: k.id,
                bezeichnung: k.bezeichnung,
                status: k.status,
            })
        })
        .collect()
}

#[tauri::command]
pub async fn feedback_erzeugen(
    state: State<'_, AppState>,
    project_id: String,
    klausur_ids: Vec<String>,
) -> Result<FeedbackErgebnis> {
    let konfig = crate::ki::konfig(&state)?;
    let client = state.client(true)?;
    let p = Projekt::open(&state.paths, &project_id)?;
    feedback::erzeugen(p, client, konfig, klausur_ids).await
}

#[tauri::command]
pub fn feedback_speichern(
    state: State<'_, AppState>,
    project_id: String,
    klausur_id: String,
    text: String,
) -> Result<()> {
    Projekt::open(&state.paths, &project_id)?.feedback_speichern(&klausur_id, &text, false)
}

#[tauri::command]
pub async fn exportieren(
    state: State<'_, AppState>,
    project_id: String,
    ordner: String,
    optionen: ExportOptionen,
) -> Result<ExportBericht> {
    // Korrektur auf dem Scan: erst die Stellen suchen lassen (nur, was noch fehlt)
    let mut hinweise = Vec::new();
    if optionen.pdf_scan {
        let p = Projekt::open(&state.paths, &project_id)?;
        let ids: Vec<String> = p
            .klausuren()?
            .into_iter()
            .filter(|k| k.status == KlausurStatus::Freigegeben)
            .filter(|k| p.offene_verortungen(&k.id).is_ok_and(|o| !o.is_empty()))
            .map(|k| k.id)
            .collect();
        if !ids.is_empty() {
            let konfig = crate::ki::konfig(&state)?;
            let client = state.client(true)?;
            match verorten::verorten(p, client, konfig, ids).await {
                Ok(e) => {
                    if e.gesucht > 0 {
                        hinweise.push(format!(
                            "Stellen auf den Scans: {} von {} gefunden (Kosten {:.2} $).",
                            e.gefunden, e.gesucht, e.kosten
                        ));
                    }
                    if e.budget_erreicht {
                        hinweise.push("Das Kostenlimit des Projekts ist erreicht: Nicht alle Stellen wurden gesucht.".into());
                    }
                    hinweise.extend(e.fehler);
                }
                Err(e) => hinweise.push(format!("Stellen auf den Scans nicht gesucht: {e}")),
            }
        }
    }
    let paths = state.paths.clone();
    let mut bericht = tauri::async_runtime::spawn_blocking(move || {
        let p = Projekt::open(&paths, &project_id)?;
        ausgabe::exportieren(&p, std::path::Path::new(&ordner), &optionen)
    })
    .await
    .map_err(|e| Error::Ungueltig(e.to_string()))??;
    hinweise.append(&mut bericht.hinweise);
    bericht.hinweise = hinweise;
    Ok(bericht)
}

#[derive(Serialize)]
pub struct BogenErgebnis {
    pfad: String,
    /// Hinweis zur Rückmeldung (erzeugt, fehlgeschlagen …), sonst leer.
    hinweis: String,
}

/// Erzeugt den Korrekturbogen einer freigegebenen Klausur in einem
/// temporären Ordner und öffnet ihn im Standardprogramm (meist Word), wo er
/// gedruckt oder gespeichert werden kann. Fehlt noch die Rückmeldung, lässt
/// sie zuerst die KI schreiben.
#[tauri::command]
pub async fn korrekturbogen_oeffnen(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    klausur_id: String,
) -> Result<BogenErgebnis> {
    use tauri_plugin_opener::OpenerExt;
    let p = Projekt::open(&state.paths, &project_id)?;
    if p.klausur(&klausur_id)?.status != KlausurStatus::Freigegeben {
        return Err(Error::Ungueltig(
            "Bitte die Klausur zuerst freigeben. Der Korrekturbogen enthält nur bestätigte BE."
                .into(),
        ));
    }
    let mut hinweis = String::new();
    let hat_rueckmeldung = p
        .feedback(&klausur_id)?
        .is_some_and(|f| !f.text.trim().is_empty());
    if !hat_rueckmeldung {
        let konfig = crate::ki::konfig(&state)?;
        if konfig.slots.feedback.model.trim().is_empty() {
            hinweis =
                "Ohne Rückmeldung: Der Slot „Feedback“ hat noch kein Modell (siehe „Modelle“)."
                    .into();
        } else {
            let client = state.client(true)?;
            match feedback::erzeugen(p, client, konfig, vec![klausur_id.clone()]).await {
                Ok(e) if e.erzeugt > 0 => {
                    hinweis = "Die Rückmeldung hat die KI eben geschrieben. Ändern können Sie sie unter „Export“.".into()
                }
                Ok(e) if e.budget_erreicht => {
                    hinweis = "Ohne Rückmeldung: Das Kostenlimit des Projekts ist erreicht.".into()
                }
                Ok(e) => {
                    hinweis = format!("Ohne Rückmeldung: {}", e.fehler.join(" "));
                }
                Err(e) => hinweis = format!("Ohne Rückmeldung: {e}"),
            }
        }
    }
    let paths = state.paths.clone();
    let pfad = tauri::async_runtime::spawn_blocking(move || -> Result<std::path::PathBuf> {
        let p = Projekt::open(&paths, &project_id)?;
        let (name, bytes) = ausgabe::korrekturbogen_einzeln(&p, &klausur_id)?;
        let ordner = std::env::temp_dir().join("GodGrader");
        std::fs::create_dir_all(&ordner)?;
        let ziel = ordner.join(&name);
        // Ist die Datei noch in Word geöffnet, ist sie gesperrt: dann mit Zeitstempel.
        if std::fs::write(&ziel, &bytes).is_ok() {
            return Ok(ziel);
        }
        let zeit = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let ziel = ordner.join(name.replace(".docx", &format!("_{zeit}.docx")));
        std::fs::write(&ziel, &bytes)?;
        Ok(ziel)
    })
    .await
    .map_err(|e| Error::Ungueltig(e.to_string()))??;
    app.opener()
        .open_path(pfad.display().to_string(), None::<&str>)
        .map_err(|e| Error::Ungueltig(format!("Datei erstellt, aber nicht geöffnet: {e}")))?;
    Ok(BogenErgebnis {
        pfad: pfad.display().to_string(),
        hinweis,
    })
}

/// Erzeugt die Auswertungs-PowerPoint für die Klasse in einem temporären
/// Ordner und öffnet sie im Standardprogramm (meist PowerPoint).
#[tauri::command]
pub async fn auswertung_oeffnen(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    project_id: String,
) -> Result<String> {
    use tauri_plugin_opener::OpenerExt;
    let paths = state.paths.clone();
    let pfad = tauri::async_runtime::spawn_blocking(move || -> Result<std::path::PathBuf> {
        let p = Projekt::open(&paths, &project_id)?;
        let (name, bytes) = ausgabe::auswertung_einzeln(&p)?;
        let ordner = std::env::temp_dir().join("GodGrader");
        std::fs::create_dir_all(&ordner)?;
        let ziel = ordner.join(&name);
        // Ist die Datei noch in PowerPoint geöffnet, ist sie gesperrt: dann mit Zeitstempel.
        if std::fs::write(&ziel, &bytes).is_ok() {
            return Ok(ziel);
        }
        let zeit = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let ziel = ordner.join(name.replace(".pptx", &format!("_{zeit}.pptx")));
        std::fs::write(&ziel, &bytes)?;
        Ok(ziel)
    })
    .await
    .map_err(|e| Error::Ungueltig(e.to_string()))??;
    app.opener()
        .open_path(pfad.display().to_string(), None::<&str>)
        .map_err(|e| Error::Ungueltig(format!("Datei erstellt, aber nicht geöffnet: {e}")))?;
    Ok(pfad.display().to_string())
}

/// Öffnet den Exportordner im Dateimanager. Nur Ordner, keine Dateien.
#[tauri::command]
pub fn ordner_oeffnen(app: tauri::AppHandle, ordner: String) -> Result<()> {
    use tauri_plugin_opener::OpenerExt;
    if !std::path::Path::new(&ordner).is_dir() {
        return Err(Error::Ungueltig("Der Ordner existiert nicht.".into()));
    }
    app.opener()
        .open_path(ordner, None::<&str>)
        .map_err(|e| Error::Ungueltig(e.to_string()))
}
