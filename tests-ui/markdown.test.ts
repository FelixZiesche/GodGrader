// Ausführen: npm run test:ui
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mdZuHtml } from '../src/lib/markdown.ts'

test('Tabelle mit Kopf, fett und <br> in Zellen', () => {
  const h = mdZuHtml('| **Ziel** | Indikator |\n| --- | --- |\n| Preisniveau | VPI<br>• HVPI |')
  assert.equal(
    h,
    '<table><thead><tr><th><strong>Ziel</strong></th><th>Indikator</th></tr></thead><tbody><tr><td>Preisniveau</td><td>VPI<br>• HVPI</td></tr></tbody></table>',
  )
})

test('Absätze, Aufzählung, kursiv; HTML wird escaped', () => {
  const h = mdZuHtml('**Formel:** A ÷ B (1 BE)\n*Ebenfalls richtig*\n\n- eins\n- zwei <script>')
  assert.equal(h, '<p><strong>Formel:</strong> A ÷ B (1 BE)<br><em>Ebenfalls richtig</em></p>\n<ul><li>eins</li><li>zwei &lt;script&gt;</li></ul>')
})
