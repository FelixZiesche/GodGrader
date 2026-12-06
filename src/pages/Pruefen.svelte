<script lang="ts">
  import { onDestroy, onMount, tick } from 'svelte'
  import { api, fehlertext } from '../lib/api'
  import { store } from '../lib/store.svelte'
  import Seitenansicht from '../components/Seitenansicht.svelte'
  import { beLesen, stuecke } from '../lib/markierung'
  import { entziffern, unklareStellen, type UnklareStelle } from '../lib/entziffern'
  import { mdZuHtml } from '../lib/markdown'
  import type { BewertungZeile, Element, Erwartungshorizont, KlausurInfo, PruefFortschritt, Notenvorschau, ProjektMeta, ProtokollEintrag, PruefDaten } from '../lib/types'

  type Eintrag = { nr: string; el: Element; b: BewertungZeile | undefined }

  const projekt = $derived(store.projekt)
  const halbe = $derived(!!projekt?.halbe_be)

  let ewh = $state<Erwartungshorizont | null>(null)
  let klausuren = $state<KlausurInfo[]>([])
  let kid = $state<string | null>(null)
  let daten = $state<PruefDaten | null>(null)
  let auswahl = $state<string | null>(null)
  let nurUnsicher = $state(false)
  let seite = $state(0)
  let fehler = $state<string | null>(null)
  let meldung = $state<string | null>(null)
  let neuBewertet = $state<string | null>(null)
  let laden = $state(true)
  let protokoll = $state<ProtokollEintrag[] | null>(null)

  // Abschrift der gewählten Aufgabe
  let abschriftNr = $state<string | null>(null)
  let abschriftText = $state('')
  let abschriftGeaendert = $state(false)
  let bearbeitet = $state<Record<string, boolean>>({})

  // Ansicht: Abschrift und Randspalte (markierter Text mit BE) ein-/ausblenden
  let zeigeAbschrift = $state(true)
  let zeigeRand = $state(true)
  let zeigeEwh = $state(false)
  let zeigeScan = $state(true)
  // Vorläufiger Notenschnitt aller Klausuren
  let vorschau = $state<Notenvorschau | null>(null)
  let zeigeNoten = $state(false)
  let hover = $state<string | null>(null)
  // Korrekturfortschritt über alle Klausuren
  let fortschritt = $state<PruefFortschritt | null>(null)
  // Aufgabenweise korrigieren: '' = ganze Klausur, sonst Aufgabennummer
  let aufgabeFest = $state('')

  const STATUS: Record<string, string> = { offen: 'offen', vorkorrigiert: 'vorkorrigiert', in_pruefung: 'in Prüfung', freigegeben: 'freigegeben' }
  const be = (x: number | null | undefined) => (x == null ? '–' : String(x).replace('.', ','))

  const freigegeben = $derived(daten?.klausur.status === 'freigegeben')
  const alle = $derived<Eintrag[]>(
    ewh && daten
      ? ewh.aufgaben.flatMap((a) => a.elemente.map((el) => ({ nr: a.nr, el, b: daten!.bewertungen.find((b) => b.element_id === el.id) })))
      : [],
  )
  const abweichung = (b: BewertungZeile | undefined) => !!b && b.zweit_be != null && b.ki_be != null && Math.abs(b.zweit_be - b.ki_be) >= 1
  const istUnsicher = (e: Eintrag) => !e.b || e.b.ki_be == null || e.b.unsicher || e.b.sicherheit === 'niedrig' || abweichung(e.b)
  const sichtbar = $derived(nurUnsicher ? alle.filter(istUnsicher) : alle)
  /** Was rechts angezeigt und mit J/K durchlaufen wird. */
  const imBlick = $derived(aufgabeFest ? sichtbar.filter((e) => e.nr === aufgabeFest) : sichtbar)
  const stellen = $derived(unklareStellen(abschriftText))
  const istFolgefehler = (t: string | undefined) => !!t && /^\s*folgefehler/i.test(t)
  const anzahlUnsicher = $derived(alle.filter(istUnsicher).length)
  const gewaehlt = $derived(alle.find((e) => e.el.id === auswahl) ?? null)
  const wert = (e: Eintrag) => e.b?.final_be ?? e.b?.ki_be ?? null
  const aufgabe = $derived(ewh?.aufgaben.find((a) => a.nr === gewaehlt?.nr) ?? null)
  const abschrift = $derived(daten?.abschriften.find((a) => a.aufgabe === gewaehlt?.nr) ?? null)
  const nichtZugeordnet = $derived(daten?.abschriften.find((a) => a.aufgabe === '') ?? null)
  const ki = $derived(daten?.ergebnis)
  const kIndex = $derived(klausuren.findIndex((k) => k.id === kid))
  const aufgabeEintraege = $derived(gewaehlt ? alle.filter((e) => e.nr === gewaehlt.nr) : [])
  const rand = $derived(stuecke(abschriftText, aufgabeEintraege.map((e) => ({ id: e.el.id, beleg: e.b?.beleg ?? '' }))))
  const eintrag = (id: string) => alle.find((e) => e.el.id === id)
  const anzahlPaneele = $derived([zeigeAbschrift, zeigeRand, zeigeEwh].filter(Boolean).length)
  const mitteSpalte = $derived(
    anzahlPaneele === 3 ? 'minmax(600px, 2.2fr)' : anzahlPaneele === 2 ? 'minmax(440px, 1.6fr)' : anzahlPaneele === 1 ? 'minmax(260px, 0.9fr)' : 'max-content',
  )
  /** Erwartungshorizont der gewählten Aufgabe als HTML (Lösung, sonst die Elemente). */
  const ewhHtml = $derived.by(() => {
    if (!aufgabe) return ''
    if (aufgabe.loesung.trim()) return mdZuHtml(aufgabe.loesung)
    return mdZuHtml(aufgabe.elemente.map((e) => `**${e.titel || e.id}** (${be(e.max_be)} BE)\n${e.text}`).join('\n\n'))
  })
  const kurz = (t: string) => (t.length > 28 ? t.slice(0, 26).trimEnd() + ' …' : t)
  const geaendert = (b: BewertungZeile | undefined) => !!b && b.final_be != null && b.ki_be != null && b.final_be !== b.ki_be

  function ansichtLaden() {
    try {
      const a = JSON.parse(localStorage.getItem('pruefen-ansicht') ?? '{}')
      if (typeof a.abschrift === 'boolean') zeigeAbschrift = a.abschrift
      if (typeof a.rand === 'boolean') zeigeRand = a.rand
      if (typeof a.ewh === 'boolean') zeigeEwh = a.ewh
      if (typeof a.scan === 'boolean') zeigeScan = a.scan
      if (typeof a.noten === 'boolean') zeigeNoten = a.noten
    } catch {
      /* egal */
    }
  }
  function umschalten(was: 'abschrift' | 'rand' | 'ewh' | 'scan' | 'noten') {
    if (was === 'abschrift') zeigeAbschrift = !zeigeAbschrift
    else if (was === 'rand') zeigeRand = !zeigeRand
    else if (was === 'scan') zeigeScan = !zeigeScan
    else if (was === 'noten') zeigeNoten = !zeigeNoten
    else zeigeEwh = !zeigeEwh
    try {
      localStorage.setItem(
        'pruefen-ansicht',
        JSON.stringify({ abschrift: zeigeAbschrift, rand: zeigeRand, ewh: zeigeEwh, scan: zeigeScan, noten: zeigeNoten }),
      )
    } catch {
      /* egal */
    }
  }

  // ---------- Vorläufiger Notenschnitt ----------

  const zahl = (x: number, stellen = 1) => x.toLocaleString('de-DE', { minimumFractionDigits: stellen, maximumFractionDigits: stellen })
  const schnittText = $derived.by(() => {
    if (!vorschau || vorschau.durchschnitt == null) return null
    return vorschau.stufe === 'oberstufe' ? `Ø ${zahl(vorschau.durchschnitt)} NP` : `Ø Note ${zahl(vorschau.durchschnitt)}`
  })
  /** Stufen unter 5 NP bzw. Noten 5 und 6. */
  const schlecht = (label: string) => (vorschau?.stufe === 'oberstufe' ? Number(label) < 5 : /^[56]/.test(label))
  const maxAnzahl = $derived(Math.max(1, ...(vorschau?.verteilung.map((s) => s.anzahl) ?? [1])))

  let vorschauTimer: ReturnType<typeof setTimeout> | undefined
  async function vorschauLaden() {
    if (!projekt) return
    void fortschrittLaden()
    try {
      vorschau = await api.notenvorschau(projekt.id)
    } catch {
      vorschau = null
    }
  }
  async function fortschrittLaden() {
    if (!projekt) return
    try {
      fortschritt = await api.pruefFortschritt(projekt.id)
    } catch {
      fortschritt = null
    }
  }
  const prozentVon = (a: number, b: number) => (b > 0 ? Math.round((a / b) * 100) : 0)
  /** Oberer Balken: aktuelle Aufgabe über alle Klausuren bzw. die aktuelle Klausur. */
  const balkenOben = $derived.by(() => {
    if (aufgabeFest) {
      const a = fortschritt?.je_aufgabe.find((x) => x.nr === aufgabeFest)
      if (!a || !fortschritt) return null
      const n = fortschritt.klausuren
      return {
        label: `Aufgabe ${aufgabeFest}`,
        text: `${a.erledigt} von ${n} ${n === 1 ? 'Klausur' : 'Klausuren'} fertig`,
        titel: `Aufgabe ${aufgabeFest} ist bei ${a.erledigt} von ${n} Klausuren vollständig bestätigt${a.angefangen ? `, bei ${a.angefangen} angefangen` : ''}.`,
        wert: a.erledigt,
        max: n,
        teil: a.angefangen,
      }
    }
    if (!ki) return null
    return {
      label: 'Diese Klausur',
      text: `${ki.bestaetigt} von ${ki.elemente} Elementen bestätigt`,
      titel: 'Bestätigte Bewertungselemente in der gewählten Klausur.',
      wert: ki.bestaetigt,
      max: ki.elemente,
      teil: 0,
    }
  })

  // Nach jeder Änderung (neue Prüfdaten) kurz danach neu berechnen
  $effect(() => {
    if (!daten) return
    clearTimeout(vorschauTimer)
    vorschauTimer = setTimeout(vorschauLaden, 300)
  })

  function schritteFuer(nr: string) {
    return daten?.schritte.filter((s) => s.aufgabe === nr && s.art !== 'abschreiben') ?? []
  }
  function aufgabeSumme(nr: string) {
    return alle.filter((e) => e.nr === nr).reduce((s, e) => s + (wert(e) ?? 0), 0)
  }

  // ---------- Laden ----------

  async function start() {
    if (!projekt) return
    laden = true
    try {
      ewh = await api.getEwh(projekt.id)
      klausuren = await api.klausuren(projekt.id)
      let gemerkt: string | null = null
      try {
        gemerkt = localStorage.getItem(`pruefen-${projekt.id}`)
      } catch {
        /* egal */
      }
      try {
        const f = localStorage.getItem(`pruefen-aufgabe-${projekt.id}`) ?? ''
        aufgabeFest = ewh?.aufgaben.some((a) => a.nr === f) ? f : ''
      } catch {
        /* egal */
      }
      const erste = klausuren.find((k) => k.status === 'vorkorrigiert' || k.status === 'in_pruefung') ?? klausuren[0]
      await waehle(klausuren.some((k) => k.id === gemerkt) ? gemerkt! : (erste?.id ?? null))
    } catch (e) {
      fehler = fehlertext(e)
    } finally {
      laden = false
    }
  }

  async function waehle(id: string | null) {
    await abschriftSichern()
    kid = id
    daten = null
    protokoll = null
    meldung = neuBewertet = null
    bearbeitet = {}
    abschriftNr = null
    if (!id || !projekt) return
    try {
      localStorage.setItem(`pruefen-${projekt.id}`, id)
    } catch {
      /* egal */
    }
    daten = await api.pruefdaten(projekt.id, id)
    seite = 0
    ersteAuswaehlen()
  }

  /** Erstes unbestätigtes Element (im gewählten Ausschnitt) auswählen. */
  function ersteAuswaehlen() {
    const pool = (nurUnsicher ? alle.filter(istUnsicher) : alle).filter((e) => !aufgabeFest || e.nr === aufgabeFest)
    const erstes = pool.find((e) => !e.b?.bestaetigt) ?? pool[0] ?? alle.find((e) => !aufgabeFest || e.nr === aufgabeFest) ?? alle[0]
    auswahl = erstes?.el.id ?? null
  }

  function uebernehmen(d: PruefDaten) {
    daten = d
    const k = klausuren.find((x) => x.id === d.klausur.id)
    if (k) k.status = d.klausur.status
  }

  onMount(() => {
    ansichtLaden()
    void start()
    window.addEventListener('keydown', taste)
  })
  onDestroy(() => {
    window.removeEventListener('keydown', taste)
    void abschriftSichern()
  })

  // ---------- Auswahl, Seite, Abschrift ----------

  $effect(() => {
    const nr = gewaehlt?.nr ?? null
    if (nr === abschriftNr) return
    void abschriftSichern().then(() => {
      abschriftNr = nr
      abschriftText = daten?.abschriften.find((a) => a.aufgabe === nr)?.text ?? ''
      abschriftGeaendert = false
      // zur ersten Seite der Antwort springen
      const n = daten?.abschriften.find((a) => a.aufgabe === nr)?.seiten[0]
      if (n && daten) {
        const quellen = [...new Set(daten.klausur.seiten.map((s) => s.quelle_seite))].sort((a, b) => a - b)
        const i = daten.klausur.seiten.findIndex((s) => s.quelle_seite === quellen[n - 1])
        if (i >= 0) seite = i
      }
    })
  })

  async function abschriftSichern() {
    if (!abschriftGeaendert || !projekt || !kid || abschriftNr == null) return
    const nr = abschriftNr
    abschriftGeaendert = false
    try {
      await api.abschriftSpeichern(projekt.id, kid, nr, abschriftText)
      const z = daten?.abschriften.find((a) => a.aufgabe === nr)
      if (z) z.text = abschriftText
      bearbeitet[nr] = true
    } catch (e) {
      fehler = fehlertext(e)
    }
  }

  async function neuBewerten() {
    if (!projekt || !kid || !gewaehlt) return
    await abschriftSichern()
    const nr = gewaehlt.nr
    neuBewertet = nr
    fehler = null
    try {
      uebernehmen(await api.aufgabeNeuBewerten(projekt.id, kid, nr))
      bearbeitet[nr] = false
      meldung = `Aufgabe ${nr} wurde neu bewertet. Bitte die Elemente erneut bestätigen.`
    } catch (e) {
      fehler = fehlertext(e)
    } finally {
      neuBewertet = null
    }
  }

  async function auswaehlen(id: string) {
    auswahl = id
    await tick()
    document.getElementById(`el-${id}`)?.scrollIntoView({ block: 'nearest' })
  }

  function weiter(d: number) {
    const i = imBlick.findIndex((e) => e.el.id === auswahl)
    const j = Math.min(imBlick.length - 1, Math.max(0, (i < 0 ? 0 : i + d)))
    if (imBlick[j]) void auswaehlen(imBlick[j].el.id)
  }

  function aufgabeFestSetzen(nr: string) {
    aufgabeFest = nr
    try {
      if (projekt) localStorage.setItem(`pruefen-aufgabe-${projekt.id}`, nr)
    } catch {
      /* egal */
    }
    ersteAuswaehlen()
  }

  async function halbeUmschalten(an: boolean) {
    if (!projekt) return
    fehler = null
    try {
      const m = await api.updateProject({ ...($state.snapshot(projekt) as ProjektMeta), halbe_be: an })
      const i = store.projekte.findIndex((p) => p.id === m.id)
      if (i >= 0) store.projekte[i] = m
      meldung = an
        ? 'Halbe BE sind jetzt erlaubt. Damit die KI auch halbe BE vorschlägt, die Aufgabe neu bewerten lassen.'
        : 'Nur noch ganze BE.'
    } catch (e) {
      fehler = fehlertext(e)
    }
  }

  async function stelleUebernehmen(st: UnklareStelle, wort: string) {
    if (!wort.trim() || freigegeben) return
    const neu = entziffern(abschriftText, st, wort)
    if (neu === abschriftText) return
    abschriftText = neu
    abschriftGeaendert = true
    await abschriftSichern()
    if (!unklareStellen(abschriftText).length) meldung = 'Alles entziffert. Jetzt „Diese Aufgabe neu bewerten“ klicken, damit die KI mit dem richtigen Text bewertet.'
  }

  async function kommentarSpeichern(e: Eintrag, text: string) {
    if (!projekt || !kid || freigegeben) return
    if (text.trim() === (e.b?.kommentar ?? '')) return
    try {
      uebernehmen(await api.kommentarSetzen(projekt.id, kid, e.el.id, text))
    } catch (err) {
      fehler = fehlertext(err)
    }
  }

  // ---------- BE setzen ----------

  async function setzen(e: Eintrag, wertNeu: number, bestaetigt: boolean) {
    if (!projekt || !kid || freigegeben) return
    fehler = null
    try {
      uebernehmen(await api.beSetzen(projekt.id, kid, e.el.id, wertNeu, bestaetigt))
      if (protokoll) protokoll = await api.protokoll(projekt.id, kid)
    } catch (err) {
      fehler = fehlertext(err)
    }
  }

  async function bestaetigen(e: Eintrag) {
    const w = wert(e)
    if (w == null) {
      fehler = `Für ${e.el.titel || e.el.id} gibt es noch keinen Wert. Bitte zuerst BE wählen.`
      return
    }
    await setzen(e, w, true)
    // zum nächsten unbestätigten Element
    const i = imBlick.findIndex((x) => x.el.id === e.el.id)
    const naechstes = [...imBlick.slice(i + 1), ...imBlick.slice(0, i)].find((x) => !x.b?.bestaetigt)
    if (naechstes) void auswaehlen(naechstes.el.id)
    else if (aufgabeFest && kIndex < klausuren.length - 1) {
      // Aufgabenweise: diese Aufgabe ist hier fertig, weiter zum nächsten Schüler
      const naechsteK = klausuren[kIndex + 1]
      await waehle(naechsteK.id)
      meldung = `Aufgabe ${aufgabeFest} fertig. Weiter mit ${naechsteK.bezeichnung}.`
    } else if (aufgabeFest) {
      meldung = `Aufgabe ${aufgabeFest} ist bei allen Klausuren durch.`
    }
  }

  /** BE direkt in der Randspalte eintippen („2“, „1,5“). */
  async function beEintippen(e: Eintrag, feld: HTMLInputElement) {
    const alt = wert(e)
    const zuruck = () => (feld.value = alt == null ? '' : be(alt))
    const v = beLesen(feld.value)
    if (v == null) return zuruck()
    const schritt = halbe ? 0.5 : 1
    if (v < 0 || v > e.el.max_be + 1e-9 || Math.abs(v / schritt - Math.round(v / schritt)) > 1e-9) {
      fehler = `${e.el.titel || e.el.id}: erlaubt sind 0 bis ${be(e.el.max_be)} BE${halbe ? ' in halben Schritten' : ', nur ganze BE'}.`
      return zuruck()
    }
    auswahl = e.el.id
    if (v !== alt) await setzen(e, v, false)
  }

  async function aufheben(e: Eintrag) {
    if (!projekt || !kid) return
    uebernehmen(await api.bestaetigungAufheben(projekt.id, kid, e.el.id))
  }

  async function aufgabeBestaetigen(nr: string) {
    for (const e of alle.filter((x) => x.nr === nr && !x.b?.bestaetigt)) {
      const w = wert(e)
      if (w != null) await setzen(e, w, true)
    }
  }

  function stufen(max: number): number[] {
    const s = halbe ? 0.5 : 1
    const l: number[] = []
    for (let v = 0; v <= max + 1e-9; v += s) l.push(Math.round(v * 2) / 2)
    return l
  }

  function taste(ev: KeyboardEvent) {
    const t = ev.target as HTMLElement | null
    if (t && (t.tagName === 'TEXTAREA' || t.tagName === 'INPUT' || t.tagName === 'SELECT' || t.isContentEditable)) return
    if (ev.ctrlKey || ev.metaKey || ev.altKey) return
    const e = gewaehlt
    if (ev.key === 'j' || ev.key === 'J') {
      weiter(1)
    } else if (ev.key === 'k' || ev.key === 'K') {
      weiter(-1)
    } else if (ev.key === 'Enter' && e) {
      void bestaetigen(e)
    } else if (/^[0-9]$/.test(ev.key) && e) {
      const v = Number(ev.key)
      if (v <= e.el.max_be) void setzen(e, v, false)
      else fehler = `Höchstens ${be(e.el.max_be)} BE für dieses Element.`
    } else if ((ev.key === ',' || ev.key === '.') && e && halbe) {
      const v = Math.floor(wert(e) ?? 0) + 0.5
      if (v <= e.el.max_be) void setzen(e, v, false)
    } else {
      return
    }
    ev.preventDefault()
  }

  // ---------- Freigabe ----------

  async function freigeben() {
    if (!projekt || !kid) return
    fehler = null
    try {
      uebernehmen(await api.freigeben(projekt.id, kid))
      meldung = 'Freigegeben. Diese Klausur erscheint jetzt in den Exporten.'
    } catch (e) {
      fehler = fehlertext(e)
    }
  }
  let bogenOeffnet = $state(false)
  async function bogenOeffnen() {
    if (!projekt || !kid) return
    fehler = null
    bogenOeffnet = true
    try {
      const r = await api.korrekturbogenOeffnen(projekt.id, kid)
      meldung = `Der Korrekturbogen ist in Word geöffnet. Dort können Sie ihn drucken oder speichern.${r.hinweis ? ' ' + r.hinweis : ''}`
    } catch (e) {
      fehler = fehlertext(e)
    } finally {
      bogenOeffnet = false
    }
  }

  let alleLaeuft = $state(false)
  async function alleFreigeben() {
    if (!projekt) return
    fehler = null
    alleLaeuft = true
    try {
      const r = await api.alleFreigeben(projekt.id)
      klausuren = await api.klausuren(projekt.id)
      if (kid) uebernehmen(await api.pruefdaten(projekt.id, kid))
      void fortschrittLaden()
      const teile = [r.freigegeben === 1 ? '1 Klausur freigegeben.' : `${r.freigegeben} Klausuren freigegeben.`]
      if (r.offen.length)
        teile.push(
          `Noch nicht vollständig bestätigt und deshalb nicht freigegeben: ${r.offen.join(', ')}.`,
        )
      else teile.push('Alle Klausuren sind jetzt freigegeben und erscheinen in den Exporten.')
      meldung = teile.join(' ')
    } catch (e) {
      fehler = fehlertext(e)
    } finally {
      alleLaeuft = false
    }
  }

  async function zuruecknehmen() {
    if (!projekt || !kid) return
    uebernehmen(await api.freigabeZuruecknehmen(projekt.id, kid))
    meldung = null
  }

  async function protokollUmschalten() {
    if (!projekt || !kid) return
    protokoll = protokoll ? null : await api.protokoll(projekt.id, kid)
  }
  const titel = (id: string) => alle.find((e) => e.el.id === id)?.el.titel ?? id
