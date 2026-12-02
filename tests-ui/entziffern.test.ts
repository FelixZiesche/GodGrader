// Ausführen: npm run test:ui
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { entziffern, unklareStellen } from '../src/lib/entziffern.ts'

const text = 'Der hohe Beschäftigungsstand [?wirkt?] durch die Arbeitslosenquote gemessen. Exporte [unleserlich] Importe.'

test('findet [?…?] und [unleserlich] mit Vermutung und Umfeld', () => {
  const s = unklareStellen(text)
  assert.equal(s.length, 2)
  assert.equal(s[0].marke, '[?wirkt?]')
  assert.equal(s[0].vermutung, 'wirkt')
  assert.ok(s[0].davor.endsWith('Beschäftigungsstand '))
  assert.ok(s[0].danach.startsWith(' durch die'))
  assert.equal(s[1].marke, '[unleserlich]')
  assert.equal(s[1].vermutung, '')
})

test('entziffern ersetzt genau die eine Stelle', () => {
  const s = unklareStellen(text)
  const t = entziffern(text, s[1], ' und ')
  assert.equal(t, 'Der hohe Beschäftigungsstand [?wirkt?] durch die Arbeitslosenquote gemessen. Exporte und Importe.')
  // danach stimmen die alten Positionen nicht mehr: neu suchen
  const s2 = unklareStellen(t)
  assert.equal(s2.length, 1)
  assert.equal(entziffern(t, s2[0], 'wird'), 'Der hohe Beschäftigungsstand wird durch die Arbeitslosenquote gemessen. Exporte und Importe.')
})

test('veraltete Stelle ändert nichts', () => {
  const s = unklareStellen(text)
  assert.equal(entziffern('ganz anderer Text', s[0], 'x'), 'ganz anderer Text')
})
