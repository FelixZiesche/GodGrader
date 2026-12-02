// Findet die Belege (wörtliche Zitate der KI) in der Abschrift, damit die
// Prüfansicht die Stellen markieren und dahinter die vergebenen BE zeigen
// kann. Verglichen wird nur über Buchstaben und Ziffern, ohne Groß/klein:
// Satzzeichen, Zeilenumbrüche und Trennstriche („Wirtschaftswachs- tum“)
// stören so nicht.

export type Fundstelle = { start: number; ende: number }

export type Stueck =
  | { art: 'text'; text: string; markiert: boolean; ids: string[] }
  | { art: 'marke'; id: string }

const MIN_LAENGE = 4

function normalisiert(text: string): { norm: string; pos: number[] } {
  let norm = ''
  const pos: number[] = []
  // Über Codepunkte laufen (nicht UTF-16-Einheiten), Positionen bleiben String-Indizes.
  let i = 0
  for (const ch of text) {
    if (/[\p{L}\p{N}]/u.test(ch)) {
      const k = ch.toLowerCase()
      for (const c of k) {
        norm += c
        pos.push(i)
      }
    }
    i += ch.length
  }
  return { norm, pos }
}

/** Teilt einen Beleg mit Auslassungen („… “, „ / “) in einzelne Zitate. */
function teile(beleg: string): string[] {
  return beleg
    .split(/\s*(?:…|\.\.\.|\s\/\s|\s\|\s|\n)\s*/)
    .map((s) => s.replace(/^[„“"'‚‘»«\s]+|[„“”"'‚‘’»«\s]+$/g, ''))
    .filter((s) => s.length > 0)
}

/** Alle Textstellen eines Belegs in der Abschrift (leer, wenn nichts passt). */
export function fundstellen(text: string, beleg: string): Fundstelle[] {
  const t = normalisiert(text)
  const aus: Fundstelle[] = []
  let ab = 0
  for (const teil of teile(beleg)) {
    const n = normalisiert(teil).norm
    if (n.length < MIN_LAENGE) continue
    let i = t.norm.indexOf(n, ab)
    if (i < 0) i = t.norm.indexOf(n)
    let laenge = n.length
    if (i < 0) {
      // Leicht abweichendes Zitat: das längste wörtlich passende Stück aus
      // aufeinanderfolgenden Wörtern suchen (mindestens 12 Zeichen).
      const woerter = teil.split(/\s+/).map((w) => normalisiert(w).norm).filter(Boolean)
      suche: for (let anz = woerter.length - 1; anz >= 2; anz--) {
        for (let a = 0; a + anz <= woerter.length; a++) {
          const stueck = woerter.slice(a, a + anz).join('')
          if (stueck.length < 12) continue
          let j = t.norm.indexOf(stueck, ab)
          if (j < 0) j = t.norm.indexOf(stueck)
          if (j >= 0) {
            i = j
            laenge = stueck.length
            break suche
          }
        }
      }
    }
    if (i < 0) continue
    const start = t.pos[i]
    const letzt = t.pos[i + laenge - 1]
    const ende = letzt + (text.codePointAt(letzt)! > 0xffff ? 2 : 1)
    aus.push({ start, ende })
    ab = i + laenge
  }
  return aus
}

/**
 * Zerlegt die Abschrift in Textstücke (markiert oder nicht) und Marken.
 * Jede Marke steht direkt hinter der letzten Fundstelle ihres Elements.
 * Elemente ohne Fundstelle stehen in `ohne`.
 */
export function stuecke(
  text: string,
  marken: { id: string; beleg: string }[],
): { stuecke: Stueck[]; ohne: string[] } {
  const bereiche: { id: string; f: Fundstelle }[] = []
  const markePos = new Map<string, number>()
  const ohne: string[] = []
  for (const m of marken) {
    const f = m.beleg.trim() ? fundstellen(text, m.beleg) : []
    if (!f.length) {
      ohne.push(m.id)
      continue
    }
    for (const x of f) bereiche.push({ id: m.id, f: x })
    markePos.set(m.id, Math.max(...f.map((x) => x.ende)))
  }
  const grenzen = new Set<number>([0, text.length])
  for (const b of bereiche) {
    grenzen.add(b.f.start)
    grenzen.add(b.f.ende)
  }
  for (const p of markePos.values()) grenzen.add(p)
  const g = [...grenzen].sort((a, b) => a - b)
  const aus: Stueck[] = []
  const markenBei = (p: number) => marken.filter((m) => markePos.get(m.id) === p).map((m) => ({ art: 'marke' as const, id: m.id }))
  aus.push(...markenBei(0))
  for (let k = 0; k < g.length - 1; k++) {
    const a = g[k]
    const b = g[k + 1]
    if (b > a) {
      const ids = [...new Set(bereiche.filter((x) => x.f.start <= a && x.f.ende >= b).map((x) => x.id))]
      aus.push({ art: 'text', text: text.slice(a, b), markiert: ids.length > 0, ids })
    }
    aus.push(...markenBei(b))
  }
  return { stuecke: aus, ohne }
}

/** „2,5“ oder „2.5“ → 2.5; leer oder unlesbar → null. */
export function beLesen(s: string): number | null {
  const t = s.trim().replace(',', '.')
  if (!t) return null
  const v = Number(t)
  return Number.isFinite(v) ? v : null
}
