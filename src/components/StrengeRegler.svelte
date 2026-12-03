<script lang="ts">
  import { store } from '../lib/store.svelte'
  import type { Afb, Strenge } from '../lib/types'

  let {
    neuBewerten,
    gesperrt = false,
  }: {
    /** Wenn gesetzt: Knopf „Neu bewerten“ je AFB. */
    neuBewerten?: (afb: Afb) => void
    gesperrt?: boolean
  } = $props()

  const STUFEN = ['deutlich großzügiger', 'etwas großzügiger', 'normal', 'etwas strenger', 'deutlich strenger']
  const ZEILEN: { afb: Afb; feld: keyof Strenge; text: string }[] = [
    { afb: 'I', feld: 'afb_i', text: 'Wiedergeben' },
    { afb: 'II', feld: 'afb_ii', text: 'Anwenden, erklären' },
    { afb: 'III', feld: 'afb_iii', text: 'Beurteilen, Stellung nehmen' },
  ]

  let gespeichert = $state<Afb | null>(null)
  let timer: ReturnType<typeof setTimeout> | undefined

  function wert(feld: keyof Strenge): number {
    return store.settings?.strenge?.[feld] ?? 0
  }

  async function setzen(afb: Afb, feld: keyof Strenge, v: number) {
    if (!store.settings) return
    const alt: Partial<Strenge> = store.settings.strenge ?? {}
    const strenge: Strenge = { afb_i: alt.afb_i ?? 0, afb_ii: alt.afb_ii ?? 0, afb_iii: alt.afb_iii ?? 0, [feld]: v }
    await store.save({ ...store.settings, strenge })
    gespeichert = afb
    clearTimeout(timer)
    timer = setTimeout(() => (gespeichert = null), 1800)
  }
</script>

{#if store.settings}
  <div class="strenge">
    {#each ZEILEN as z (z.afb)}
      {@const v = wert(z.feld)}
      <div class="reihe">
        <label for="strenge-{z.afb}">
          <strong>AFB {z.afb}</strong>
          <span class="hinweis">{z.text}</span>
        </label>
        <input
          id="strenge-{z.afb}"
          type="range"
          min="-2"
          max="2"
          step="1"
          value={v}
          onchange={(e) => setzen(z.afb, z.feld, Number((e.currentTarget as HTMLInputElement).value))}
          aria-valuetext={STUFEN[v + 2]}
        />
        <span class="stufe" class:anders={v !== 0}>
          {STUFEN[v + 2]}{#if gespeichert === z.afb}<span class="ok"> ✓</span>{/if}
        </span>
        {#if neuBewerten}
          <button onclick={() => neuBewerten(z.afb)} disabled={gesperrt} title="Alle Aufgaben im AFB {z.afb}, die Sie noch nicht bearbeitet haben, mit dieser Strenge neu bewerten">Neu bewerten</button>
        {/if}
      </div>
    {/each}
    <div class="skala hinweis" aria-hidden="true"><span>großzügiger</span><span>normal</span><span>strenger</span></div>
  </div>
{/if}

<style>
  .strenge { display: flex; flex-direction: column; gap: 8px; }
  .reihe { display: grid; grid-template-columns: 130px minmax(100px, 220px) 140px auto; align-items: center; gap: 10px; }
  .reihe label { display: flex; flex-direction: column; line-height: 1.2; }
  .reihe input[type='range'] { width: 100%; accent-color: var(--schwarz); }
  .stufe { font-size: 13px; color: var(--grau-4); }
  .stufe.anders { color: var(--schwarz); font-weight: 600; }
  .skala { display: grid; grid-template-columns: 130px minmax(100px, 220px); gap: 10px; font-size: 11px; }
  .skala span:nth-child(1) { grid-column: 2; grid-row: 1; justify-self: start; }
  .skala span:nth-child(2) { grid-column: 2; grid-row: 1; justify-self: center; }
  .skala span:nth-child(3) { grid-column: 2; grid-row: 1; justify-self: end; }
</style>
