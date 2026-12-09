// Spiegel der Rust-Typen aus godgrader-core (serde-Namen).

export type SlotKind = 'abschreiben' | 'bewerten' | 'feedback' | 'zweitmeinung'
export type ReasoningEffort = 'standard' | 'niedrig' | 'mittel' | 'hoch'

export interface SlotConfig {
  model: string
  enabled: boolean
  temperature: number
  max_tokens: number | null
  reasoning: ReasoningEffort
}

export type SlotSet = Record<SlotKind, SlotConfig>

export interface AppSettings {
  slots: SlotSet
  parallelism: number
  zdr_only: boolean
  max_retries: number
  hinweis_bestaetigt: boolean
  strenge: Strenge
}

/** Bewertungsstrenge je AFB: −2 deutlich großzügiger … 0 normal … +2 deutlich strenger. */
export interface Strenge {
  afb_i: number
  afb_ii: number
  afb_iii: number
}

export interface StrengeNeu {
  klausur_ids: string[]
  aufgaben: string[]
  neu: number
  uebersprungen: number
}

export interface ModelInfo {
  id: string
  name: string
  provider: string
  created: number
  context_length: number | null
  price_in_per_m: number | null
  price_out_per_m: number | null
  reads_images: boolean
  supports_reasoning: boolean
  supports_structured: boolean
  supports_temperature: boolean
  max_completion_tokens: number | null
}

export interface ModelCache {
  fetched_at: number
  models: ModelInfo[]
}

export interface SlotCheck {
  kind: SlotKind
  model: string
  available: boolean
  problem: string | null
  suggestion: string | null
}

export interface KeyStatus {
  present: boolean
  masked: string | null
  error: string | null
}

export interface KeyInfo {
  label: string | null
  usage: number | null
  limit: number | null
  limit_remaining: number | null
  is_free_tier: boolean | null
}

export interface AppInfo {
  version: string
  data_dir: string
}

export const SLOTS: { kind: SlotKind; nr: number; titel: string; aufgabe: string }[] = [
  { kind: 'abschreiben', nr: 1, titel: 'Abschreiben', aufgabe: 'Handschrift → Text. Muss Bilder lesen können.' },
  { kind: 'bewerten', nr: 2, titel: 'Bewerten', aufgabe: 'Abschrift + Erwartungshorizont → BE-Vorschläge.' },
  { kind: 'feedback', nr: 3, titel: 'Feedback', aufgabe: 'Rückmeldetext pro Schüler.' },
  { kind: 'zweitmeinung', nr: 4, titel: 'Zweitmeinung', aufgabe: 'Unabhängige zweite Bewertung (optional).' },
]

// ---------- Projekte und Erwartungshorizont ----------

export type Stufe = 'oberstufe' | 'sek1'
export type Afb = 'I' | 'II' | 'III'
export type ElementArt = 'element' | 'raster'

export interface ProjektMeta {
  id: string
  titel: string
  lerngruppe: string
  datum: string
  stufe: Stufe
  halbe_be: boolean
  schwaerzen: boolean
  budget_usd: number | null
  warnschwelle_prozent: number | null
  erstellt: string
  geaendert: string
}

export interface Element {
  id: string
  titel: string
  text: string
  max_be: number
  art: ElementArt
  afb: Afb | null
}

export interface AfbAnteil {
  afb: Afb
  be: number
  zusatz: string | null
}

export interface Aufgabe {
  nr: string
  text: string
  max_be: number
  loesung: string
  elemente: Element[]
  afb: AfbAnteil[]
  hat_raster: boolean
}

export interface Kopf {
  titel: string
  schule: string | null
  schuljahr: string | null
  thema: string | null
  lerngruppe: string | null
  datum: string | null
  gleichwertig_hinweis: boolean
}

export interface Notenstufe {
  punkte: number | null
  note: string
  ab_be: number
}

export interface Notenschluessel {
  stufen: Notenstufe[]
  aus_dokument: boolean
}

export interface Erwartungshorizont {
  kopf: Kopf
  stufe: Stufe
  aufgaben: Aufgabe[]
  gesamt_be_dokument: number | null
  notenschluessel: Notenschluessel | null
  import_hinweise: string[]
}

export interface Warnung {
  aufgabe: string | null
  text: string
}

