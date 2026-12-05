// Model: generated `set` patch / scope clear / resolve sequences against a precedence-lookup
// reference model; rendered output is checked after every step.
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { mergeData, resolveConfig } from "../../widget-src/resolve";

const text = (content: string) => ({ type: "text", content });
const vstack = (children: unknown[]) => ({ type: "vstack", children });

describe("state: model-based run of set patches, scope clears and redraws", () => {
  // The host applies `set` patches (src/store.rs `apply_state_patch`); this is its spec as a
  // test double. Under test: the renderer side, i.e. stored layers → mergeData → resolveConfig.
  type Obj = Record<string, unknown>;
  type Scope = "widget" | "instance";
  const KEYS = ["on", "n", "label"] as const;
  const step = (op: unknown, now: unknown): unknown => {
    if (op === "$toggle") return now !== true;
    if (op === "$inc" || op === "$dec") return (typeof now === "number" ? now : 0) + (op === "$inc" ? 1 : -1);
    return op;
  };
  const hostPatch = (layer: Obj, current: Obj, patch: Obj) => {
    for (const [k, v] of Object.entries(patch)) {
      if (v === null) delete layer[k];
      else layer[k] = step(v, current[k]);
    }
  };

  const cfgState = { on: false, n: 0 }; // no `label` default: it can be missing
  const config = {
    state: cfgState,
    small: vstack([
      text("n={{state.n}} label={{state.label}}"),
      { type: "toggle", isOn: false, bind: { isOn: "state.on" }, set: { on: "$toggle" } },
      { type: "button", label: "+1", set: { n: "$inc", label: "{{state.n}}" } },
      { ...text("on"), when: { path: "state.on" } },
      { ...text("big"), when: { path: "state.n", gt: 2 } },
      { ...text("labelled"), when: { path: "state.label", exists: true } },
    ]),
  };

  /** Model: plain per-scope objects; the effective value is looked up by precedence. */
  type Model = { widget: Obj; instance: Obj };
  const eff = (m: Model, placement: Scope, k: string): unknown => {
    const layers: Obj[] = placement === "instance" ? [m.instance, m.widget, cfgState] : [m.widget, cfgState];
    for (const l of layers) if (Object.prototype.hasOwnProperty.call(l, k)) return l[k];
    return undefined;
  };
  const txt = (v: unknown) => (v === undefined || v === null ? "" : typeof v === "string" ? v : JSON.stringify(v));
  const predict = (m: Model, p: Scope) => {
    const [on, n, label] = KEYS.map((k) => eff(m, p, k));
    const shown = (v: unknown) => !(v === undefined || v === null || v === false || v === 0 || v === "");
    return vstack([
      text(`n=${txt(n)} label=${txt(label)}`),
      { type: "toggle", isOn: on === undefined || on === null ? false : on, set: { on: "$toggle" } },
      { type: "button", label: "+1", set: { n: "$inc", label: "{{state.n}}" } },
      ...(shown(on) ? [text("on")] : []),
      ...(typeof n === "number" && n > 2 ? [text("big")] : []),
      ...(label !== undefined && label !== null ? [text("labelled")] : []),
    ]);
  };

  /** Real: the shared store holds JSON strings per key, like `state:{id}` / `state:{id}#{i}`. */
  type Real = { store: Map<Scope, string> };
  const layer = (r: Real, s: Scope): Obj => JSON.parse(r.store.get(s) ?? "{}");
  const merged = (r: Real, p: Scope) =>
    mergeData([config.state, ...(p === "instance" ? ["widget", "instance"] : ["widget"]).map((s) => layer(r, s as Scope))]);

  class SetPatch implements fc.Command<Model, Real> {
    constructor(readonly scope: Scope, readonly patch: Obj) {}
    check = () => true;
    run(m: Model, r: Real) {
      // Operators read the merged state the patching placement sees.
      const modelCurrent = Object.fromEntries(KEYS.map((k) => [k, eff(m, this.scope, k)]));
      hostPatch(m[this.scope], modelCurrent, this.patch);
      const l = layer(r, this.scope);
      hostPatch(l, merged(r, this.scope), this.patch);
      r.store.set(this.scope, JSON.stringify(l));
      invariant(m, r);
    }
    toString = () => `SetPatch(${this.scope}, ${JSON.stringify(this.patch)})`;
  }
  class ClearScope implements fc.Command<Model, Real> {
    constructor(readonly scope: Scope) {}
    check = () => true;
    run(m: Model, r: Real) {
      m[this.scope] = {};
      r.store.delete(this.scope);
      invariant(m, r);
    }
    toString = () => `ClearScope(${this.scope})`;
  }
  const render = (r: Real, p: Scope) =>
    resolveConfig(config, { nowMs: 0, locale: "en", instance: p === "instance" ? "i1" : null, state: merged(r, p) });
  /** Invariant after every step: both placements render what the model predicts. */
  const invariant = (m: Model, r: Real) => {
    for (const p of ["widget", "instance"] as const) expect(render(r, p)).toStrictEqual({ version: 1, small: predict(m, p) });
  };

  class Resolve implements fc.Command<Model, Real> {
    constructor(readonly placement: Scope) {}
    check = () => true;
    run(m: Model, r: Real) {
      expect(render(r, this.placement)).toStrictEqual({ version: 1, small: predict(m, this.placement) });
    }
    toString = () => `Resolve(${this.placement})`;
  }

  const scope = fc.constantFrom<Scope>("widget", "instance");
  const op = fc.oneof(
    fc.constantFrom("$toggle", "$inc", "$dec", null, true, false, "", "x"),
    fc.integer({ min: -3, max: 6 }),
  );
  const patch = fc.dictionary(fc.constantFrom(...KEYS), op, { minKeys: 1, maxKeys: 3 });
  const commands = fc.commands(
    [
      fc.tuple(scope, patch).map(([s, p]) => new SetPatch(s, p)),
      scope.map((s) => new ClearScope(s)),
      scope.map((s) => new Resolve(s)),
    ],
    { maxCommands: 30 },
  );

  // Given generated set / clear / resolve sequences, when run on the store and a model, then both placements render as the model predicts after every step.
  it("rendered output always matches the model's precedence lookup", () => {
    fc.assert(
      fc.property(commands, (cmds) => {
        fc.modelRun(() => ({ model: { widget: {}, instance: {} }, real: { store: new Map() } }), cmds);
      }),
      { numRuns: 150 },
    );
  });
});
