<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { api } from "../lib/api";
  import { focusScope } from "../lib/focus";
  import {
    SECTION_NAMES,
    asApplyError,
    canReviewAgain,
    changesBySection,
    foldProgress,
    newRun,
    recoveryStep,
    refusalTitle,
    unlockFraction,
    type ApplyRun,
  } from "../lib/apply";
  import type {
    ApplyError,
    ApplyProgress,
    ApplyReview,
    ApplySection,
    ApplyVerdict,
  } from "../lib/types";

  interface Props {
    /** The listed keyboard to write to. */
    path: string;
    keyboardName: string;
    /** The keyboard now holds something else: read it again. */
    ondone: () => void;
    /** Pick another keyboard. */
    onpick: () => void;
    /** True while the approved write runs, false once it ends. */
    onwriting: (active: boolean) => void;
    /** Review again. The app finds the keyboard again, at its new path after a replug, and opens a new sheet. */
    onretry: () => void;
    oncancel: () => void;
  }
  let { path, keyboardName, ondone, onpick, onretry, oncancel, onwriting }: Props = $props();

  type Phase = "reviewing" | "review" | "applying" | "done" | "failed";
  let phase = $state<Phase>("reviewing");
  let review = $state<ApplyReview | null>(null);
  /** The sections the shown review planned; null is every section the layout holds. */
  let reviewed = $state<ApplySection[] | null>(null);
  /** Sections with changes in the first review: the ones the user can untick. */
  let offered = $state<{ section: ApplySection; changes: number }[]>([]);
  let chosen = $state<ApplySection[]>([]);
  let error = $state<ApplyError | null>(null);
  let run = $state<ApplyRun>(newRun(0));
  let verdict = $state<ApplyVerdict | null>(null);
  let holdStarted = $state(0);
  let now = $state(Date.now());
  let showAll = $state(false);
  const LIMIT = 40;
  let timer: ReturnType<typeof setInterval> | undefined;

  async function load(sections: ApplySection[] | null): Promise<void> {
    phase = "reviewing";
    error = null;
    try {
      const r = await api.applyReview(path, sections);
      review = r;
      reviewed = sections;
      if (sections === null) {
        offered = r.sections;
        chosen = r.sections.map((s) => s.section);
      }
      phase = "review";
    } catch (e) {
      error = asApplyError(e);
      phase = "failed";
    }
  }
  onMount(() => void load(null));
  onDestroy(() => clearInterval(timer));

  function toggle(section: ApplySection): void {
    chosen = chosen.includes(section) ? chosen.filter((s) => s !== section) : [...chosen, section];
    if (!chosen.length) return;
    // Every offered section ticked is the first review's plan.
    void load(
      chosen.length === offered.length
        ? null
        : offered.map((s) => s.section).filter((s) => chosen.includes(s)),
    );
  }

  const canApprove = $derived(
    phase === "review" &&
      !!review &&
      !review.noop &&
      !review.blocked &&
      review.conflicts === 0 &&
      chosen.length > 0 &&
      review.changes.length > 0,
  );
  const groups = $derived(review ? changesBySection(review.changes) : []);
  const shown = $derived(showAll ? Infinity : LIMIT);
  const secondsLeft = $derived(
    run.hold && !run.unlocked
      ? Math.max(0, Math.ceil(run.hold.timeoutS - (now - holdStarted) / 1000))
      : 0,
  );
  const outcome = $derived.by((): ApplyError | null => {
    if (!verdict) return null;
    if (verdict.lockError)
      return {
        kind: "lock_failed",
        message: `the keyboard did not lock again (${verdict.lockError}); replug it before anything else. Keep ${verdict.journal}: it holds what the keyboard held before this write`,
        counts: verdict.counts,
        journal: verdict.journal,
      };
    if (!verdict.synchronized)
      return {
        kind: "not_synchronized",
        message: `not synchronized; do not retry. Keep ${verdict.journal}: it holds what the keyboard held before this write`,
        counts: verdict.counts,
        journal: verdict.journal,
      };
    return null;
  });

  async function approve(): Promise<void> {
    if (!canApprove || !review) return;
    const digest = review.digest;
    phase = "applying";
    run = newRun(review.changes.length);
    const unlisten = await listen<ApplyProgress>("apply-progress", (event) => {
      if (event.payload.event === "hold") {
        holdStarted = Date.now();
        now = holdStarted;
        clearInterval(timer);
        timer = setInterval(() => (now = Date.now()), 250);
      }
      if (event.payload.event === "unlocked") clearInterval(timer);
      run = foldProgress(run, event.payload);
    });
    try {
      onwriting(true);
      verdict = await api.applyApprove(path, reviewed, digest);
      phase = "done";
    } catch (e) {
      error = asApplyError(e);
      phase = "failed";
    } finally {
      onwriting(false);
      clearInterval(timer);
      unlisten();
    }
  }

  function escape(): void {
    // A write in progress cannot be cancelled: the keyboard would be left mid-plan.
    if (phase !== "applying") oncancel();
  }
  function counts(c: { reads: number; writes: number; unlocks: number }): string {
    return `${c.reads} reads, ${c.writes} writes${c.unlocks ? `, ${c.unlocks} unlock commands` : ""}`;
  }
