// Sehr kleiner Markdown-Umsetzer für den Erwartungshorizont (Tabellen,
// fett/kursiv, Aufzählungen, Absätze). Alles wird zuerst escaped; nur
// „<br>“ aus Tabellenzellen wird wieder zum Zeilenumbruch.

function escape(s: string): string {
  return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
}

function inline(s: string): string {
  return escape(s)
    .replace(/&lt;br\s*\/?&gt;/gi, '<br>')
    .replace(/\*\*(.+?)\*\*/g, '<strong>$1</strong>')
    .replace(/(^|[^*])\*(?!\s)([^*]+?)\*(?!\*)/g, '$1<em>$2</em>')
}

const istTabellenzeile = (z: string) => /^\s*\|.*\|\s*$/.test(z)
const istTrenner = (z: string) => /^\s*\|(\s*:?-{2,}:?\s*\|)+\s*$/.test(z)
const zellen = (z: string) => z.trim().replace(/^\||\|$/g, '').split('|').map((c) => c.trim())

export function mdZuHtml(md: string): string {
  const zeilen = md.replace(/\r\n?/g, '\n').split('\n')
  const aus: string[] = []
  let absatz: string[] = []
  let liste: string[] = []
  const absatzEnde = () => {
    if (absatz.length) aus.push(`<p>${absatz.map(inline).join('<br>')}</p>`)
    absatz = []
  }
  const listeEnde = () => {
    if (liste.length) aus.push(`<ul>${liste.map((l) => `<li>${inline(l)}</li>`).join('')}</ul>`)
    liste = []
  }
  for (let i = 0; i < zeilen.length; i++) {
    const z = zeilen[i]
    if (istTabellenzeile(z)) {
      absatzEnde()
      listeEnde()
      const block: string[] = []
      while (i < zeilen.length && istTabellenzeile(zeilen[i])) block.push(zeilen[i++])
      i--
      const kopf = block.length > 1 && istTrenner(block[1]) ? zellen(block[0]) : null
      const rumpf = (kopf ? block.slice(2) : block).filter((b) => !istTrenner(b))
      let html = '<table>'
      if (kopf) html += `<thead><tr>${kopf.map((c) => `<th>${inline(c)}</th>`).join('')}</tr></thead>`
      html += `<tbody>${rumpf.map((r) => `<tr>${zellen(r).map((c) => `<td>${inline(c)}</td>`).join('')}</tr>`).join('')}</tbody></table>`
      aus.push(html)
      continue
    }
    const punkt = z.match(/^\s*(?:[-*•]|\d+[.)])\s+(.*)$/)
    if (punkt) {
      absatzEnde()
      liste.push(punkt[1])
      continue
    }
    if (!z.trim()) {
      absatzEnde()
      listeEnde()
      continue
    }
    listeEnde()
    absatz.push(z.trim())
  }
  absatzEnde()
  listeEnde()
  return aus.join('\n')
}
