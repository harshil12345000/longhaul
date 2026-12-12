// Style state: the scope you are looking at, its brief, references and principles, and the
// direction question under way. Rules live in style.logic.ts; every change is saved for the scope it was made in.
import { toast } from "../../lib/ui";
import { styleSource } from "./source";
import {
  addPrinciple, answer, confidence, docOf, editPrinciple, effective, nextQuestion, override, promote, removePrinciple, skip,
  stopAsking, DIMENSIONS, type Confidence, type DimensionId, type Principle, type Reference, type Scope, type StyleDoc, type StyleState,
} from "./style.logic";

class StyleStudio {
  status = $state<"loading" | "ready" | "error">("loading");
  error = $state("");
  state = $state.raw<StyleState | null>(null);
  scope = $state.raw<Scope>({ kind: "project" });
  tab = $state<"brief" | "copy" | "fine">("brief");
  /** The direction you highlighted (keys 1 to 3) and your optional reason. */
  pick = $state<string | null>(null);
  why = $state("");
  learned = $state.raw<{ text: string; confidence: Confidence; dimension: DimensionId } | null>(null);
  questionNo = $state(1);
  /** Dimension picked in the sidebar: principles show only that one. */
  filter = $state<DimensionId | null>(null);

  doc = $derived(this.state ? docOf(this.state, this.scope) : null);
  shown = $derived(this.state ? effective(this.state, this.scope) : []);
  /** What the project knows, used to decide where to ask. */
  known = $derived(this.state ? effective(this.state, { kind: "project" }).map((x) => x.p) : []);
  question = $derived(this.state && this.scope.kind === "project" ? nextQuestion(this.state.questions, this.state.project, this.known) : null);
  scopeLabel = $derived.by(() => {
    const s = this.scope;
    if (s.kind === "project") return "This project";
    if (s.kind === "personal") return "My personal defaults";
    return this.state?.parts.find((p) => p.id === s.id)?.label ?? "One component or page";
  });

  private timer: ReturnType<typeof setTimeout> | undefined;
  private unsaved: StyleState | null = null;

  async load(): Promise<void> {
    this.status = "loading";
    try {
      this.state = await styleSource.get();
      this.status = "ready";
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
      this.status = "error";
    }
  }

  private commit(next: StyleState): void {
    this.state = next;
    this.unsaved = next;
    clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.flush(), 250);
  }

  /** Saves a change that is still waiting, now (the Preview shows what is stored, so it saves first). */
  async flush(): Promise<void> {
    clearTimeout(this.timer);
    const next = this.unsaved;
    if (!next) return;
    this.unsaved = null;
    try {
      await styleSource.put(next);
    } catch {
      toast({ kind: "danger", title: "Could not save your style", description: "The change shows here but was not stored. Try again." });
    }
  }

  private setDoc(scope: Scope, doc: StyleDoc): void {
    const s = this.state;
    if (!s) return;
    if (scope.kind === "project") this.commit({ ...s, project: doc });
    else if (scope.kind === "personal") this.commit({ ...s, personal: doc });
    else this.commit({ ...s, parts: s.parts.map((p) => (p.id === scope.id ? { ...p, doc } : p)) });
  }

  private edit(f: (d: StyleDoc) => StyleDoc): void {
    if (this.doc) this.setDoc(this.scope, f(this.doc));
  }

  setScope(s: Scope): void {
    this.scope = s;
  }

  setInherit(on: boolean): void {
    if (this.state) this.commit({ ...this.state, inheritPersonal: on });
  }

  setVibe(text: string): void {
    this.edit((d) => ({ ...d, vibe: { ...d.vibe, text } }));
  }

  toggleChip(chip: string): void {
    this.edit((d) => ({ ...d, vibe: { ...d.vibe, chips: d.vibe.chips.includes(chip) ? d.vibe.chips.filter((c) => c !== chip) : [...d.vibe.chips, chip] } }));
  }

  addReference(r: Reference): void {
    this.edit((d) => ({ ...d, references: [r, ...d.references] }));
  }

  updateReference(id: string, patch: Partial<Reference>): void {
    this.edit((d) => ({ ...d, references: d.references.map((r) => (r.id === id ? { ...r, ...patch } : r)) }));
  }

  removeReference(id: string): void {
    this.edit((d) => ({ ...d, references: d.references.filter((r) => r.id !== id) }));
  }

  addPrinciple(dim: DimensionId, text: string): void {
    this.edit((d) => addPrinciple(d, dim, text));
  }

  editPrinciple(id: string, text: string): void {
    this.edit((d) => editPrinciple(d, id, text));
  }

  removePrinciple(id: string): void {
    this.edit((d) => removePrinciple(d, id));
  }

  /** Inherited principles are changed by copying them into this scope first. */
  overridePrinciple(p: Principle, text?: string): void {
    this.edit((d) => override(d, p, text));
  }

  toPersonal(p: Principle): void {
    const s = this.state;
    if (!s) return;
    this.commit({ ...s, personal: promote(s.personal, p) });
    toast({ kind: "success", title: "Added to your personal defaults", description: "New projects can start from it. Nothing changes in other projects unless you turn it on there." });
  }

  choose(id: string): void {
    this.pick = this.pick === id ? null : id;
  }

  confirm(): void {
    const s = this.state, q = this.question;
    if (!s || !q || !this.pick) return;
    const r = answer(s.project, q, this.pick, this.why);
    this.commit({ ...s, project: r.doc });
    if (r.learned) this.learned = { text: r.learned.text, confidence: confidence(r.learned), dimension: r.learned.dimension };
    this.next();
  }

  skip(): void {
    const s = this.state, q = this.question;
    if (!s || !q) return;
    this.commit({ ...s, project: skip(s.project, q) });
    this.learned = null;
    this.next();
  }

  stop(): void {
    const s = this.state, q = this.question;
    if (!s || !q) return;
    this.commit({ ...s, project: stopAsking(s.project, q.dimension) });
    const label = DIMENSIONS.find((d) => d.id === q.dimension)?.label.toLowerCase() ?? "this";
    toast({ title: `Stopped asking about ${label}`, description: "You can still write principles for it yourself." });
    this.learned = null;
    this.next();
  }

  private next(): void {
    this.pick = null;
    this.why = "";
    this.questionNo++;
  }
}

export const studio = new StyleStudio();
