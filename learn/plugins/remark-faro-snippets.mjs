import fs from 'node:fs';
import path from 'node:path';

const SNIPPET_RE = /^\[!code-([a-z0-9_-]+)\[([^\]]*)\]\(([^)]+)\)\]$/i;
const PREFIX_RE = /^\[!code-([a-z0-9_-]+)$/i;

/**
 * Remark plugin resolving DocFX-style verified snippet includes:
 *   [!code-faro[orders.faro](../../../snippets/first-spec/.faro/app/orders.faro#Flow)]
 *   [!code-toml[faro.toml](../../../snippets/first-spec/faro.toml)]
 * Throws at build time if a snippet file or #region is missing, keeping docs 100% synced with code.
 */
export function remarkFaroSnippets() {
  return (tree, file) => {
    const fileDir = file.dirname || (file.path ? path.dirname(file.path) : process.cwd());
    visitNode(tree, fileDir);
  };
}

function parseSnippetParagraph(child) {
  if (child.type !== 'paragraph' || !Array.isArray(child.children) || child.children.length === 0) {
    return null;
  }

  if (child.children.length === 1 && child.children[0].type === 'text') {
    const raw = child.children[0].value.trim();
    const match = SNIPPET_RE.exec(raw);
    if (match) {
      return { rawLang: match[1], title: match[2], spec: match[3] };
    }
    if (raw.startsWith('[!code-')) {
      throw new Error(`[remark-faro-snippets] Malformed snippet directive: ${raw}`);
    }
    return null;
  }

  if (
    child.children.length === 3 &&
    child.children[0].type === 'text' &&
    child.children[1].type === 'link' &&
    child.children[2].type === 'text' &&
    child.children[2].value.trim() === ']'
  ) {
    const prefixMatch = PREFIX_RE.exec(child.children[0].value.trim());
    if (prefixMatch) {
      const linkNode = child.children[1];
      const title = extractPlainText(linkNode).trim();
      const spec = decodeURIComponent(linkNode.url || '').trim();
      return { rawLang: prefixMatch[1], title, spec };
    }
  }

  if (child.children[0].type === 'text' && child.children[0].value.trim().startsWith('[!code-')) {
    throw new Error(
      `[remark-faro-snippets] Unparsed snippet directive starting with "${child.children[0].value.trim()}"`
    );
  }

  return null;
}

function extractPlainText(node) {
  if (!node) return '';
  if (typeof node.value === 'string') return node.value;
  if (Array.isArray(node.children)) {
    return node.children.map(extractPlainText).join('');
  }
  return '';
}

function visitNode(node, fileDir) {
  if (!node || !Array.isArray(node.children)) {
    return;
  }

  for (let i = 0; i < node.children.length; i++) {
    const child = node.children[i];
    const parsed = parseSnippetParagraph(child);
    if (parsed) {
      const { rawLang, title, spec } = parsed;
      const [relPath, regionName] = spec.split('#');
      const absPath = path.resolve(fileDir, relPath);
      if (!fs.existsSync(absPath)) {
        throw new Error(`[remark-faro-snippets] Missing snippet file: ${absPath} (referenced from ${fileDir})`);
      }

      const content = fs.readFileSync(absPath, 'utf8');
      const code = regionName
        ? extractRegion(content, regionName, absPath)
        : stripRegionMarkers(content);
      const lang = normalizeLang(rawLang);
      const meta = title ? `title="${title}"` : `title="${path.basename(absPath)}"`;

      node.children[i] = {
        type: 'code',
        lang,
        meta,
        value: code,
      };
      continue;
    }

    visitNode(child, fileDir);
  }
}

function normalizeLang(rawLang) {
  const lower = rawLang.toLowerCase();
  if (lower === 'faro') return 'faro';
  if (lower === 'sh' || lower === 'shell') return 'bash';
  return lower;
}

function stripRegionMarkers(content) {
  return content
    .replace(/\r\n/g, '\n')
    .split('\n')
    .filter((l) => !/^\s*(?:\/\/\s*)?#(end)?region\b/.test(l))
    .join('\n')
    .trimEnd();
}

function extractRegion(content, regionName, absPath) {
  const lines = content.replace(/\r\n/g, '\n').split('\n');
  const startRe = new RegExp(`^\\s*(?://\\s*)?#region\\s+${escapeRe(regionName)}\\s*$`);
  const endRe = /^\s*(?:\/\/\s*)?#endregion\b/;

  let startIdx = -1;
  let endIdx = -1;
  for (let i = 0; i < lines.length; i++) {
    if (startIdx < 0) {
      if (startRe.test(lines[i])) {
        startIdx = i + 1;
      }
    } else if (endRe.test(lines[i])) {
      endIdx = i;
      break;
    }
  }

  if (startIdx < 0 || endIdx < 0) {
    throw new Error(`[remark-faro-snippets] Region '#region ${regionName}' not found in ${absPath}`);
  }

  const slice = lines.slice(startIdx, endIdx).filter((l) => !/^\s*(?:\/\/\s*)?#(end)?region\b/.test(l));
  let minIndent = Infinity;
  for (const line of slice) {
    if (line.trim().length > 0) {
      const indent = line.match(/^\s*/)[0].length;
      if (indent < minIndent) minIndent = indent;
    }
  }

  if (!Number.isFinite(minIndent)) minIndent = 0;
  return slice.map((l) => l.slice(minIndent)).join('\n').trimEnd();
}

function escapeRe(s) {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}
