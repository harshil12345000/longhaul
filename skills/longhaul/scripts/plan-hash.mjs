// plan-hash.mjs: the one definition of the plan hash, shared by lh.mjs and render-report.mjs.
// The hash covers plan.md bytes plus the definition fields of every unit in units.json.
// Runtime fields (status, attempts, verified) are not part of it.
import crypto from 'node:crypto';

export const DEF_FIELDS = ['id', 'kind', 'parent', 'title', 'goal', 'steps', 'success_criteria', 'depends_on', 'children', 'done_when', 'risk', 'tags', 'debate', 'owner', 'estimate', 'max_attempts', 'key'];

export function canon(v) {
  if (Array.isArray(v)) return v.map(canon);
  if (v && typeof v === 'object') {
    const o = {};
    for (const k of Object.keys(v).sort()) o[k] = canon(v[k]);
    return o;
  }
  return v;
}

export function unitDef(u) {
  const o = {};
  for (const f of DEF_FIELDS) if (u[f] !== undefined) o[f] = u[f];
  return canon(o);
}

export function planHashFrom(planMdBuffer, units) {
  const body = JSON.stringify({ goal: units.goal, success_criteria: units.success_criteria, units: units.units.map(unitDef) });
  return crypto.createHash('sha256').update(Buffer.concat([planMdBuffer, Buffer.from('\n--units--\n' + body)])).digest('hex');
}
