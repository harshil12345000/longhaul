// The tour's open state and step. Tour.svelte draws it; the sidebar button and the palette call `tour.start()`.
import { prefs } from "../state/prefs.svelte";
import { TOUR_STEPS, afterClose, resumeStep, shouldAutoStart } from "./tour.logic";

class TourState {
  open = $state(false);
  step = $state(0);
  private opener: HTMLElement | null = null;
  private autoChecked = false;

  get current() {
    return TOUR_STEPS[this.step] ?? TOUR_STEPS[0];
  }
  get last(): boolean {
    return this.step >= TOUR_STEPS.length - 1;
  }

  /** Opens the tour at a step (the first by default). Focus goes back to where it was when it closes. */
  start(at = 0): void {
    const a = typeof document !== "undefined" ? document.activeElement : null;
    this.opener = a instanceof HTMLElement && a !== document.body ? a : null;
    this.step = resumeStep(at);
    this.open = true;
  }

  next(): void {
    if (this.last) this.close("done");
    else this.step++;
  }

  back(): void {
    if (this.step > 0) this.step--;
  }

  /** Skip and Done: never again by itself. Later: comes back at this step next launch. */
  close(how: "skip" | "done" | "later"): void {
    if (!this.open) return;
    const m = afterClose(how, this.step);
    prefs.setTour(m.tourSeen, m.tourStep);
    this.open = false;
    const back = this.opener;
    this.opener = null;
    if (back?.isConnected) queueMicrotask(() => back.focus());
  }

  /** Called once after the app is ready: opens the tour on a fresh profile (or where Later left it). */
  autoStart(): void {
    if (this.autoChecked) return;
    this.autoChecked = true;
    const go = shouldAutoStart({ tourSeen: prefs.tourSeen, search: location.search, webdriver: navigator.webdriver === true });
    if (go) this.start(resumeStep(prefs.tourStep));
  }
}

export const tour = new TourState();
