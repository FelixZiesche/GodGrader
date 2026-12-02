// Ausführen: npm run test:ui
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { beLesen, fundstellen, stuecke } from '../src/lib/markierung.ts'

const text =
  '1a) • stetiges u. angemessenes Wirtschaftswachs- tum • hoher Beschäftigungsstand\n' +
  'Der hohe Beschäftigungsstand [?wirkt?] durch die Arbeitslosenquote gemessen. ' +
  'Das Ziel ist erreicht wenn nur ca. 3-4% registrierte Arbeitslose existieren.'

test('findet Zitat trotz Trennstrich, Groß/klein und Satzzeichen', () => {
  const f = fundstellen(text, '„stetiges und angemessenes Wirtschaftswachstum“')
  // „u.“ statt „und“ passt nicht wörtlich, aber „angemessenes Wirtschaftswachstum“
  assert.equal(f.length, 1)
  assert.equal(text.slice(f[0].start, f[0].ende), 'angemessenes Wirtschaftswachs- tum')
  const g = fundstellen(text, 'angemessenes Wirtschaftswachstum')
  assert.equal(g.length, 1)
  assert.equal(text.slice(g[0].start, g[0].ende), 'angemessenes Wirtschaftswachs- tum')
})

test('Belege mit Auslassung werden einzeln gefunden', () => {
  const f = fundstellen(text, 'durch die Arbeitslosenquote gemessen … 3-4% registrierte Arbeitslose')
  assert.equal(f.length, 2)
  assert.equal(text.slice(f[1].start, f[1].ende), '3-4% registrierte Arbeitslose')
})

test('Marke steht hinter dem Beleg, ohne Fundstelle in „ohne“', () => {
  const r = stuecke(text, [
    { id: '1a-2', beleg: 'durch die Arbeitslosenquote gemessen' },
    { id: '1a-3', beleg: 'steht gar nicht da' },
    { id: '1a-1', beleg: '' },
  ])
  assert.deepEqual(r.ohne, ['1a-3', '1a-1'])
  const i = r.stuecke.findIndex((s) => s.art === 'marke' && s.id === '1a-2')
  const davor = r.stuecke[i - 1]
  assert.equal(davor.art, 'text')
  assert.ok(davor.art === 'text' && davor.markiert && davor.text.endsWith('gemessen'))
  // Text bleibt vollständig erhalten
  const zusammen = r.stuecke.map((s) => (s.art === 'text' ? s.text : '')).join('')
  assert.equal(zusammen, text)
})

test('BE-Eingabe mit Komma', () => {
  assert.equal(beLesen('2,5'), 2.5)
  assert.equal(beLesen(' 3 '), 3)
  assert.equal(beLesen(''), null)
  assert.equal(beLesen('x'), null)
})