</script>

{#snippet marke(e: Eintrag)}
  <span
    class="marke"
    class:keinbe={wert(e) == null}
    class:geaendert={geaendert(e.b)}
    class:ok={e.b?.bestaetigt}
    class:aktiv={e.el.id === auswahl || e.el.id === hover}
    role="button"
    tabindex="-1"
    title="{e.el.titel || e.el.id}{e.b?.begruendung ? ' – ' + e.b.begruendung : ''}"
    onclick={() => auswaehlen(e.el.id)}
    onkeydown={(ev) => ev.key === ' ' && auswaehlen(e.el.id)}
    onmouseenter={() => (hover = e.el.id)}
    onmouseleave={() => (hover = null)}
  >
    <span class="mtitel">{kurz(e.el.titel || e.el.id)}</span>
    <input
      class="beein"
      type="text"
      inputmode="decimal"
      value={wert(e) == null ? '' : be(wert(e))}
      placeholder="?"
      disabled={freigegeben}
      aria-label="BE für {e.el.titel || e.el.id}"
      onclick={(ev) => ev.stopPropagation()}
      onfocus={() => (auswahl = e.el.id)}
      onkeydown={(ev) => ev.key === 'Enter' && ev.currentTarget.blur()}
      onchange={(ev) => beEintippen(e, ev.currentTarget)}
    />
    <span class="mmax">/ {be(e.el.max_be)}</span>
    {#if geaendert(e.b)}<span class="mki">KI {be(e.b?.ki_be)}</span>{/if}
    {#if e.b?.kommentar}<span class="mkom" title="Randbemerkung: {e.b.kommentar}">✎</span>{/if}
    {#if e.b?.bestaetigt}<span class="mok">✓</span>{/if}
  </span>
{/snippet}

{#if !projekt}
  <h1>Prüfen</h1>
  <div class="karte grau"><p>Bitte zuerst unter „Projekte“ ein Projekt anlegen oder öffnen.</p></div>
{:else if laden}
  <h1>Prüfen</h1>
  <p class="hinweis">Lade …</p>
{:else if !ewh}
  <h1>Prüfen</h1>
  <div class="warnung">Es fehlt noch der Erwartungshorizont.</div>
{:else if !klausuren.length}
  <h1>Prüfen</h1>
  <div class="karte grau"><p>Noch keine Klausuren. Erst unter „Scans“ importieren und unter „Verarbeitung“ vorkorrigieren lassen.</p></div>
{:else}
  <div class="pruefen">
    <header class="kopf">
      <div class="zeile wahl">
        <button onclick={() => waehle(klausuren[kIndex - 1]?.id ?? null)} disabled={kIndex <= 0} aria-label="vorige Klausur">◀</button>
        <select value={kid} onchange={(e) => waehle(e.currentTarget.value)} aria-label="Klausur">
          {#each klausuren as k (k.id)}<option value={k.id}>{k.bezeichnung} ({STATUS[k.status]})</option>{/each}
        </select>
        <button onclick={() => waehle(klausuren[kIndex + 1]?.id ?? null)} disabled={kIndex >= klausuren.length - 1} aria-label="nächste Klausur">▶</button>
        {#if daten}<span class="status {daten.klausur.status}">{STATUS[daten.klausur.status]}</span>{/if}
        {#if vorschau}
          <button
            class="schalter schnitt"
            class:an={zeigeNoten}
            aria-pressed={zeigeNoten}
            onclick={() => umschalten('noten')}
            title="Vorläufiger Notenschnitt aller Klausuren aus den KI-Vorschlägen und Ihren BE"
          >
            {zeigeNoten ? '▾' : '▸'} Notenschnitt{#if schnittText}: <strong>{schnittText}</strong> <span class="hinweis">vorläufig</span>{/if}
          </button>
        {/if}
      </div>
      {#if ki}
        <div class="ergebnis">
          <strong>{be(ki.summe)} / {be(ki.gesamt)} BE</strong>
          <span>{ki.prozent.toLocaleString('de-DE', { maximumFractionDigits: 1 })} %</span>
          <strong>{ewh.stufe === 'oberstufe' ? `${ki.punkte ?? '–'} NP` : `Note ${ki.note ?? '–'}`}</strong>
          {#if !balkenOben}<span class="hinweis">{ki.bestaetigt} von {ki.elemente} bestätigt</span>{/if}
        </div>
      {/if}
      {#if fortschritt && fortschritt.gesamt > 0}
        <div class="fortschritt" aria-label="Korrekturfortschritt">
          {#if balkenOben}
            <div class="fbalken" title={balkenOben.titel}>
              <span class="flabel">{balkenOben.label}</span>
              <div class="fspur" role="progressbar" aria-valuemin="0" aria-valuemax={balkenOben.max} aria-valuenow={balkenOben.wert} aria-label={balkenOben.label}>
                <div class="fteil" style="width: {prozentVon(balkenOben.wert + balkenOben.teil, balkenOben.max)}%"></div>
                <div class="ffuell" class:fertig={balkenOben.wert >= balkenOben.max} style="width: {prozentVon(balkenOben.wert, balkenOben.max)}%"></div>
              </div>
              <span class="fwert">{balkenOben.text} · <strong>{prozentVon(balkenOben.wert, balkenOben.max)} %</strong>{#if balkenOben.max > 0 && balkenOben.wert >= balkenOben.max} ✓{/if}</span>
            </div>
          {/if}
          <div
            class="fbalken"
            title="Aufgaben, die bei allen Klausuren vollständig bestätigt sind ({fortschritt.klausuren} Klausuren × {fortschritt.je_aufgabe.length} Aufgaben). Bestätigte Elemente: {fortschritt.elemente_bestaetigt} von {fortschritt.elemente_gesamt}. Freigegeben: {fortschritt.freigegeben} von {fortschritt.klausuren} Klausuren."
          >
            <span class="flabel">Gesamt</span>
            <div class="fspur" role="progressbar" aria-valuemin="0" aria-valuemax={fortschritt.gesamt} aria-valuenow={fortschritt.erledigt} aria-label="Gesamt">
              <div class="ffuell" class:fertig={fortschritt.erledigt >= fortschritt.gesamt} style="width: {prozentVon(fortschritt.erledigt, fortschritt.gesamt)}%"></div>
            </div>
            <span class="fwert">{fortschritt.erledigt} von {fortschritt.gesamt} Aufgaben erledigt · <strong>{prozentVon(fortschritt.erledigt, fortschritt.gesamt)} %</strong>{#if fortschritt.freigegeben}{" · "}{fortschritt.freigegeben} von {fortschritt.klausuren} freigegeben{/if}</span>
          </div>
        </div>
      {/if}
      <div class="zeile">
        <label class="zeile filter" title="Aufgabenweise: alle Schüler bei einer Aufgabe nacheinander">
          Korrigieren:
          <select value={aufgabeFest} onchange={(e) => aufgabeFestSetzen(e.currentTarget.value)} aria-label="Korrigieren nach">
            <option value="">ganze Klausur</option>
            {#each ewh.aufgaben as a (a.nr)}<option value={a.nr}>nur Aufgabe {a.nr} (alle Schüler)</option>{/each}
          </select>
        </label>
        <label class="zeile filter"><input type="checkbox" bind:checked={nurUnsicher} /> nur Unsicheres ({anzahlUnsicher})</label>
        <label class="zeile filter" title="Halbe BE für dieses Projekt erlauben"><input type="checkbox" checked={halbe} disabled={freigegeben} onchange={(e) => halbeUmschalten(e.currentTarget.checked)} /> halbe BE</label>
        {#if freigegeben}
          <button class="primaer" onclick={bogenOeffnen} disabled={bogenOeffnet} title="Korrekturbogen dieser Klausur in Word öffnen (zum Drucken)">
            {bogenOeffnet ? 'Erstellt …' : 'Korrekturbogen öffnen'}
          </button>
          <button onclick={zuruecknehmen}>Freigabe zurücknehmen</button>
        {:else}
          <button class="primaer" onclick={freigeben} disabled={!ki || ki.bestaetigt < ki.elemente} title={ki && ki.bestaetigt < ki.elemente ? 'Erst alle Elemente bestätigen' : ''}>Freigeben</button>
        {/if}
        <button
          onclick={alleFreigeben}
          disabled={alleLaeuft || (fortschritt != null && fortschritt.freigegeben >= fortschritt.klausuren)}
          title="Gibt alle Klausuren frei, bei denen alle Elemente bestätigt sind. Klausuren mit offenen Elementen bleiben, wie sie sind."
        >{alleLaeuft ? 'Gibt frei …' : 'Alle freigeben'}</button>
      </div>
    </header>

    {#if zeigeNoten && vorschau}
      <section class="karte noten" aria-label="Vorläufiger Notenschnitt">
        <div class="noten-kopf">
          {#if schnittText && vorschau.durchschnitt_prozent != null}
            <div class="schnitt-zahl">{schnittText}</div>
            <div>{zahl(vorschau.durchschnitt_prozent)} % der BE im Schnitt · {vorschau.anzahl} {vorschau.anzahl === 1 ? 'Klausur' : 'Klausuren'}</div>
            {#if vorschau.schlecht_prozent != null}
              <div class:rot={vorschau.ueber_warnschwelle}>
                {vorschau.stufe === 'oberstufe' ? 'Unter 5 NP' : 'Noten 5 und 6'}: {vorschau.schlecht_anzahl} ({zahl(vorschau.schlecht_prozent, 0)} %){#if vorschau.ueber_warnschwelle}, über der Warnschwelle von {zahl(vorschau.warnschwelle ?? 0, 0)} %{/if}
              </div>
            {/if}
          {:else}
            <div>Noch keine Klausur vollständig bewertet.</div>
          {/if}
          <p class="hinweis">
            Vorläufig: KI-Vorschläge, wo Sie noch nichts geändert haben, sonst Ihre BE.{#if vorschau.freigegeben}{' '}Davon {vorschau.freigegeben} schon freigegeben.{/if}{#if vorschau.offen}{' '}{vorschau.offen} {vorschau.offen === 1 ? 'Klausur ist' : 'Klausuren sind'} noch nicht vollständig bewertet und nicht mitgezählt.{/if}
          </p>
        </div>

        {#if vorschau.anzahl}
          <div class="verteilung">
            <h3>Notenverteilung</h3>
            <div class="saeulen" role="img" aria-label="Notenverteilung: {vorschau.verteilung.filter((s) => s.anzahl).map((s) => `${s.label}: ${s.anzahl}`).join(', ')}">
              {#each vorschau.verteilung as st (st.label)}
                <div class="saeule" title="{vorschau.stufe === 'oberstufe' ? `${st.label} NP` : `Note ${st.label}`}: {st.anzahl} {st.anzahl === 1 ? 'Klausur' : 'Klausuren'}">
                  <span class="anz">{st.anzahl || ''}</span>
                  <div class="balken-s" class:schlecht={schlecht(st.label)} style="height: {(st.anzahl / maxAnzahl) * 100}%"></div>
                  <span class="lbl">{st.label}</span>
                </div>
              {/each}
            </div>
            <p class="hinweis legende"><span class="punkt schlecht"></span> {vorschau.stufe === 'oberstufe' ? 'unter 5 NP' : 'Noten 5 und 6'}</p>
          </div>

          <div class="quoten">
            <h3>Lösungsquote je Aufgabe</h3>
            {#each vorschau.je_aufgabe as q (q.name)}
              <div class="quote" title="{q.name}: {be(Math.round(q.erreicht * 10) / 10)} von {be(q.moeglich)} BE">
                <span class="qname">{q.name.replace('Aufgabe ', '')}{#if q.zusatz}<span class="qafb"> · {q.zusatz}</span>{/if}</span>
                <div class="qbalken"><div style="width: {q.quote}%"></div></div>
                <span class="qwert">{zahl(q.quote, 0)} %</span>
              </div>
            {/each}
          </div>
        {/if}

        <details class="alle-klausuren">
          <summary>Alle Klausuren als Liste</summary>
          <table class="tabelle-k">
            <thead><tr><th>Klausur</th><th class="r">BE</th><th class="r">%</th><th class="r">{vorschau.stufe === 'oberstufe' ? 'NP' : 'Note'}</th><th>Status</th></tr></thead>
            <tbody>
              {#each vorschau.zeilen as z (z.id)}
                <tr class:aktiv={z.id === kid}>
                  <td><button class="leise" onclick={() => waehle(z.id)}>{z.bezeichnung}</button></td>
                  <td class="r">{z.vollstaendig ? be(Math.round(z.summe * 10) / 10) : '–'}</td>
                  <td class="r">{z.vollstaendig ? zahl(z.prozent, 0) : '–'}</td>
                  <td class="r">{z.vollstaendig ? (vorschau.stufe === 'oberstufe' ? (z.punkte ?? '–') : (z.note ?? '–')) : '–'}</td>
                  <td>{z.vollstaendig ? STATUS[z.status] : 'noch nicht bewertet'}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </details>
      </section>
    {/if}

    {#if fehler}<div class="warnung" role="alert">{fehler} <button class="leise" onclick={() => (fehler = null)}>ausblenden</button></div>{/if}
    {#if meldung}<div class="karte grau meldung">{meldung}{#if freigegeben && kIndex < klausuren.length - 1} <button class="leise" onclick={() => waehle(klausuren[kIndex + 1].id)}>nächste Klausur</button>{/if}</div>{/if}

    {#if daten}
      <div class="spalten" style="grid-template-columns: {zeigeScan ? 'minmax(300px, 1.15fr) ' : ''}{mitteSpalte} minmax(320px, 1fr)">
        <!-- links: Seitenbild (ein-/ausblendbar) -->
        {#if zeigeScan}
          <section class="spalte bild">
            <Seitenansicht projektId={projekt.id} seiten={daten.klausur.seiten} bind:aktiv={seite} />
          </section>
        {/if}

        <!-- Mitte: Abschrift und Randspalte, beide ein-/ausblendbar -->
        <section class="spalte mitte">
          <div class="zeile zwischen umschalter">
            {#if gewaehlt && aufgabe}<h2>Aufgabe {aufgabe.nr}</h2>{/if}
            <div class="zeile">
              <button class="schalter" class:an={zeigeScan} aria-pressed={zeigeScan} onclick={() => umschalten('scan')} title="Originalscan ein- oder ausblenden">
                {zeigeScan ? '▾' : '▸'} Scan
              </button>
              <button class="schalter" class:an={zeigeAbschrift} aria-pressed={zeigeAbschrift} onclick={() => umschalten('abschrift')} title="Abschrift ein- oder ausblenden">
                {zeigeAbschrift ? '▾' : '▸'} Abschrift
              </button>
              <button class="schalter" class:an={zeigeRand} aria-pressed={zeigeRand} onclick={() => umschalten('rand')} title="Text mit den BE der KI ein- oder ausblenden">
                {zeigeRand ? '▾' : '▸'} BE im Text
              </button>
              <button class="schalter" class:an={zeigeEwh} aria-pressed={zeigeEwh} onclick={() => umschalten('ewh')} title="Erwartungshorizont zur gewählten Aufgabe ein- oder ausblenden">
                {zeigeEwh ? '▾' : '▸'} Erwartungshorizont
              </button>
            </div>
          </div>
          {#if gewaehlt && aufgabe}
            {#if anzahlPaneele}
              <details class="aufgabentext">
                <summary>Aufgabentext</summary>
                <p>{aufgabe.text}</p>
              </details>
            {/if}
            <div class="paneele" style="grid-template-columns: repeat({Math.max(1, anzahlPaneele)}, minmax(0, 1fr))">
              {#if zeigeAbschrift}
                <div class="paneel">
                  <div class="zeile zwischen">
                    <h3>Abschrift</h3>
                    {#if abschrift && abschrift.text !== abschrift.ki_text}<span class="hinweis">von Ihnen geändert</span>{/if}
                  </div>
                  <textarea
                    bind:value={abschriftText}
                    oninput={() => (abschriftGeaendert = true)}
                    onblur={abschriftSichern}
                    disabled={freigegeben}
                    aria-label="Abschrift Aufgabe {aufgabe.nr}"
                    placeholder="Keine Antwort abgeschrieben."
                  ></textarea>
                </div>
              {/if}
              {#if zeigeRand}
                <div class="paneel">
                  <div class="zeile zwischen">
                    <h3>BE im Text</h3>
                    <span class="hinweis">BE eintippen, Enter übernimmt</span>
                  </div>
                  <div class="randtext" aria-label="Abschrift mit BE der KI">
                    {#if abschriftText.trim()}
                      {#each rand.stuecke as st, i (i)}
                        {#if st.art === 'text'}
                          <span class:fund={st.markiert} class:aktiv={st.ids.includes(auswahl ?? '') || st.ids.includes(hover ?? '')}>{st.text}</span>
                        {:else}
                          {@const e = eintrag(st.id)}
                          {#if e}{@render marke(e)}{/if}
                        {/if}
                      {/each}
                    {:else}
                      <span class="hinweis">Keine Antwort abgeschrieben.</span>
                    {/if}
                  </div>
                  {#if rand.ohne.length}
                    <div class="ohne">
                      <span class="hinweis">Ohne Textstelle:</span>
                      {#each rand.ohne as id (id)}
                        {@const e = eintrag(id)}
                        {#if e}{@render marke(e)}{/if}
                      {/each}
                    </div>
                  {/if}
                </div>
              {/if}
              {#if zeigeEwh}
                <div class="paneel">
                  <div class="zeile zwischen">
                    <h3>Erwartungshorizont {aufgabe.nr}</h3>
                    <span class="hinweis">{be(aufgabe.max_be)} BE</span>
                  </div>
                  <div class="ewhtext" aria-label="Erwartungshorizont Aufgabe {aufgabe.nr}">
                    <!-- eigener Inhalt, in mdZuHtml escaped -->
                    {@html ewhHtml}
                    {#if gewaehlt && aufgabe.loesung.trim()}
                      <div class="ewhelement">
                        <strong>Gewählt: {gewaehlt.el.titel || gewaehlt.el.id} (max. {be(gewaehlt.el.max_be)} BE)</strong>
                        {#if gewaehlt.el.text.trim()}{@html mdZuHtml(gewaehlt.el.text)}{/if}
                      </div>
                    {/if}
                  </div>
                </div>
              {/if}
            </div>
            {#if stellen.length}
              <details class="entziffern" open>
                <summary>Unklare Stellen ({stellen.length}): bitte im Scan nachsehen und entziffern</summary>
                {#each stellen as st, i (`${st.start}-${st.marke}`)}
                  <div class="stelle">
                    <span class="kontext">{st.davor}<mark>{st.marke}</mark>{st.danach}</span>
                    <span class="zeile eingabe">
                      <input
                        id="entz-{i}"
                        type="text"
                        placeholder={st.vermutung || 'Wort eingeben'}
                        disabled={freigegeben}
                        aria-label="Entziffertes Wort für {st.marke}"
                        onkeydown={(ev) => ev.key === 'Enter' && stelleUebernehmen(st, ev.currentTarget.value)}
                      />
                      <button disabled={freigegeben} onclick={() => stelleUebernehmen(st, (document.getElementById(`entz-${i}`) as HTMLInputElement | null)?.value ?? '')}>übernehmen</button>
                      {#if st.vermutung}
                        <button class="leise" disabled={freigegeben} title="Die Vermutung der KI stimmt" onclick={() => stelleUebernehmen(st, st.vermutung)}>„{st.vermutung}“ stimmt</button>
                      {/if}
                    </span>
                  </div>
                {/each}
              </details>
            {/if}
            <div class="zeile">
              <button class:primaer={bearbeitet[aufgabe.nr] || abschriftGeaendert} onclick={neuBewerten} disabled={!!neuBewertet || freigegeben}>
                {neuBewertet === aufgabe.nr ? 'Bewertet neu …' : 'Diese Aufgabe neu bewerten'}
              </button>
              {#if bearbeitet[aufgabe.nr]}<span class="hinweis">Abschrift geändert. Neu bewerten setzt die Bestätigungen dieser Aufgabe zurück.</span>{/if}
            </div>
            {#if nichtZugeordnet && anzahlPaneele}
              <details class="nz">
                <summary>Nicht zugeordneter Text</summary>
                <pre>{nichtZugeordnet.text}</pre>
              </details>
            {/if}
          {:else}
            <p class="hinweis">Element rechts auswählen.</p>
          {/if}
        </section>

        <!-- rechts: Bewertungselemente -->
        <section class="spalte rechts">
          <p class="hinweis tasten">J/K: nächstes/voriges · 0–9: BE{halbe ? ' · Komma: +0,5' : ''} · Enter: bestätigen</p>
          {#each ewh.aufgaben as a (a.nr)}
            {@const eintraege = imBlick.filter((e) => e.nr === a.nr)}
            {#if eintraege.length}
              <div class="aufgabe">
                <div class="zeile zwischen akopf">
                  <h3>Aufgabe {a.nr}</h3>
                  <span>{be(aufgabeSumme(a.nr))} / {be(a.max_be)} BE</span>
                </div>
                {#each schritteFuer(a.nr) as s (s.art)}
                  {#if s.fehler}<div class="warnung klein">{s.art === 'zweitmeinung' ? 'Zweitmeinung' : 'Bewertung'}: {s.fehler}</div>{/if}
                  {#if s.hinweis && s.art === 'bewerten'}<div class="hinweisbox">{s.hinweis}</div>{/if}
                {/each}
                {#each eintraege as e (e.el.id)}
                  <div
                    id="el-{e.el.id}"
                    class="element"
                    class:gewaehlt={e.el.id === auswahl}
                    class:ok={e.b?.bestaetigt}
                    class:unsicher={istUnsicher(e)}
                    role="button"
                    tabindex="0"
                    onclick={() => (auswahl = e.el.id)}
                    onkeydown={(ev) => ev.key === ' ' && (auswahl = e.el.id)}
                  >
                    <div class="zeile zwischen">
                      <strong>{e.el.titel || e.el.id}{e.el.art === 'raster' ? ' (Raster)' : ''}</strong>
                      <span class="hinweis">max. {be(e.el.max_be)}</span>
                    </div>
                    {#if e.b?.ki_be != null}
                      <div class="ki">
                        KI: <strong>{be(e.b.ki_be)}</strong>
                        <span class="sicher {e.b.sicherheit}">{e.b.sicherheit}</span>
                        {#if e.b.unsicher}<span class="sicher niedrig">hängt an unsicherer Stelle</span>{/if}
                        {#if istFolgefehler(e.b.begruendung)}<span class="sicher folge" title="Der Fehler stammt aus einem früheren Schritt und wurde nur einmal abgezogen">Folgefehler</span>{/if}
                        {#if e.b.zweit_be != null}
                          <span class:abw={abweichung(e.b)}>· Zweitmeinung: {be(e.b.zweit_be)}</span>
                        {/if}
                      </div>
                      {#if e.b.begruendung}<p class="begr">{e.b.begruendung}</p>{/if}
                      {#if e.b.beleg}<p class="beleg">„{e.b.beleg}“</p>{/if}
                      {#if abweichung(e.b) && e.b.zweit_begruendung}<p class="begr abw">Zweitmeinung: {e.b.zweit_begruendung}</p>{/if}
                    {:else}
                      <p class="hinweis">Kein KI-Vorschlag. Bitte selbst bewerten.</p>
                    {/if}
                    {#if e.el.id === auswahl || e.b?.kommentar}
                      <input
                        class="kommentar"
                        id="kom-{e.el.id}"
                        type="text"
                        placeholder="Randbemerkung (kommt in Korrekturbogen und Feedback)"
                        value={e.b?.kommentar ?? ''}
                        disabled={freigegeben}
                        aria-label="Randbemerkung zu {e.el.titel || e.el.id}"
                        onclick={(ev) => ev.stopPropagation()}
                        onkeydown={(ev) => ev.key === 'Enter' && ev.currentTarget.blur()}
                        onchange={(ev) => kommentarSpeichern(e, ev.currentTarget.value)}
                      />
                    {/if}
                    <div class="zeile wahlbe">
                      {#each stufen(e.el.max_be) as v (v)}
                        <button
                          class="bew"
                          class:aktiv={wert(e) === v}
                          class:final={e.b?.final_be === v}
                          disabled={freigegeben}
                          onclick={(ev) => { ev.stopPropagation(); auswahl = e.el.id; void setzen(e, v, false) }}
                        >{be(v)}</button>
                      {/each}
                      <span class="luecke"></span>
                      {#if e.b?.bestaetigt}
                        <span class="okmarke">✓ bestätigt</span>
                        {#if !freigegeben}<button class="leise" onclick={(ev) => { ev.stopPropagation(); void aufheben(e) }}>aufheben</button>{/if}
                      {:else}
                        <button class="primaer" disabled={freigegeben || wert(e) == null} onclick={(ev) => { ev.stopPropagation(); auswahl = e.el.id; void bestaetigen(e) }}>✓ bestätigen</button>
                      {/if}
                    </div>
                  </div>
                {/each}
                {#if !freigegeben && eintraege.some((e) => !e.b?.bestaetigt && wert(e) != null)}
                  <button class="leise" onclick={() => aufgabeBestaetigen(a.nr)}>alle in Aufgabe {a.nr} bestätigen</button>
                {/if}
              </div>
            {/if}
          {/each}
          {#if nurUnsicher && !sichtbar.length}<p class="hinweis">Nichts Unsicheres in dieser Klausur.</p>{/if}

          <button class="leise" onclick={protokollUmschalten}>{protokoll ? 'Änderungsprotokoll ausblenden' : 'Änderungsprotokoll anzeigen'}</button>
          {#if protokoll}
            {#if protokoll.length}
              <table class="protokoll">
                <thead><tr><th>Element</th><th>KI</th><th>vorher</th><th>neu</th><th></th></tr></thead>
                <tbody>
                  {#each protokoll as p, i (i)}
                    <tr><td>{titel(p.element_id)}</td><td>{be(p.ki_be)}</td><td>{be(p.vorher)}</td><td>{be(p.nachher)}</td><td>{p.bestaetigt ? '✓' : ''}</td></tr>
                  {/each}
                </tbody>
              </table>
            {:else}
              <p class="hinweis">Noch keine Änderungen.</p>
            {/if}
          {/if}
        </section>
      </div>
    {/if}
  </div>
{/if}

<style>
  .pruefen { display: flex; flex-direction: column; height: calc(100vh - 44px); min-height: 480px; }
  .kopf { display: flex; justify-content: space-between; align-items: center; gap: 12px; flex-wrap: wrap; padding-bottom: 10px; border-bottom: 1px solid var(--schwarz); margin-bottom: 10px; }
  .wahl select { min-width: 220px; }
  .status { font-size: 12px; border: 1px solid var(--schwarz); border-radius: 10px; padding: 1px 8px; }
  .status.freigegeben { background: var(--schwarz); color: var(--weiss); }
  .ergebnis { display: flex; gap: 14px; align-items: baseline; font-size: 15px; }
  .filter { gap: 6px; }
  .fortschritt { flex-basis: 100%; display: flex; gap: 10px 28px; flex-wrap: wrap; font-size: 13px; }
  .fbalken { flex: 1 1 340px; display: grid; grid-template-columns: 96px minmax(120px, 1fr) auto; align-items: center; gap: 10px; }
  .flabel { font-weight: 600; white-space: nowrap; }
  .fspur { position: relative; height: 10px; background: var(--grau-2); border-radius: 5px; overflow: hidden; }
  .ffuell, .fteil { position: absolute; inset: 0 auto 0 0; border-radius: 5px; transition: width 0.3s ease; }
  .ffuell { background: var(--schwarz); }
  .fteil { background: var(--grau-3); }
  .ffuell.fertig { background: var(--akzent); }
  .fwert { white-space: nowrap; color: var(--grau-4); }
  .fwert strong { color: var(--schwarz); }
  .meldung { margin-bottom: 8px; }
  .zwischen { justify-content: space-between; }
  .spalten { flex: 1; min-height: 0; display: grid; gap: 14px; }
  .spalte { min-height: 0; overflow: auto; }
  .bild { overflow: hidden; display: flex; flex-direction: column; }
  .mitte { display: flex; flex-direction: column; gap: 8px; }
  .mitte h2 { margin: 0; }
  .mitte h3 { margin: 0; font-size: 14px; }
  .umschalter { flex-wrap: wrap; gap: 6px; }
  .schalter { font-size: 12px; padding: 2px 8px; }
  .schalter.an { background: var(--schwarz); color: var(--weiss); }
  .schalter.schnitt { font-size: 13px; padding: 3px 10px; }
  .schalter.schnitt.an .hinweis { color: var(--grau-2); }

  /* Vorläufiger Notenschnitt */
  .noten { display: grid; grid-template-columns: minmax(220px, 1fr) minmax(320px, 1.6fr) minmax(220px, 1fr); gap: 18px; margin-bottom: 10px; align-items: start; }
  .noten h3 { font-size: 13px; margin: 0 0 6px; }
  .noten-kopf { display: flex; flex-direction: column; gap: 3px; font-size: 13px; }
  .schnitt-zahl { font-size: 22px; font-weight: 700; }
  .noten .rot { color: var(--akzent); font-weight: 600; }
  .saeulen { display: flex; align-items: flex-end; gap: 2px; height: 110px; }
  .saeule { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: flex-end; height: 100%; min-width: 0; }
  .saeule .anz { font-size: 11px; height: 14px; line-height: 14px; }
  .balken-s { width: 100%; max-width: 26px; background: var(--schwarz); border-radius: 4px 4px 0 0; min-height: 0; }
  .balken-s.schlecht { background: var(--akzent); }
  .saeule .lbl { font-size: 11px; margin-top: 3px; border-top: 1px solid var(--grau-2); width: 100%; text-align: center; padding-top: 2px; }
  .legende { margin: 6px 0 0; display: flex; align-items: center; gap: 5px; font-size: 12px; }
  .punkt { display: inline-block; width: 10px; height: 10px; border-radius: 2px; }
  .punkt.schlecht { background: var(--akzent); }
  .quoten { display: flex; flex-direction: column; gap: 4px; font-size: 12px; }
  .quote { display: grid; grid-template-columns: minmax(34px, max-content) 1fr 42px; align-items: center; gap: 6px; }
  .qname { white-space: nowrap; }
  .qafb { color: var(--grau-4); }
  .qbalken { height: 8px; background: var(--grau-2); border-radius: 4px; overflow: hidden; }
  .qbalken div { height: 100%; background: var(--schwarz); border-radius: 4px; }
  .qwert { text-align: right; }
  .alle-klausuren { grid-column: 1 / -1; font-size: 13px; }
  .alle-klausuren summary { cursor: pointer; }
  .tabelle-k { width: 100%; border-collapse: collapse; margin-top: 6px; }
  .tabelle-k th, .tabelle-k td { text-align: left; padding: 3px 6px; border-bottom: 1px solid var(--grau-2); }
  .tabelle-k th { background: var(--grau-2); }
  .tabelle-k .r { text-align: right; }
  .tabelle-k tr.aktiv td { background: var(--grau-1); font-weight: 600; }
  /* nie kleiner als Überschrift + Textfeld, sonst schiebt sich der Inhalt übereinander (z. B. bei offenem Notenschnitt) */
  .paneele { flex: 1; min-height: 310px; display: grid; grid-template-columns: 1fr; gap: 10px; }
  .paneel { display: flex; flex-direction: column; gap: 6px; min-height: 0; min-width: 0; }
  .paneel textarea { flex: 1; min-height: 240px; resize: none; font-size: 14px; line-height: 1.55; }
  .randtext { flex: 1; min-height: 240px; overflow: auto; white-space: pre-wrap; font-size: 14px; line-height: 1.9; border: 1px solid var(--grau-3); border-radius: var(--radius); padding: 6px 8px; }
  .fund { background: var(--grau-1); border-bottom: 2px solid var(--grau-4); }
  .fund.aktiv { background: var(--grau-2); border-bottom-color: var(--schwarz); }
  .marke { display: inline-flex; align-items: center; gap: 3px; white-space: nowrap; font-size: 11px; line-height: 1.3; border: 1px solid var(--schwarz); border-radius: 10px; padding: 0 3px 0 7px; margin: 0 3px; cursor: pointer; vertical-align: baseline; background: var(--weiss); }
  .marke.aktiv { box-shadow: 0 0 0 1px var(--schwarz); }
  .marke.keinbe { border-color: var(--akzent); color: var(--akzent); }
  .marke.geaendert { border-width: 2px; }
  .marke.ok { background: var(--grau-1); }
  .mtitel { font-weight: 600; }
  .beein { width: 34px; font-size: 12px; padding: 0 3px; text-align: center; }
  .mki { color: var(--grau-4); }
  .mok { font-weight: 700; }
  .ohne { display: flex; flex-wrap: wrap; gap: 4px; align-items: center; }
  .mkom { font-weight: 700; }
  .ewhtext { flex: 1; min-height: 240px; overflow: auto; font-size: 13px; line-height: 1.5; border: 1px solid var(--grau-3); border-radius: var(--radius); padding: 6px 8px; background: var(--grau-1); }
  .ewhtext :global(p) { margin: 0 0 8px; }
  .ewhtext :global(ul) { margin: 0 0 8px; padding-left: 18px; }
  .ewhtext :global(table) { width: 100%; table-layout: fixed; border-collapse: collapse; margin: 0 0 8px; font-size: 12px; }
  .ewhtext :global(th), .ewhtext :global(td) { border: 1px solid var(--grau-3); padding: 3px 5px; text-align: left; vertical-align: top; overflow-wrap: anywhere; }
  .ewhtext :global(th) { background: var(--grau-2); }
  .ewhelement { border-top: 1px solid var(--grau-3); margin-top: 8px; padding-top: 6px; }
  .entziffern { border: 1px solid var(--akzent); border-radius: var(--radius); padding: 6px 8px; }
  .entziffern summary { cursor: pointer; font-size: 13px; color: var(--akzent); font-weight: 600; }
  .stelle { display: flex; flex-direction: column; gap: 3px; padding: 6px 0; border-bottom: 1px solid var(--grau-2); }
  .stelle:last-child { border-bottom: 0; }
  .kontext { font-size: 13px; }
  .kontext mark { background: var(--grau-2); color: var(--akzent); font-weight: 600; padding: 0 2px; }
  .eingabe { gap: 4px; flex-wrap: wrap; }
  .eingabe input { width: 160px; }
  .kommentar { width: 100%; margin-top: 6px; font-size: 12px; }
  .sicher.folge { border-color: var(--schwarz); font-weight: 600; }
  .aufgabentext summary, .nz summary { cursor: pointer; color: var(--grau-4); font-size: 13px; }
  .aufgabentext p { white-space: pre-wrap; font-size: 13px; margin: 4px 0 0; }
  .nz pre { white-space: pre-wrap; font-family: inherit; font-size: 13px; background: var(--grau-1); padding: 8px; }
  .stellen { display: flex; flex-wrap: wrap; gap: 4px; align-items: center; }
  .chip { font-size: 12px; border: 1px solid var(--akzent); color: var(--akzent); border-radius: 10px; padding: 0 7px; }
  .rechts { padding-right: 4px; }
  .tasten { margin: 0 0 8px; font-size: 12px; }
  .aufgabe { margin-bottom: 14px; }
  .akopf { border-bottom: 1px solid var(--schwarz); padding-bottom: 3px; margin-bottom: 6px; }
  .akopf h3 { margin: 0; }
  .hinweisbox { font-size: 12px; background: var(--grau-1); padding: 5px 8px; margin-bottom: 6px; white-space: pre-wrap; }
  .warnung.klein { font-size: 12px; padding: 4px 8px; margin-bottom: 6px; }
  .element { border: 1px solid var(--grau-3); border-radius: var(--radius); padding: 8px 10px; margin-bottom: 6px; cursor: pointer; }
  .element.unsicher { border-left: 4px solid var(--akzent); }
  .element.ok { background: var(--grau-1); }
  .element.gewaehlt { border-color: var(--schwarz); box-shadow: 0 0 0 1px var(--schwarz); }
  .ki { font-size: 13px; margin-top: 3px; display: flex; gap: 6px; flex-wrap: wrap; align-items: baseline; }
  .sicher { font-size: 11px; border: 1px solid var(--grau-3); border-radius: 8px; padding: 0 6px; }
  .sicher.niedrig { border-color: var(--akzent); color: var(--akzent); }
  .abw { color: var(--akzent); font-weight: 600; }
  .begr { font-size: 13px; margin: 4px 0 0; }
  .beleg { font-size: 13px; margin: 3px 0 0; font-style: italic; color: var(--grau-4); }
  .wahlbe { margin-top: 6px; gap: 4px; flex-wrap: wrap; }
  .bew { min-width: 34px; padding: 3px 6px; }
  .bew.aktiv { background: var(--grau-2); }
  .bew.final { background: var(--schwarz); color: var(--weiss); }
  .luecke { flex: 1; }
  .okmarke { font-weight: 600; font-size: 13px; }
  .protokoll { width: 100%; border-collapse: collapse; font-size: 12px; margin-top: 6px; }
  .protokoll th, .protokoll td { text-align: left; padding: 3px 5px; border-bottom: 1px solid var(--grau-2); }
  .protokoll th { background: var(--grau-2); }
</style>
