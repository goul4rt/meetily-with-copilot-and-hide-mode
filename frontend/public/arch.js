// Renderizador local de diagramas arquiteturais (estilo Archify: JSON tipado -> SVG/HTML interativo).
// Sem dependências externas, compatível com CSP 'self' e janelas content_protected do Tauri.
(function (global) {
  const SVG_NS = 'http://www.w3.org/2000/svg';

  const KINDS = {
    client:   { accent: '#38bdf8', badge: 'CLIENT' },
    gateway:  { accent: '#818cf8', badge: 'GATEWAY' },
    service:  { accent: '#34d399', badge: 'SERVICE' },
    queue:    { accent: '#fbbf24', badge: 'QUEUE' },
    worker:   { accent: '#fb923c', badge: 'WORKER' },
    cache:    { accent: '#f472b6', badge: 'CACHE' },
    db:       { accent: '#60a5fa', badge: 'DATA' },
    external: { accent: '#94a3b8', badge: 'EXT' },
  };

  function kindMeta(kind) {
    return KINDS[(kind || '').toLowerCase()] || KINDS.service;
  }

  function svgEl(tag, attrs) {
    const el = document.createElementNS(SVG_NS, tag);
    if (attrs) {
      Object.keys(attrs).forEach((k) => {
        if (attrs[k] !== undefined && attrs[k] !== null) el.setAttribute(k, String(attrs[k]));
      });
    }
    return el;
  }

  function truncate(str, max) {
    const s = String(str || '').trim();
    return s.length > max ? s.slice(0, max - 1) + '…' : s;
  }

  function parseSpec(raw) {
    const trimmed = String(raw || '').trim();
    if (!trimmed) return null;
    let jsonStr = trimmed;
    const first = trimmed.indexOf('{');
    const last = trimmed.lastIndexOf('}');
    if (first === -1 || last <= first) return null;
    jsonStr = trimmed.slice(first, last + 1);
    try {
      const data = JSON.parse(jsonStr);
      if (!data || !Array.isArray(data.nodes) || !data.nodes.length) return null;
      const nodes = [];
      const seen = new Set();
      data.nodes.forEach((n, idx) => {
        if (!n || typeof n !== 'object') return;
        const id = String(n.id || ('n' + idx)).trim();
        if (!id || seen.has(id)) return;
        seen.add(id);
        nodes.push({
          id,
          label: String(n.label || id).trim(),
          sub: String(n.sub || '').trim(),
          kind: String(n.kind || 'service').toLowerCase(),
          group: String(n.group || '').trim(),
          detail: String(n.detail || '').trim(),
        });
      });
      if (!nodes.length) return null;
      const edges = Array.isArray(data.edges)
        ? data.edges
            .filter((e) => e && seen.has(String(e.from)) && seen.has(String(e.to)) && e.from !== e.to)
            .map((e) => ({
              from: String(e.from),
              to: String(e.to),
              label: String(e.label || '').trim(),
              style: String(e.style || 'solid').toLowerCase() === 'dashed' ? 'dashed' : 'solid',
            }))
        : [];
      const groups = Array.isArray(data.groups)
        ? data.groups
            .filter((g) => g && g.id)
            .map((g) => ({ id: String(g.id).trim(), label: String(g.label || g.id).trim() }))
        : [];
      return {
        title: String(data.title || 'Fluxo arquitetural').trim(),
        direction: String(data.direction || 'LR').toUpperCase(),
        groups,
        nodes,
        edges,
      };
    } catch (_) {
      return null;
    }
  }

  function layoutSpec(spec) {
    const NODE_W = 152;
    const NODE_H = 56;
    const COL_GAP = 64;
    const ROW_GAP = 22;
    const GROUP_PAD_X = 14;
    const GROUP_PAD_TOP = 30;
    const GROUP_PAD_BOT = 14;
    const MARGIN = 18;

    let columns = [];
    const groupMeta = new Map();
    spec.groups.forEach((g) => groupMeta.set(g.id, g.label));

    if (spec.groups.length > 0) {
      const buckets = new Map();
      spec.groups.forEach((g) => buckets.set(g.id, []));
      const extra = [];
      spec.nodes.forEach((n) => {
        if (n.group && buckets.has(n.group)) buckets.get(n.group).push(n);
        else extra.push(n);
      });
      spec.groups.forEach((g) => {
        const list = buckets.get(g.id);
        if (list.length) columns.push({ id: g.id, label: g.label, nodes: list });
      });
      if (extra.length) columns.push({ id: '_extra', label: 'Outros', nodes: extra });
    } else {
      // Sem grupos explícitos: calcula camadas topológicas por BFS.
      const indeg = new Map();
      const adj = new Map();
      spec.nodes.forEach((n) => { indeg.set(n.id, 0); adj.set(n.id, []); });
      spec.edges.forEach((e) => {
        adj.get(e.from).push(e.to);
        indeg.set(e.to, (indeg.get(e.to) || 0) + 1);
      });
      const depth = new Map();
      const q = [];
      spec.nodes.forEach((n) => {
        if (indeg.get(n.id) === 0) { depth.set(n.id, 0); q.push(n.id); }
      });
      if (!q.length) { depth.set(spec.nodes[0].id, 0); q.push(spec.nodes[0].id); }
      let head = 0;
      while (head < q.length) {
        const u = q[head++];
        const d = depth.get(u);
        for (const v of adj.get(u)) {
          if (!depth.has(v) || depth.get(v) < d + 1) {
            if (d + 1 <= spec.nodes.length) {
              depth.set(v, d + 1);
              q.push(v);
            }
          }
        }
      }
      const maxD = Math.max(0, ...Array.from(depth.values()));
      const buckets = Array.from({ length: maxD + 1 }, () => []);
      spec.nodes.forEach((n) => {
        const d = depth.has(n.id) ? depth.get(n.id) : maxD;
        buckets[d].push(n);
      });
      columns = buckets
        .map((nodes, i) => ({ id: 'layer_' + i, label: 'Camada ' + (i + 1), nodes }))
        .filter((c) => c.nodes.length);
    }

    const maxRows = Math.max(1, ...columns.map((c) => c.nodes.length));
    const colHeight = maxRows * NODE_H + (maxRows - 1) * ROW_GAP;
    const positionedNodes = new Map();
    const positionedGroups = [];

    columns.forEach((col, cIdx) => {
      const gx = MARGIN + cIdx * (NODE_W + GROUP_PAD_X * 2 + COL_GAP);
      const gy = MARGIN;
      const gw = NODE_W + GROUP_PAD_X * 2;
      const gh = GROUP_PAD_TOP + colHeight + GROUP_PAD_BOT;
      positionedGroups.push({ id: col.id, label: col.label, x: gx, y: gy, w: gw, h: gh, col: cIdx });

      const usedH = col.nodes.length * NODE_H + (col.nodes.length - 1) * ROW_GAP;
      const startY = gy + GROUP_PAD_TOP + (colHeight - usedH) / 2;
      col.nodes.forEach((node, rIdx) => {
        const x = gx + GROUP_PAD_X;
        const y = startY + rIdx * (NODE_H + ROW_GAP);
        positionedNodes.set(node.id, {
          ...node,
          col: cIdx,
          row: rIdx,
          x,
          y,
          w: NODE_W,
          h: NODE_H,
          cx: x + NODE_W / 2,
          cy: y + NODE_H / 2,
        });
      });
    });

    const totalW =
      MARGIN * 2 +
      columns.length * (NODE_W + GROUP_PAD_X * 2) +
      Math.max(0, columns.length - 1) * COL_GAP;
    const totalH = MARGIN * 2 + GROUP_PAD_TOP + colHeight + GROUP_PAD_BOT + 18;

    const positionedEdges = spec.edges.map((e, idx) => {
      const a = positionedNodes.get(e.from);
      const b = positionedNodes.get(e.to);
      let d = '';
      let lx = 0;
      let ly = 0;

      if (a.col === b.col) {
        // Mesma coluna: arco elegante pelo lado direito do nó.
        const sx = a.x + a.w;
        const sy = a.cy;
        const tx = b.x + b.w;
        const ty = b.cy;
        const bulge = 26 + (idx % 2) * 10;
        d = `M ${sx} ${sy} C ${sx + bulge} ${sy}, ${tx + bulge} ${ty}, ${tx} ${ty}`;
        lx = sx + bulge * 0.78;
        ly = (sy + ty) / 2;
      } else if (a.col < b.col) {
        const sx = a.x + a.w;
        const sy = a.cy;
        const tx = b.x;
        const ty = b.cy;
        const span = b.col - a.col;
        if (span === 1) {
          const dx = Math.max(24, (tx - sx) * 0.45);
          d = `M ${sx} ${sy} C ${sx + dx} ${sy}, ${tx - dx} ${ty}, ${tx} ${ty}`;
          lx = (sx + tx) / 2;
          ly = (sy + ty) / 2 - 6;
        } else {
          // Salta colunas: curva suave por cima/baixo para não cruzar nós intermediários.
          const lift = (idx % 2 === 0 ? -1 : 1) * (36 + span * 10);
          const cy = Math.min(sy, ty) + lift;
          const mx = (sx + tx) / 2;
          d = `M ${sx} ${sy} Q ${mx} ${cy}, ${tx} ${ty}`;
          lx = mx;
          ly = 0.25 * sy + 0.5 * cy + 0.25 * ty;
        }
      } else {
        // Retorno (direita -> esquerda): arco por baixo.
        const sx = a.x;
        const sy = a.y + a.h - 10;
        const tx = b.x + b.w;
        const ty = b.y + b.h - 10;
        const cy = Math.max(a.y + a.h, b.y + b.h) + 28;
        const mx = (sx + tx) / 2;
        d = `M ${sx} ${sy} Q ${mx} ${cy}, ${tx} ${ty}`;
        lx = mx;
        ly = 0.25 * sy + 0.5 * cy + 0.25 * ty + 2;
      }

      return { ...e, idx, d, lx, ly };
    });

    return {
      width: totalW,
      height: totalH,
      groups: positionedGroups,
      nodes: Array.from(positionedNodes.values()),
      edges: positionedEdges,
    };
  }

  function buildSvg(spec, layout, markerPrefix) {
    const prefix = markerPrefix || ('arch_' + Math.random().toString(36).slice(2, 7));
    const svg = svgEl('svg', {
      xmlns: SVG_NS,
      viewBox: `0 0 ${layout.width} ${layout.height}`,
      width: layout.width,
      height: layout.height,
      class: 'arch-svg',
    });

    const defs = svgEl('defs');
    const makeMarker = (id, color) => {
      const m = svgEl('marker', {
        id,
        viewBox: '0 0 10 10',
        refX: '8.5',
        refY: '5',
        markerWidth: '6.5',
        markerHeight: '6.5',
        orient: 'auto-start-reverse',
      });
      m.append(svgEl('path', { d: 'M 0 1 L 9 5 L 0 9 z', fill: color }));
      return m;
    };
    defs.append(makeMarker(prefix + '_arrow', '#7c8599'));
    defs.append(makeMarker(prefix + '_arrow_hi', '#7fb0ff'));
    svg.append(defs);

    // Fundo das camadas/grupos
    const gGroups = svgEl('g', { class: 'arch-groups' });
    layout.groups.forEach((g) => {
      const gg = svgEl('g', { class: 'arch-group' });
      gg.append(svgEl('rect', {
        x: g.x, y: g.y, width: g.w, height: g.h, rx: 10,
        fill: '#131417', stroke: '#272a32', 'stroke-width': 1,
      }));
      const label = svgEl('text', {
        x: g.x + 12, y: g.y + 18,
        fill: '#8e96a8', 'font-size': 10, 'font-weight': 600,
        'letter-spacing': '0.05em',
        'font-family': '-apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif',
      });
      label.textContent = truncate(g.label.toUpperCase(), 22);
      gg.append(label);
      gGroups.append(gg);
    });
    svg.append(gGroups);

    // Conexões
    const gEdges = svgEl('g', { class: 'arch-edges' });
    layout.edges.forEach((e) => {
      const ge = svgEl('g', {
        class: 'arch-edge',
        'data-from': e.from,
        'data-to': e.to,
      });
      const path = svgEl('path', {
        d: e.d,
        fill: 'none',
        stroke: '#647087',
        'stroke-width': 1.5,
        'stroke-dasharray': e.style === 'dashed' ? '5 4' : null,
        'marker-end': `url(#${prefix}_arrow)`,
      });
      ge.append(path);
      if (e.label) {
        const text = truncate(e.label, 18);
        const tw = Math.max(30, text.length * 6.2 + 10);
        ge.append(svgEl('rect', {
          x: e.lx - tw / 2, y: e.ly - 8, width: tw, height: 15, rx: 4,
          fill: '#0b0c0e', stroke: '#2a2e38', 'stroke-width': 0.8,
        }));
        const lbl = svgEl('text', {
          x: e.lx, y: e.ly + 2.5,
          'text-anchor': 'middle',
          fill: '#c7cfde', 'font-size': 9.5,
          'font-family': 'ui-monospace, SFMono-Regular, Menlo, monospace',
        });
        lbl.textContent = text;
        ge.append(lbl);
      }
      gEdges.append(ge);
    });
    svg.append(gEdges);

    // Nós
    const gNodes = svgEl('g', { class: 'arch-nodes' });
    layout.nodes.forEach((n) => {
      const meta = kindMeta(n.kind);
      const gn = svgEl('g', {
        class: 'arch-node',
        'data-id': n.id,
        style: 'cursor: pointer',
      });
      gn.append(svgEl('rect', {
        x: n.x, y: n.y, width: n.w, height: n.h, rx: 8,
        fill: '#1b1d22', stroke: '#323642', 'stroke-width': 1.2,
        class: 'arch-node-box',
      }));
      // Barra de acento à esquerda
      gn.append(svgEl('rect', {
        x: n.x, y: n.y + 6, width: 3.5, height: n.h - 12, rx: 2,
        fill: meta.accent,
      }));
      // Badge do tipo
      const badge = svgEl('text', {
        x: n.x + 11, y: n.y + 15,
        fill: meta.accent, 'font-size': 8.5, 'font-weight': 700,
        'letter-spacing': '0.06em',
        'font-family': 'ui-monospace, SFMono-Regular, Menlo, monospace',
      });
      badge.textContent = meta.badge;
      gn.append(badge);

      // Rótulo principal
      const title = svgEl('text', {
        x: n.x + 11, y: n.y + 32,
        fill: '#f4f5f7', 'font-size': 12, 'font-weight': 600,
        'font-family': '-apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif',
      });
      title.textContent = truncate(n.label, 21);
      gn.append(title);

      // Subtítulo (tecnologia / protocolo)
      if (n.sub) {
        const sub = svgEl('text', {
          x: n.x + 11, y: n.y + 46,
          fill: '#9aa2b4', 'font-size': 10,
          'font-family': 'ui-monospace, SFMono-Regular, Menlo, monospace',
        });
        sub.textContent = truncate(n.sub, 23);
        gn.append(sub);
      }
      gNodes.append(gn);
    });
    svg.append(gNodes);

    return { svg, prefix };
  }

  function escapeHtml(s) {
    return String(s || '')
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;');
  }

  // Gera um HTML autocontido estilo Archify (pan/zoom, tema claro/escuro, path-tracing e export SVG).
  function buildStandaloneHtml(spec, svgMarkup) {
    const safeTitle = escapeHtml(spec.title);
    const specJson = JSON.stringify(spec).replace(/</g, '\\u003c');
    return `<!DOCTYPE html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${safeTitle}</title>
<style>
  :root { --bg:#0d0e11; --panel:#16181d; --line:#292d38; --text:#f2f4f8; --muted:#9aa2b4; --accent:#7fb0ff; }
  body.light { --bg:#f5f6f8; --panel:#ffffff; --line:#d8dde6; --text:#181a1f; --muted:#5c6475; --accent:#1f5fbf; }
  * { box-sizing:border-box; }
  body { margin:0; background:var(--bg); color:var(--text); font:13px/1.45 -apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif; height:100vh; display:flex; flex-direction:column; overflow:hidden; }
  header { display:flex; align-items:center; gap:10px; padding:10px 16px; background:var(--panel); border-bottom:1px solid var(--line); }
  header h1 { margin:0; font-size:15px; font-weight:600; flex:1; }
  button { background:transparent; color:var(--text); border:1px solid var(--line); border-radius:6px; padding:5px 10px; font:inherit; font-size:12px; cursor:pointer; }
  button:hover { border-color:var(--accent); color:var(--accent); }
  #stage { flex:1; position:relative; overflow:hidden; cursor:grab; }
  #stage:active { cursor:grabbing; }
  #viewport { transform-origin:0 0; position:absolute; top:24px; left:24px; }
  #detail { padding:10px 16px; background:var(--panel); border-top:1px solid var(--line); min-height:46px; display:flex; align-items:center; gap:12px; }
  #detail .badge { font:600 10px/1 ui-monospace,monospace; padding:3px 7px; border-radius:4px; background:rgba(127,176,255,.15); color:var(--accent); text-transform:uppercase; }
  #detail .muted { color:var(--muted); }
  .dim { opacity:0.22; transition:opacity .15s; }
  .hi rect.arch-node-box { stroke:#7fb0ff !important; stroke-width:2 !important; }
  .hi-edge path { stroke:#7fb0ff !important; stroke-width:2.3 !important; }
</style>
</head>
<body>
<header>
  <h1>${safeTitle}</h1>
  <button id="zoomIn">+ Zoom</button>
  <button id="zoomOut">- Zoom</button>
  <button id="reset">Resetar</button>
  <button id="theme">Tema</button>
  <button id="dlSvg">Baixar SVG</button>
</header>
<div id="stage"><div id="viewport">${svgMarkup}</div></div>
<div id="detail"><span class="muted">Clique em qualquer bloco para destacar o fluxo e ver o argumento técnico. Arraste para mover e use o scroll para zoom.</span></div>
<script>
const SPEC = ${specJson};
const stage = document.getElementById('stage');
const vp = document.getElementById('viewport');
const detail = document.getElementById('detail');
const svg = vp.querySelector('svg');
let scale = 1, tx = 0, ty = 0, drag = null, active = null;
function apply() { vp.style.transform = 'translate(' + tx + 'px,' + ty + 'px) scale(' + scale + ')'; }
stage.addEventListener('wheel', (e) => {
  e.preventDefault();
  scale = Math.max(0.4, Math.min(2.8, scale * (e.deltaY < 0 ? 1.1 : 0.91)));
  apply();
}, { passive: false });
stage.addEventListener('pointerdown', (e) => {
  if (e.target.closest('.arch-node')) return;
  drag = { x: e.clientX - tx, y: e.clientY - ty };
});
window.addEventListener('pointermove', (e) => { if (!drag) return; tx = e.clientX - drag.x; ty = e.clientY - drag.y; apply(); });
window.addEventListener('pointerup', () => { drag = null; });
function selectNode(id) {
  active = active === id ? null : id;
  const nodes = svg.querySelectorAll('.arch-node');
  const edges = svg.querySelectorAll('.arch-edge');
  if (!active) {
    nodes.forEach((n) => n.classList.remove('dim', 'hi'));
    edges.forEach((e) => e.classList.remove('dim', 'hi-edge'));
    detail.innerHTML = '<span class="muted">Clique em qualquer bloco para destacar o fluxo e ver o argumento técnico.</span>';
    return;
  }
  const connected = new Set([active]);
  edges.forEach((e) => {
    const hit = e.dataset.from === active || e.dataset.to === active;
    e.classList.toggle('hi-edge', hit);
    e.classList.toggle('dim', !hit);
    if (hit) { connected.add(e.dataset.from); connected.add(e.dataset.to); }
  });
  nodes.forEach((n) => {
    n.classList.toggle('hi', n.dataset.id === active);
    n.classList.toggle('dim', !connected.has(n.dataset.id));
  });
  const info = SPEC.nodes.find((n) => n.id === active);
  if (info) {
    detail.innerHTML = '';
    const b = document.createElement('span'); b.className = 'badge'; b.textContent = info.kind || 'node';
    const s = document.createElement('strong'); s.textContent = info.label + (info.sub ? ' (' + info.sub + ')' : '');
    const t = document.createElement('span'); t.textContent = info.detail || 'Sem detalhes adicionais.';
    detail.append(b, s, t);
  }
}
svg.querySelectorAll('.arch-node').forEach((n) => n.addEventListener('click', () => selectNode(n.dataset.id)));
document.getElementById('zoomIn').onclick = () => { scale = Math.min(2.8, scale * 1.18); apply(); };
document.getElementById('zoomOut').onclick = () => { scale = Math.max(0.4, scale * 0.85); apply(); };
document.getElementById('reset').onclick = () => { scale = 1; tx = 0; ty = 0; active = null; selectNode(null); apply(); };
document.getElementById('theme').onclick = () => document.body.classList.toggle('light');
document.getElementById('dlSvg').onclick = () => {
  const blob = new Blob([svg.outerHTML], { type: 'image/svg+xml;charset=utf-8' });
  const a = document.createElement('a'); a.href = URL.createObjectURL(blob);
  a.download = (SPEC.title || 'arquitetura').toLowerCase().replace(/[^a-z0-9]+/g, '-') + '.svg';
  a.click();
};
</script>
</body>
</html>`;
  }

  function renderWidget(raw, opts) {
    const options = opts || {};
    const wrap = document.createElement('div');
    wrap.className = 'arch-card';

    const spec = parseSpec(raw);
    if (!spec) {
      const pending = document.createElement('div');
      pending.className = 'arch-pending';
      pending.textContent = options.done
        ? 'Não consegui montar o desenho (JSON incompleto).'
        : 'Desenhando fluxo arquitetural…';
      wrap.append(pending);
      return wrap;
    }

    const layout = layoutSpec(spec);
    const { svg, prefix } = buildSvg(spec, layout);

    // Cabeçalho + ações
    const bar = document.createElement('div');
    bar.className = 'arch-bar';
    const title = document.createElement('span');
    title.className = 'arch-title';
    title.textContent = spec.title;
    const tools = document.createElement('div');
    tools.className = 'arch-tools';

    const btnCopy = document.createElement('button');
    btnCopy.type = 'button';
    btnCopy.className = 'arch-btn';
    btnCopy.textContent = 'Copiar SVG';
    btnCopy.addEventListener('click', () => {
      const markup = svg.outerHTML;
      if (options.onCopySvg) options.onCopySvg(markup);
      else if (navigator.clipboard) navigator.clipboard.writeText(markup).catch(() => {});
    });

    const btnHtml = document.createElement('button');
    btnHtml.type = 'button';
    btnHtml.className = 'arch-btn';
    btnHtml.textContent = 'Salvar HTML';
    btnHtml.addEventListener('click', () => {
      const html = buildStandaloneHtml(spec, svg.outerHTML);
      if (options.onSaveHtml) options.onSaveHtml(spec.title, html);
    });

    tools.append(btnCopy, btnHtml);
    bar.append(title, tools);
    wrap.append(bar);

    // Canvas SVG rolável
    const canvas = document.createElement('div');
    canvas.className = 'arch-canvas';
    canvas.append(svg);
    wrap.append(canvas);

    // Rodapé de detalhes do nó clicado
    const detail = document.createElement('div');
    detail.className = 'arch-detail';
    detail.textContent = 'Clique em um bloco para destacar o fluxo e ver o argumento técnico.';
    wrap.append(detail);

    // Interatividade (path-tracing estilo Archify)
    let activeId = null;
    function selectNode(id) {
      activeId = activeId === id ? null : id;
      const nodes = svg.querySelectorAll('.arch-node');
      const edges = svg.querySelectorAll('.arch-edge');
      if (!activeId) {
        nodes.forEach((n) => n.classList.remove('dim', 'hi'));
        edges.forEach((e) => {
          e.classList.remove('dim', 'hi-edge');
          const p = e.querySelector('path');
          if (p) p.setAttribute('marker-end', `url(#${prefix}_arrow)`);
        });
        detail.textContent = 'Clique em um bloco para destacar o fluxo e ver o argumento técnico.';
        return;
      }
      const connected = new Set([activeId]);
      edges.forEach((e) => {
        const hit = e.getAttribute('data-from') === activeId || e.getAttribute('data-to') === activeId;
        e.classList.toggle('hi-edge', hit);
        e.classList.toggle('dim', !hit);
        const p = e.querySelector('path');
        if (p) p.setAttribute('marker-end', `url(#${prefix}_${hit ? 'arrow_hi' : 'arrow'})`);
        if (hit) {
          connected.add(e.getAttribute('data-from'));
          connected.add(e.getAttribute('data-to'));
        }
      });
      nodes.forEach((n) => {
        const nid = n.getAttribute('data-id');
        n.classList.toggle('hi', nid === activeId);
        n.classList.toggle('dim', !connected.has(nid));
      });
      const info = spec.nodes.find((n) => n.id === activeId);
      if (info) {
        detail.replaceChildren();
        const strong = document.createElement('strong');
        strong.textContent = info.label + (info.sub ? ' (' + info.sub + ')' : '') + ': ';
        detail.append(strong, document.createTextNode(info.detail || 'Componente da arquitetura.'));
      }
    }

    svg.querySelectorAll('.arch-node').forEach((n) => {
      n.addEventListener('click', () => selectNode(n.getAttribute('data-id')));
    });

    return wrap;
  }

  global.MeetilyArch = {
    parseSpec,
    renderWidget,
    buildStandaloneHtml,
  };
})(window);
