// Markdown to HTML for chat messages. The model's text is untrusted: raw HTML is shown as text, links keep only
// http, https and mailto targets (they open in the system browser through a click handler), images become a
// quiet label (no remote loads). Erasable TypeScript so the test can import it.
import { Marked, type Tokens } from "marked";

export function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c] as string);
}

export function safeHref(href: string): string | null {
  const h = href.trim();
  return /^(https?:\/\/|mailto:)/i.test(h) ? h : null;
}

const md = new Marked({
  gfm: true,
  breaks: false,
  async: false,
  renderer: {
    html({ text }: Tokens.HTML | Tokens.Tag) {
      return escapeHtml(text);
    },
    code({ text, lang }: Tokens.Code) {
      const label = (lang ?? "").trim().split(/\s+/)[0] || "text";
      return (
        `<div class="md-code"><div class="md-code-head"><span class="md-lang">${escapeHtml(label)}</span>` +
        `<button type="button" class="md-copy" data-copy>Copy</button></div>` +
        `<pre tabindex="0"><code>${escapeHtml(text.replace(/\n$/, ""))}</code></pre></div>`
      );
    },
    link({ href, title, tokens }: Tokens.Link) {
      const inner = this.parser.parseInline(tokens);
      const h = safeHref(href);
      if (!h) return inner;
      const t = title ? ` title="${escapeHtml(title)}"` : ` title="${escapeHtml(h)}"`;
      return `<a href="${escapeHtml(h)}"${t} data-external rel="noreferrer">${inner}</a>`;
    },
    image({ text }: Tokens.Image) {
      return `<span class="md-img">${escapeHtml(text || "image")}</span>`;
    },
    checkbox({ checked }: Tokens.Checkbox) {
      return checked ? '<span class="md-task done" aria-label="Done">✓</span> ' : '<span class="md-task" aria-label="Not done"></span> ';
    },
    table(token: Tokens.Table) {
      const cell = (c: Tokens.TableCell) => {
        const tag = c.header ? "th" : "td";
        const align = c.align ? ` style="text-align:${c.align}"` : "";
        return `<${tag}${align}>${this.parser.parseInline(c.tokens)}</${tag}>`;
      };
      const head = `<tr>${token.header.map(cell).join("")}</tr>`;
      const body = token.rows.map((r) => `<tr>${r.map(cell).join("")}</tr>`).join("");
      return `<div class="md-table" tabindex="0"><table><thead>${head}</thead><tbody>${body}</tbody></table></div>`;
    },
  },
});

/** Renders one markdown block (or the open tail) to safe HTML. */
export function renderMarkdown(src: string): string {
  return md.parse(src) as string;
}