// ---------- Scans ----------

export type KlausurStatus = 'offen' | 'vorkorrigiert' | 'in_pruefung' | 'freigegeben'

export interface SeiteInfo {
  id: string
  nr: number
  halbteil: 'oben' | 'unten' | null
  quelle_seite: number
}

export interface KlausurInfo {
  id: string
  bezeichnung: string
  status: KlausurStatus
  quelle: string
  seiten: SeiteInfo[]
}

export interface Bereich { x: number; y: number; w: number; h: number }

export type SeitenAuswahl = { art: 'alle' } | { art: 'seiten'; liste: number[] }

export interface Schwaerzung { bereich: Bereich; seiten: SeitenAuswahl }

export interface ImportAuftrag { bezeichnung: string; pdf: string; seiten: number[] }

export interface Fortschritt { fertig: number; gesamt: number; text: string }

export interface AlleFreigabe { freigegeben: number; schon_freigegeben: number; offen: string[] }

export interface PdfInfo { seiten: number; name: string }

// ---------- KI-Verarbeitung ----------

export type SchrittStatus = 'offen' | 'laeuft' | 'fertig' | 'fehler'
export type SchrittArt = 'abschreiben' | 'bewerten' | 'zweitmeinung'

export interface KlausurFortschritt {
  id: string
  bezeichnung: string
  status: KlausurStatus
  seiten: number
  abschrift: SchrittStatus
  abschrift_hinweis: string | null
  aufgaben: number
  bewertet: number
  zweit: number
  laeuft: boolean
  fehler: string[]
  kosten: number
}

export interface Uebersicht {
  klausuren: KlausurFortschritt[]
  kosten_gesamt: number
  budget: number | null
  zweitmeinung: boolean
  hat_ewh: boolean
  laeuft: boolean
}

export interface Schaetzung {
  klausuren: number
  seitenbilder: number
  aufrufe: number
  kosten: number
  kosten_min: number
  kosten_max: number
  aus_erfahrung: boolean
  ohne_preis: string[]
  bisher: number
  budget: number | null
}

export type Ereignis =
  | { art: 'schritt'; klausur_id: string; schritt: SchrittArt; aufgabe: string; status: SchrittStatus; fehler: string | null }
  | { art: 'kosten'; gesamt: number }
  | { art: 'klausur'; klausur_id: string; status: KlausurStatus }
  | { art: 'hinweis'; text: string }

export interface LaufErgebnis {
  ende: 'fertig' | 'angehalten' | 'abgebrochen' | 'budget'
  fehler: number
  kosten: number
}

export interface PipelineMeldung { projekt_id: string; ereignis: Ereignis }
export interface PipelineEnde { projekt_id: string; ergebnis: LaufErgebnis | null; fehler: string | null }

export type PromptArt = 'abschreiben' | 'bewerten' | 'feedback' | 'ewh_hilfe'

export interface PromptVorlage {
  art: PromptArt
  titel: string
  text: string
  ist_standard: boolean
  platzhalter: string[]
}

export interface Aufruf {
  klausur_id: string | null
  art: string
  aufgabe: string | null
  modell: string
  tokens_ein: number
  tokens_aus: number
  kosten: number
  geschaetzt: boolean
  dauer_ms: number
  ok: boolean
}

// ---------- Prüfansicht ----------

export interface AbschriftZeile {
  aufgabe: string
  text: string
  ki_text: string
  unsicher: string[]
  seiten: number[]
}

export interface BewertungZeile {
  element_id: string
  aufgabe: string
  max_be: number
  ki_be: number | null
  begruendung: string
  beleg: string
  treffer?: string[]
  sicherheit: 'hoch' | 'mittel' | 'niedrig' | string
  unsicher: boolean
  zweit_be: number | null
  zweit_begruendung: string | null
  final_be: number | null
  bestaetigt: boolean
  /** Randbemerkung der Lehrkraft */
  kommentar: string
}

export interface Schritt {
  klausur_id: string
  art: SchrittArt
  aufgabe: string
  status: SchrittStatus
  modell: string | null
  fehler: string | null
  hinweis: string | null
  aktualisiert: string
}

export interface Ergebnis {
  summe: number
  summe_final: number
  gesamt: number
  prozent: number
  punkte: number | null
  note: string | null
  elemente: number
  bestaetigt: number
  geaendert: number
}

