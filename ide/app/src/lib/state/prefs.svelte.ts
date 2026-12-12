// Small personal preferences that live in this browser profile (localStorage `longhaul.prefs`), not in the
// backend settings file. Views read them; Settings > General shows the switches.
//
//   import { prefs } from "../../lib/state/prefs.svelte";
//   {#if prefs.advanced} ...tries left, tiers, ids, raw events... {/if}

import { storageKey } from "./storageKey";

const KEY = storageKey("prefs");

interface Saved {
  advanced: boolean;
  hideDemo: boolean;
  longHorizonDefault: boolean;
  /** The first run tour was finished or skipped (lib/tour). */
  tourSeen?: boolean;
  /** The tour step to resume at next launch, set only by Later. */
  tourStep?: number | null;
  /** The context strip on the transcript edge (chat HeatStrip). Default on. */
  contextStrip?: boolean;
  /** The strip's one line legend was shown once. */
  stripLegendSeen?: boolean;
  /** The "What is a job?" card in the chat empty state was closed once: it stays collapsed. */
  jobCardCollapsed?: boolean;
}

function load(): Saved {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<Saved>;
    return { advanced: v.advanced === true, hideDemo: v.hideDemo === true, longHorizonDefault: v.longHorizonDefault !== false, tourSeen: v.tourSeen === true, tourStep: typeof v.tourStep === "number" ? v.tourStep : null, contextStrip: v.contextStrip !== false, stripLegendSeen: v.stripLegendSeen === true, jobCardCollapsed: v.jobCardCollapsed === true };
  } catch {
    return { advanced: false, hideDemo: false, longHorizonDefault: true, tourSeen: false, tourStep: null, contextStrip: true, stripLegendSeen: false, jobCardCollapsed: false };
  }
}

class Prefs {
  /** "Show advanced detail": tries left, check tiers, ids, raw events. Default off. */
  advanced = $state(load().advanced);
  /** The person removed the demo project ("Remove demo" only hides it). */
  hideDemo = $state(load().hideDemo);
  /** New chats start with Long-horizon on. The last choice in a chat becomes the default. */
  longHorizonDefault = $state(load().longHorizonDefault);
  /** The first run tour was finished or skipped: it does not open by itself again. */
  tourSeen = $state(load().tourSeen === true);
  /** Where Later left the tour; null when there is nothing to resume. */
  tourStep = $state<number | null>(load().tourStep ?? null);
  /** Show the context strip beside the chat transcript. */
  contextStrip = $state(load().contextStrip !== false);
  stripLegendSeen = $state(load().stripLegendSeen === true);
  jobCardCollapsed = $state(load().jobCardCollapsed === true);

  setContextStrip(on: boolean): void {
    this.contextStrip = on;
    this.save();
  }

  markStripLegendSeen(): void {
    if (this.stripLegendSeen) return;
    this.stripLegendSeen = true;
    this.save();
  }

  setJobCardCollapsed(on: boolean): void {
    this.jobCardCollapsed = on;
    this.save();
  }

  setTour(seen: boolean, step: number | null): void {
    this.tourSeen = seen;
    this.tourStep = step;
    this.save();
  }

  setLongHorizonDefault(on: boolean): void {
    this.longHorizonDefault = on;
    this.save();
  }

  setHideDemo(on: boolean): void {
    this.hideDemo = on;
    this.save();
  }

  setAdvanced(on: boolean): void {
    this.advanced = on;
    this.save();
  }

  private save(): void {
    try {
      localStorage.setItem(KEY, JSON.stringify({ advanced: this.advanced, hideDemo: this.hideDemo, longHorizonDefault: this.longHorizonDefault, tourSeen: this.tourSeen, tourStep: this.tourStep, contextStrip: this.contextStrip, stripLegendSeen: this.stripLegendSeen, jobCardCollapsed: this.jobCardCollapsed } satisfies Saved));
    } catch {
      /* not remembered */
    }
  }
}

export const prefs = new Prefs();
