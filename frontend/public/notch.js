// Notch do copiloto (fork local). Fala com src-tauri/src/copilot/mod.rs.
(function () {
  const tauri = window.__TAURI__;
  const $ = (id) => document.getElementById(id);
  if (!tauri) return;
  const { invoke } = tauri.core;
  const { listen } = tauri.event;

  // Fechado é estreito; aberto no canto esquerdo dá folga para ler explicação e código.
  const WIDTH = { closed: 340, open: 640 };
  const HEADER = 34;
  const LABELS = [
    [/^(pergunta|question)$/i, 'q'],
    [/^(puxar|responder|answer)$/i, 'go'],
    [/^(cuidado|não esquecer|careful)$/i, 'warn'],
    [/^(vale perguntar|ask them)$/i, 'ask'],
  ];

  const state = {
    top: 0,
    open: false,
    pinned: false,      // aberto por clique: não fecha sozinho
    recording: false,
    context: null,
    enforced: true,
    revealed: false,
    tips: '',           // última dica útil (não "Nada por agora")
    stale: false,       // depois dela veio um "Nada por agora": não vai para a linha fechada
    tipsBusy: false,
    answer: '',
    answerBusy: false,
    showAnswer: false,
    status: '',
    watch: false,       // copiloto de código olhando a tela
  };
  let statusTimer = 0;

  const nothing = (text) => /^\s*(nada por agora|nothing (for )?now)\.?\s*$/i.test(text || '');
  const clean = (text) => (text || '').replace(/\*\*/g, '').replace(/^#+\s*/gm, '');
  const hidden = () => !state.enforced && !state.revealed;

  function labelKind(label) {
    const hit = LABELS.find(([re]) => re.test(label.trim()));
    return hit ? hit[1] : '';
  }

  // "Rótulo: texto" vira rótulo colorido; "- item" vira tópico.
  function renderTips(text) {
    const box = $('tips');
    box.replaceChildren();
    clean(text).split('\n').forEach((raw) => {
      const line = raw.trim();
      if (!line) return;
      const bullet = line.match(/^[-•]\s+(.*)$/);
      const labeled = line.match(/^([A-Za-zÀ-ú ]{3,20}):\s*(.*)$/);
      const el = document.createElement('div');
      if (bullet) {
        el.className = 'bullet';
        el.textContent = bullet[1];
      } else if (labeled && labelKind(labeled[1])) {
        el.className = 'line';
        const label = document.createElement('span');
        label.className = 'label ' + labelKind(labeled[1]);
        label.textContent = labeled[1];
        el.append(label, labeled[2]);
      } else {
        el.className = 'text';
        el.textContent = line;
      }
      box.append(el);
    });
  }

  // Primeira linha com conteúdo, juntando rótulo solto com a linha seguinte.
  function headlineOf(text) {
    const lines = clean(text).split('\n').map((l) => l.trim()).filter(Boolean);
    if (!lines.length) return null;
    const first = lines[0].match(/^([A-Za-zÀ-ú ]{3,20}):\s*(.*)$/);
    if (first && labelKind(first[1])) {
      return { label: first[1], kind: labelKind(first[1]), text: first[2] || (lines[1] || '').replace(/^[-•]\s+/, '') };
    }
    return { label: '', kind: '', text: lines[0].replace(/^[-•]\s+/, '') };
  }

  function renderHeader() {
    $('dot').className = state.recording ? 'live' : '';
    const mode = state.mode || (state.context ? 'Entrevista' : 'Conversa');
    $('mode').textContent = mode;
    $('mode').className = mode !== 'Conversa' ? 'interview' : '';
    $('thinking').hidden = !(state.tipsBusy || state.answerBusy);
    const headline = $('headline');
    headline.replaceChildren();
    headline.className = '';
    if (hidden()) {
      headline.className = 'bad';
      headline.textContent = 'Captura não bloqueada · conteúdo oculto';
    } else if (state.status) {
      headline.textContent = state.status;
    } else if (state.answerBusy) {
      headline.className = 'muted';
      headline.textContent = 'Escrevendo a resposta…';
    } else if (state.open && state.showAnswer) {
      headline.textContent = 'Resposta pronta';
    } else if (state.open && state.tips) {
      headline.className = 'muted';
      headline.textContent = 'Dica de agora';
    } else if (state.tips && !state.stale) {
      const h = headlineOf(state.tips);
      if (h.label) {
        const label = document.createElement('span');
        label.className = 'label ' + h.kind;
        label.textContent = h.label;
        headline.append(label);
      }
      headline.append(h.text);
    } else {
      headline.className = 'muted';
      headline.textContent = state.tipsBusy ? 'Pensando…' : state.recording ? 'Ouvindo…' : 'Copiloto pronto';
    }
  }

  // Texto com blocos ```lang ... ``` (o último pode estar aberto durante o streaming).
  function splitCode(text) {
    const parts = [];
    const re = /```([A-Za-z0-9_+#.-]*)[ \t]*\n?([\s\S]*?)(?:```|$)/g;
    let last = 0;
    let m;
    while ((m = re.exec(text)) !== null) {
      if (m.index > last) parts.push({ code: false, text: text.slice(last, m.index) });
      parts.push({ code: true, lang: (m[1] || '').trim(), text: m[2].replace(/\n$/, '') });
      last = re.lastIndex;
      if (m[0].length === 0) break;
    }
    if (last < text.length) parts.push({ code: false, text: text.slice(last) });
    return parts;
  }

  // Renderiza **negrito** e `código inline` só via DOM (sem innerHTML).
  function appendInline(parent, text) {
    const re = /(`[^`]+`|\*\*[^*]+\*\*)/g;
    let last = 0;
    let m;
    while ((m = re.exec(text)) !== null) {
      if (m.index > last) parent.append(document.createTextNode(text.slice(last, m.index)));
      const tok = m[0];
      if (tok.startsWith('`')) {
        const code = document.createElement('code');
        code.className = 'inline';
        code.textContent = tok.slice(1, -1);
        parent.append(code);
      } else {
        const strong = document.createElement('strong');
        strong.textContent = tok.slice(2, -2);
        parent.append(strong);
      }
      last = re.lastIndex;
    }
    if (last < text.length) parent.append(document.createTextNode(text.slice(last)));
  }

  function appendMarkdownBlock(box, text) {
    text.split('\n').forEach((raw) => {
      const line = raw.trim();
      if (!line) return;
      const heading = line.match(/^#{1,4}\s+(.*)$/);
      const bullet = line.match(/^[-*•]\s+(.*)$/);
      const ordered = line.match(/^(\d+\.)\s+(.*)$/);
      const el = document.createElement('div');
      if (heading) {
        el.className = 'md-h';
        appendInline(el, heading[1]);
      } else if (bullet) {
        el.className = 'md-li';
        appendInline(el, bullet[1]);
      } else if (ordered) {
        el.className = 'md-ol';
        const num = document.createElement('span');
        num.className = 'md-num';
        num.textContent = ordered[1];
        el.append(num);
        appendInline(el, ordered[2]);
      } else {
        el.className = 'md-p';
        appendInline(el, line);
      }
      box.append(el);
    });
  }

  let answerCode = '';
  let lastAnswerRenderKey = '';
  function renderAnswer(text) {
    const key = (text || '') + '|' + (state.answerBusy ? '1' : '0');
    if (key === lastAnswerRenderKey) return;
    lastAnswerRenderKey = key;
    const box = $('answer');
    box.replaceChildren();
    const parts = splitCode(text || '…');
    answerCode = parts
      .filter((p) => p.code && (p.lang || '').toLowerCase() !== 'arch')
      .map((p) => p.text)
      .join('\n\n');
    parts.forEach((p) => {
      if (p.code && (p.lang || '').toLowerCase() === 'arch' && window.MeetilyArch) {
        const widget = window.MeetilyArch.renderWidget(p.text, {
          done: !state.answerBusy,
          onCopySvg: (svgMarkup) => {
            navigator.clipboard.writeText(svgMarkup)
              .then(() => setStatus('SVG copiado', 3000))
              .catch(() => setStatus('Não consegui copiar o SVG', 5000))
              .finally(layout);
          },
          onSaveHtml: (title, html) => {
            invoke('copilot_save_diagram', { title, html })
              .then((path) => setStatus('Diagrama salvo · ' + path.split('/').pop(), 12000))
              .catch((err) => setStatus('Diagrama: ' + err, 12000))
              .finally(layout);
          },
        });
        box.append(widget);
      } else if (p.code) {
        const wrap = document.createElement('div');
        wrap.className = 'code-wrap';
        if (p.lang) {
          const lang = document.createElement('div');
          lang.className = 'code-lang';
          lang.textContent = p.lang;
          wrap.append(lang);
        }
        const pre = document.createElement('pre');
        pre.className = 'code';
        pre.textContent = p.text;
        wrap.append(pre);
        box.append(wrap);
      } else if (p.text.trim()) {
        appendMarkdownBlock(box, p.text);
      }
    });
    $('copyCode').hidden = !answerCode;
  }

  function renderBody() {
    $('record').textContent = state.recording ? '■ Parar' : '● Gravar';
    $('watch').textContent = state.watch ? 'Código: on' : 'Código: off';
    $('watch').classList.toggle('on', state.watch);
    $('record').classList.toggle('live', state.recording);
    $('warn').hidden = !hidden();
    const show = !hidden();
    $('answerBox').hidden = !(show && state.showAnswer && (state.answer || state.answerBusy));
    renderAnswer(state.answer);
    $('tips').hidden = !show;
    if (show) renderTips(state.tips || (state.recording ? 'Nada por agora. As dicas aparecem aqui.' : 'Comece a gravar para receber dicas.'));
    $('actions').hidden = !show;
  }

  // A janela cresce antes da animação e encolhe depois dela, para nada ser cortado.
  let win = { w: 0, h: 0 };
  let shrinkTimer = 0;
  function setWindow(w, h) {
    if (w === win.w && h === win.h) return;
    win = { w, h };
    invoke('copilot_notch_layout', { width: w, height: h }).then((top) => {
      if (Math.abs(top - state.top) > 0.5) {
        state.top = top;
        layout();
      }
    }).catch(() => {});
  }

  let frame = 0;
  function layout() {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => {
      renderHeader();
      renderBody();
      $('top').style.height = state.top + 'px';
      const island = $('island');
      island.classList.toggle('open', state.open);
      const width = state.open ? WIDTH.open : WIDTH.closed;
      const body = $('body');
      body.style.width = width + 'px';
      const content = state.open ? HEADER + body.offsetHeight : HEADER;
      island.style.width = width + 'px';
      island.style.height = (state.top + content) + 'px';
      clearTimeout(shrinkTimer);
      setWindow(Math.max(width, win.w), Math.max(content, win.h));
      shrinkTimer = setTimeout(() => setWindow(width, content), 320);
    });
  }

  function flash() {
    const island = $('island');
    island.classList.add('flash');
    setTimeout(() => island.classList.remove('flash'), 900);
  }

  function setStatus(text, ttl) {
    state.status = text;
    clearTimeout(statusTimer);
    if (ttl) statusTimer = setTimeout(() => { state.status = ''; layout(); }, ttl);
  }

  function setProtection(protection) {
    state.enforced = !!(protection && protection.notch_enforced);
    if (state.enforced) state.revealed = false;
  }

  listen('copilot-protection', (event) => { setProtection(event.payload); layout(); });
  listen('copilot-context', (event) => { state.context = event.payload; layout(); });
  listen('copilot-mode', (event) => { state.mode = event.payload.label; layout(); });
  listen('copilot-prep', (event) => {
    const p = event.payload;
    if (p.error) setStatus('Roteiro: ' + p.error, 15000);
    else if (p.done) setStatus('Roteiro pronto', 5000);
    else setStatus('Preparando o roteiro…', 0);
    layout();
  });
  listen('copilot-session', (event) => {
    state.recording = !!event.payload.recording;
    if (state.recording) {
      Object.assign(state, { tips: '', answer: '', showAnswer: false, open: false, pinned: false });
      setStatus('', 0);
    }
    layout();
  });

  listen('copilot-tips', (event) => {
    const p = event.payload;
    state.tipsBusy = !p.done;
    if (p.done) {
      if (p.error) {
        setStatus('Dicas: ' + p.error, 15000);
      } else if (nothing(p.text)) {
        state.stale = true;
        // Nada de novo: fecha, a não ser que haja resposta na tela ou foi aberto por clique.
        if (!state.pinned && !state.showAnswer) state.open = false;
      } else if (p.text) {
        state.tips = p.text;
        state.stale = false;
        state.open = true;
        flash();
      }
    } else if (p.text) {
      // Streaming ao vivo: mostra assim que chegam os primeiros tokens úteis,
      // sem esperar o ===RESUMO=== invisível terminar.
      const trimmed = p.text.trim();
      const maybeNothing = /^(nada|nothing)/i.test(trimmed) && trimmed.length < 24;
      if (trimmed.length >= 6 && !maybeNothing && !nothing(trimmed)) {
        state.tips = p.text;
        state.stale = false;
        state.open = true;
      }
    }
    layout();
  });

  listen('copilot-answer', (event) => {
    const p = event.payload;
    if (p.source === 'code') setStatus('', 0);
    state.answerBusy = !p.done;
    state.showAnswer = true;
    state.open = true;
    state.answer = p.error ? p.error : (p.text || '');
    if (p.done) flash();
    layout();
  });

  listen('copilot-note', (event) => {
    const p = event.payload;
    const what = state.context ? 'a análise' : 'as anotações';
    if (p.error) setStatus('Nota: ' + p.error, 20000);
    else if (p.path) setStatus((state.context ? 'Análise salva' : 'Anotações salvas') + ' · ' + p.path.split('/').pop(), 20000);
    else setStatus('Escrevendo ' + what + '…', 0);
    layout();
  });

  function toggle() {
    state.open = !state.open;
    state.pinned = state.open;
    layout();
  }
  $('header').addEventListener('click', toggle);
  $('header').addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') toggle(); });
  $('reveal').addEventListener('click', () => { state.revealed = true; layout(); });
  $('closeAnswer').addEventListener('click', () => { state.showAnswer = false; layout(); });
  $('ask').addEventListener('click', () => {
    $('ask').disabled = true;
    invoke('copilot_ask', { question: null, context: null }).catch(() => {}).finally(() => { $('ask').disabled = false; });
  });
  $('arch').addEventListener('click', () => {
    $('arch').disabled = true;
    invoke('copilot_arch', { question: null, context: null }).catch(() => {}).finally(() => { $('arch').disabled = false; });
  });
  $('refresh').addEventListener('click', () => {
    state.tipsBusy = true;
    layout();
    invoke('copilot_tips_now').catch((error) => { state.tipsBusy = false; setStatus(String(error), 10000); layout(); });
  });
  $('panel').addEventListener('click', () => invoke('copilot_show_panel').catch(() => {}));
  $('record').addEventListener('click', () => {
    $('record').disabled = true;
    setStatus(state.recording ? 'Parando a gravação…' : 'Começando a gravar…', 6000);
    layout();
    invoke('copilot_toggle_recording').catch(() => {}).finally(() => setTimeout(() => { $('record').disabled = false; }, 1500));
  });
  $('screen').addEventListener('click', () => {
    $('screen').disabled = true;
    invoke('copilot_read_screen', { answer: true }).catch(() => {}).finally(() => { $('screen').disabled = false; });
  });
  listen('copilot-screen', (event) => {
    const p = event.payload || {};
    if (p.reading) setStatus('Lendo a tela…', 0);
    else if (p.error) setStatus('Tela: ' + p.error, 15000);
    else if (p.cleared) setStatus('', 0);
    else if (p.chars) setStatus((p.selection ? 'Seleção lida' : 'Tela lida') + ' · ' + (p.app || 'app') + ' · ' + p.chars + ' caracteres', 8000);
  });

  listen('copilot-notch-scroll', (event) => {
    const p = event.payload || {};
    const dx = p.dx || 0;
    const dy = p.dy || 0;
    if ((!dx && !dy) || !state.open) return;
    if (dy) {
      const ans = $('answer');
      const body = $('body');
      const target = (!$('answerBox').hidden && ans.scrollHeight > ans.clientHeight) ? ans : body;
      target.scrollBy({ top: dy, behavior: 'smooth' });
    }
    if (dx) {
      document.querySelectorAll('#answer pre.code').forEach((pre) => {
        pre.scrollBy({ left: dx, behavior: 'smooth' });
      });
    }
  });

  listen('copilot-watch', (event) => {
    const p = event.payload || {};
    state.watch = !!p.on;
    if (p.error) setStatus('Código: ' + p.error, 15000);
    else if (p.busy) setStatus(p.source && p.source !== 'texto' ? 'Olhando a tela (' + p.source + ')…' : 'Olhando a tela…', 0);
    else if (p.idle) setStatus('', 0);
    else if (p.answered) setStatus('', 0);
    else setStatus(state.watch ? 'Copiloto de código ligado' : 'Copiloto de código desligado', 4000);
    layout();
  });
  $('watch').addEventListener('click', () => {
    invoke('copilot_watch', { on: !state.watch }).catch((error) => { setStatus(String(error), 10000); layout(); });
  });
  $('printCode').addEventListener('click', () => {
    $('printCode').disabled = true;
    invoke('copilot_watch_print').catch((error) => { setStatus(String(error), 12000); layout(); }).finally(() => { $('printCode').disabled = false; });
  });
  $('copyCode').addEventListener('click', () => {
    if (!answerCode) return;
    navigator.clipboard.writeText(answerCode)
      .then(() => setStatus('Código copiado', 3000))
      .catch(() => setStatus('Não consegui copiar', 5000))
      .finally(layout);
  });

  invoke('copilot_get_state').then((s) => {
    state.recording = s.recording;
    state.watch = !!s.watch;
    state.context = s.context;
    state.mode = s.mode;
    state.top = s.notch_top || 0;
    if (s.tips && !nothing(s.tips)) state.tips = s.tips;
    setProtection(s.protection);
    layout();
  }).catch(() => layout());
})();