</script>

<div class="apply-overlay">
  <div
    class="apply-dialog"
    role="dialog"
    aria-modal="true"
    aria-label={`Write to ${keyboardName}`}
    aria-busy={phase === "reviewing" || phase === "applying"}
    tabindex="-1"
    use:focusScope={escape}
  >
    <h2>Write to {keyboardName}</h2>

    {#if phase === "reviewing"}
      <p class="muted" role="status">Reading the keyboard and planning… Nothing is written yet.</p>
    {:else if phase === "review" && review}
      <p class="lead">
        vile writes each change, reads it back, then reads the whole keyboard. Nothing is written
        until you approve. Close Vial first.
      </p>
      {#if offered.length > 1}
        <fieldset class="sections">
          <legend>Sections</legend>
          {#each offered as s (s.section)}
            <label
              ><input
                type="checkbox"
                checked={chosen.includes(s.section)}
                onchange={() => toggle(s.section)}
              />
              {SECTION_NAMES[s.section]} <span class="muted">· {s.changes}</span></label
            >
          {/each}
        </fieldset>
      {/if}
      {#if offered.length && !chosen.length}
        <p class="alert" role="alert">Choose at least one section.</p>
      {:else if review.noop}
        <p role="status">The keyboard already holds this layout. Nothing to write.</p>
      {:else}
        <div class="changes" aria-label="Planned changes">
          {#each groups as g (g.section)}
            <h3>
              {g.section ? SECTION_NAMES[g.section] : "Other"}
              <span class="muted">· {g.changes.length}</span>
            </h3>
            <ul>
              {#each g.changes.slice(0, shown) as c (c.field)}
                <li class:gated={c.unlock}>
                  <span class="field">{c.field}</span>
                  <span class="value">{c.from}</span><span class="arrow" aria-label="becomes"
                    >→</span
                  ><span class="value">{c.to}</span>
                </li>
              {/each}
            </ul>
          {/each}
          {#if !showAll && review.changes.length > LIMIT}<button
              class="link"
              onclick={() => (showAll = true)}>Show all {review.changes.length}</button
            >{/if}
        </div>
      {/if}
      {#if review.conflicts}
        <p class="alert" role="alert">
          {review.conflicts} field(s) changed on the keyboard while vile read it. Review again.
        </p>
      {/if}
      {#if review.unlock}
        <div class="callout" role="note">
          <strong>Needs the unlock keys.</strong>
          {review.unlock.steps.length} change(s) write the macro buffer or a firmware or reset keycode
          ({review.unlock.steps.join(", ")}). After you approve, hold {review.unlock.keysText} for about
          {review.unlock.seconds} s; vile writes, then locks the keyboard again. Holding a key may type
          its character.
        </div>
      {/if}
      {#if review.blocked}
        <div class="failure" role="alert">
          <strong>{refusalTitle(review.blocked.kind)}</strong>
          <p class="message">{review.blocked.message}</p>
        </div>
      {/if}
      <p class="muted small digest" title={review.digest}>
        Plan {review.digest.slice(0, 12)} · {review.device.product || "keyboard"} at {review.device
          .path}
      </p>
      <div class="actions">
        <button onclick={oncancel}>Cancel</button>
        <button class="primary" data-autofocus disabled={!canApprove} onclick={() => void approve()}
          >Write {review.changes.length} change{review.changes.length === 1 ? "" : "s"}</button
        >
      </div>
    {:else if phase === "applying"}
      <ol class="steps" aria-live="polite">
        <li class:done={!!run.journal}>
          {run.journal ? `Journal saved: ${run.journal}` : "Saving the journal…"}
        </li>
        {#if run.hold}
          <li class:done={run.unlocked}>
            {#if run.unlocked}
              Unlocked. You can release the keys.
            {:else}
              <div class="hold" role="alert">
                <strong
                  >Hold {run.hold.keys.map((k) => `r${k.row}c${k.col}`).join(" + ")} now</strong
                >
                <span class="muted"
                  >{run.hold.text}. Keep holding until vile says it is unlocked.</span
                >
                {#if run.released}<span class="alert">The keys were released: hold them again.</span
                  >{/if}
                <progress max="1" value={unlockFraction(run)} aria-label="Unlock progress"
                ></progress>
                <span class="muted small"
                  >{run.max ? `${run.counter} of ${run.max} polls left` : "Waiting for the keys"} · gives
                  up in {secondsLeft} s</span
                >
              </div>
            {/if}
          </li>
        {/if}
        {#if !run.hold || run.unlocked}
          <li class:done={run.verified.length === run.total && run.total > 0}>
            Writing: {run.verified.length} of {run.total} read back as written
            <progress max={run.total || 1} value={run.verified.length} aria-label="Write progress"
            ></progress>
          </li>
        {/if}
        {#if run.locked}<li class:done={!run.locked.error} class:alert={!!run.locked.error}>
            {run.locked.error
              ? `Lock: ${run.locked.error}`
              : "Locked again: the keyboard reports itself locked."}
          </li>{/if}
        {#if run.reading}<li>Reading the whole keyboard…</li>{/if}
      </ol>
      <p class="muted small">Don't unplug the keyboard or close vile until this finishes.</p>
    {:else if phase === "done" && verdict}
      {#if outcome}
        <div class="failure" role="alert">
          <strong>{refusalTitle(outcome.kind)}</strong>
          <p class="message">{outcome.message}</p>
          <p>{recoveryStep(outcome.kind)}</p>
        </div>
      {:else}
        <p class="success" role="status">Synchronized: the keyboard holds the intended value.</p>
      {/if}
      {#each verdict.write as line}<p>{line}</p>{/each}
      {#if outcome}
        <ul class="results">
          {#each verdict.fields as f (f.field)}<li>
              <span class="field">{f.field}</span>
              {f.state}
            </li>{/each}
          {#each verdict.unplanned as f (f)}<li>
              <span class="field">{f}</span> changed outside the plan (another writer?)
            </li>{/each}
        </ul>
      {/if}
      <p class="muted small">{counts(verdict.counts)} · Journal: {verdict.journal}</p>
      <div class="actions">
        <button class="primary" data-autofocus onclick={ondone}
          >{outcome ? "Compare with keyboard" : "Done"}</button
        >
      </div>
    {:else if phase === "failed" && error}
      <div class="failure" role="alert">
        <strong>{refusalTitle(error.kind)}</strong>
        <p class="message">{error.message}</p>
        {#if recoveryStep(error.kind)}<p>{recoveryStep(error.kind)}</p>{/if}
        {#if error.counts}<p class="muted small">Sent before this: {counts(error.counts)}.</p>{/if}
        {#if error.journal}<p class="muted small">Journal: {error.journal}</p>{/if}
      </div>
      <div class="actions">
        <button onclick={oncancel}>Close</button>
        {#if error.kind === "other_keyboard"}<button class="primary" data-autofocus onclick={onpick}
            >Choose keyboard</button
          >
        {:else if canReviewAgain(error.kind)}<button
            class="primary"
            data-autofocus
            onclick={onretry}>Review again</button
          >{/if}
      </div>
    {/if}
  </div>
</div>

<style>
  .apply-overlay {
    position: fixed;
    inset: 0;
    z-index: 20;
    display: grid;
    place-items: center;
    background: #0006;
    backdrop-filter: blur(5px);
  }
  .apply-dialog {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    width: min(640px, calc(100vw - 24px));
    max-height: 86vh;
    overflow: auto;
    padding: var(--space-5);
    background: var(--chrome, var(--bg));
    border: 1px solid var(--edge, var(--key-border));
    border-radius: 14px;
    box-shadow: 0 16px 60px #0004;
  }
  h2 {
    margin: 0;
    font-size: 19px;
    font-weight: 550;
    letter-spacing: -0.4px;
  }
  h3 {
    margin: var(--space-2) 0 var(--space-1);
    font-size: 13px;
    font-weight: 550;
  }
  p {
    margin: 0;
  }
  .lead,
  .muted {
    color: var(--muted);
  }
  .small {
    font-size: 12px;
  }
  .alert {
    color: var(--changed);
  }
  .success {
    font-weight: 550;
  }
  .sections {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-4);
    margin: 0;
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--subtle-edge, var(--key-border));
    border-radius: var(--r-control, 8px);
  }
  .sections legend {
    padding: 0 var(--space-1);
    color: var(--muted);
    font-size: 12px;
  }
  .sections label {
    display: flex;
    align-items: center;
    gap: var(--space-1);
  }
  .changes ul,
  .results {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
    font-family: var(--font-mono, monospace);
    font-size: 12px;
  }
  .changes li {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .changes li.gated .value:last-child {
    color: var(--changed);
  }
  .field {
    color: var(--muted);
  }
  .arrow {
    color: var(--muted);
  }
  .callout,
  .failure {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    padding: var(--space-3);
    border: 1px solid var(--subtle-edge, var(--key-border));
    border-radius: var(--r-control, 8px);
  }
  .failure {
    border-color: var(--changed);
  }
  .message {
    font-family: var(--font-mono, monospace);
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .digest {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .steps {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin: 0;
    padding-left: var(--space-4);
  }
  .steps li.done {
    color: var(--muted);
  }
  .hold {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .hold strong {
    font-size: 17px;
  }
  progress {
    width: 100%;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }
  .primary {
    padding: var(--space-2) var(--space-3);
    background: var(--fg);
    color: var(--on-primary);
    border-color: transparent;
    font-weight: 550;
  }
  .link {
    align-self: flex-start;
    background: none;
    border: none;
    color: var(--muted);
    text-decoration: underline;
  }
</style>
