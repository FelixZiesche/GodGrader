// Unklare Stellen der Abschrift ([?Wort?] und [unleserlich]), damit die
// Lehrkraft sie in der Prüfansicht entziffern kann.

export type UnklareStelle = {
  /** Position im Text */
  start: number
  ende: number
  /** Die Markierung selbst, z. B. „[?wirkt?]“ */
  marke: string
  /** Vermutung der KI („wirkt“), leer bei [unleserlich] */
  vermutung: string
  /** Text davor und danach zur Orientierung */
  davor: string
  danach: string
}

const MUSTER = /\[\?([^\]\n]*?)\?\]|\[unleserlich\]/g
const UMFELD = 40

export function unklareStellen(text: string): UnklareStelle[] {
  const aus: UnklareStelle[] = []
  for (const m of text.matchAll(MUSTER)) {
    const start = m.index ?? 0
    const ende = start + m[0].length
    let davor = text.slice(Math.max(0, start - UMFELD), start)
    let danach = text.slice(ende, ende + UMFELD)
    if (start > UMFELD) davor = '…' + davor.replace(/^\S*\s/, '')
    if (ende + UMFELD < text.length) danach = danach.replace(/\s\S*$/, '') + '…'
    aus.push({ start, ende, marke: m[0], vermutung: (m[1] ?? '').trim(), davor: davor.replace(/\s+/g, ' '), danach: danach.replace(/\s+/g, ' ') })
  }
  return aus
}

/** Ersetzt eine unklare Stelle durch das entzifferte Wort. Prüft, dass die
 *  Stelle noch unverändert dasteht (sonst bleibt der Text, wie er ist). */
export function entziffern(text: string, stelle: UnklareStelle, wort: string): string {
  if (text.slice(stelle.start, stelle.ende) !== stelle.marke) return text
  return text.slice(0, stelle.start) + wort.trim() + text.slice(stelle.ende)
}