export interface PruefDaten {
  klausur: KlausurInfo
  abschriften: AbschriftZeile[]
  bewertungen: BewertungZeile[]
  schritte: Schritt[]
  ergebnis: Ergebnis
}

export interface ProtokollEintrag {
  element_id: string
  ki_be: number | null
  vorher: number | null
  nachher: number | null
  bestaetigt: boolean
  zeit: string
}

// ---------- Statistik und Export ----------

export interface KlausurZeile {
  id: string
  bezeichnung: string
  je_aufgabe: number[]
  summe: number
  prozent: number
  punkte: number | null
  note: string | null
}

export interface Quote { name: string; zusatz: string | null; erreicht: number; moeglich: number; quote: number }

export interface Statistik {
  stufe: Stufe
  anzahl: number
  nicht_freigegeben: string[]
  notenspiegel: { label: string; anzahl: number }[]
  durchschnitt: number | null
  median: number | null
  minimum: number | null
  maximum: number | null
  durchschnitt_prozent: number | null
  je_aufgabe: Quote[]
  je_afb: Quote[]
  je_element: Quote[]
  schwaechste: Quote[]
  geaendert: number
  mit_vorschlag: number
  geaendert_prozent: number | null
  schlecht_anzahl: number
  schlecht_prozent: number | null
  warnschwelle: number | null
  ueber_warnschwelle: boolean
}

export interface VorschauZeile {
  id: string
  bezeichnung: string
  status: KlausurStatus
  summe: number
  prozent: number
  punkte: number | null
  note: string | null
  vollstaendig: boolean
}

export interface Notenvorschau {
  stufe: Stufe
  zeilen: VorschauZeile[]
  anzahl: number
  offen: number
  freigegeben: number
  durchschnitt: number | null
  durchschnitt_prozent: number | null
  verteilung: { label: string; anzahl: number }[]
  schlecht_anzahl: number
  schlecht_prozent: number | null
  warnschwelle: number | null
  ueber_warnschwelle: boolean
  je_aufgabe: Quote[]
}

export interface AufgabeFortschritt { nr: string; erledigt: number; angefangen: number }
export interface PruefFortschritt {
  klausuren: number
  freigegeben: number
  je_aufgabe: AufgabeFortschritt[]
  erledigt: number
  gesamt: number
  elemente_bestaetigt: number
  elemente_gesamt: number
}

export interface StatistikAntwort { zeilen: KlausurZeile[]; statistik: Statistik; label: string; aufgaben: string[] }

export interface FeedbackZeile { klausur_id: string; text: string; ki_text: string; aktualisiert: string }
export interface FeedbackEintrag { klausur_id: string; bezeichnung: string; status: KlausurStatus; feedback: FeedbackZeile | null }
export interface FeedbackErgebnis { erzeugt: number; fehler: string[]; kosten: number; budget_erreicht: boolean }

export interface ExportOptionen { notenliste: boolean; korrekturboegen: boolean; sammeldatei: boolean; feedback: boolean; statistik: boolean; klarnamen: boolean; loesungen: boolean; praesentation: boolean; pdf_je_schueler: boolean; pdf_sammel: boolean; pdf_sammel_zwei: boolean; pdf_scan: boolean; handschrift: boolean }

// ---- Namenserkennung ----
export interface Schueler { id: string; vorname: string; nachname: string; pseudonym: string }
export interface NamenOptionen { ki_lesen: boolean }
export type NamenStatus = 'unbekannt' | 'sicher' | 'unsicher' | 'konflikt' | 'manuell'
export interface Kandidat { schueler_id: string; punkte: number }
export interface SeitenTreffer { seite: number; text: string; schueler_id: string | null; punkte: number; abweichend: boolean }
export interface NamenErgebnis { schueler_id: string | null; status: NamenStatus; kandidaten: Kandidat[]; seiten: SeitenTreffer[] }
export interface NamenDaten { klassenliste: Schueler[]; optionen: NamenOptionen; ergebnisse: Record<string, NamenErgebnis> }
export interface NamenLauf { sicher: number; offen: number; fehler: string[]; kosten: number }
export interface ExportBericht { ordner: string; dateien: string[]; fehlend: string[]; ohne_feedback: string[]; hinweise?: string[] }
