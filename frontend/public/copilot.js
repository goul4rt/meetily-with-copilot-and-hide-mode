// Painel do copiloto (fork local). Fala com src-tauri/src/copilot/mod.rs.
(function () {
  const tauri = window.__TAURI__;
  const $ = (id) => document.getElementById(id);
  if (!tauri) {
    $('tips').textContent = 'Este painel só funciona dentro do app.';
    return;
  }
  const { invoke } = tauri.core;
  const { listen } = tauri.event;

  const textFields = ['endpoint', 'api_key', 'fast_model', 'strong_model', 'watch_fallback_models', 'notes_dir', 'context_root', 'work_root', 'note_style'];
  const checkFields = ['loop_enabled', 'auto_note', 'protect_main_window', 'learn_style', 'middle_click_print'];
  let config = {};
  let revealed = false; // o usuário escolheu ver mesmo sem a proteção confirmada

  function setRecording(recording) {
    $('rec').textContent = recording ? 'gravando' : 'parado';
    $('rec').className = recording ? 'pill live' : 'pill';
    $('record').textContent = recording ? '■ Parar' : '● Gravar';
    $('record').classList.toggle('live', recording);
  }

  function setProtection(protection) {
    const enforced = !!(protection && protection.panel_enforced);
    $('prot').textContent = enforced ? 'fora da captura (confirmado)' : 'captura NÃO bloqueada';
    $('prot').className = enforced ? 'pill ok' : 'pill bad';
    if (enforced) revealed = false;
    $('warn').hidden = enforced || revealed;
    $('content').classList.toggle('masked', !enforced && !revealed);
    if (protection && config.protect_main_window !== undefined) {
      $('mainProt').textContent = config.protect_main_window
        ? (protection.main_enforced
          ? 'Janela principal: fora da captura (confirmado).'
          : 'Janela principal: o sistema NÃO confirmou. Reinicie o app; se continuar assim, trate como visível.')
        : '';
    }
  }

  function setOutput(id, payload, emptyText) {
    const el = $(id);
    el.hidden = false;
    if (payload.error) {
      el.textContent = payload.error;
      el.className = 'out error';
    } else if (id === 'answer' && payload.text && /```arch\b/i.test(payload.text) && window.MeetilyArch) {
      renderRichAnswer(el, payload.text, !!payload.done);
      el.className = 'out';
    } else {
      el.textContent = payload.text || emptyText;
      el.className = payload.text ? 'out' : 'out muted';
    }
  }

  function renderRichAnswer(el, text, done) {
    el.replaceChildren();
    const re = /```arch[ \t]*\n?([\s\S]*?)(?:```|$)/gi;
    let last = 0;
    let m;
    while ((m = re.exec(text)) !== null) {
      if (m.index > last) {
        const pre = document.createElement('div');
        pre.textContent = text.slice(last, m.index).trim();
        if (pre.textContent) el.append(pre);
      }
      const widget = window.MeetilyArch.renderWidget(m[1], {
        done,
        onCopySvg: (svgMarkup) => {
          navigator.clipboard.writeText(svgMarkup)
            .then(() => { $('askHint').textContent = 'SVG copiado para a área de transferência.'; })
            .catch(() => { $('askHint').textContent = 'Não consegui copiar o SVG.'; });
        },
        onSaveHtml: (title, html) => {
          invoke('copilot_save_diagram', { title, html })
            .then((path) => { $('askHint').textContent = 'Diagrama salvo em ' + path; })
            .catch((err) => { $('askHint').textContent = String(err); });
        },
      });
      el.append(widget);
      last = re.lastIndex;
      if (m[0].length === 0) break;
    }
    if (last < text.length) {
      const tail = document.createElement('div');
      tail.textContent = text.slice(last).trim();
      if (tail.textContent) el.append(tail);
    }
  }

  function fillConfig() {
    textFields.forEach((key) => { $(key).value = config[key] || ''; });
    checkFields.forEach((key) => { $(key).checked = !!config[key]; });
    $('interval_secs').value = config.interval_secs || 45;
    $('watch_interval_secs').value = config.watch_interval_secs || 20;
    $('askHint').textContent = [
      'Responder: CapsLock+Espaço',
      config.print_shortcut ? 'Print código: ' + config.print_shortcut + ' ou clique do scroll' : 'Print código: clique do scroll',
      'Auto código: CapsLock+=',
      config.record_shortcut ? 'Gravar/parar: ' + config.record_shortcut : '',
    ].filter(Boolean).join(' · ');
  }

  // Modo entrevista: a vaga escolhida dá o material que o copiloto usa.
  function setContext(context) {
    const active = !!context;
    $('ctxClear').hidden = !active;
    $('ctxPicker').hidden = active;
    $('ctxStatus').className = 'hint';
    const what = active && context.source === 'projeto' ? 'Projeto' : 'Vaga';
    const shown = active ? context.files.slice(0, 4).join(', ') + (context.files.length > 4 ? ' e mais ' + (context.files.length - 4) : '') : '';
    $('ctxStatus').textContent = active
      ? what + ': ' + context.folder + ' · ' + shown + ' (' + Math.round(context.chars / 1000) + ' mil caracteres)'
      : 'Escolha a vaga (entrevista) ou o projeto (trabalho) desta conversa. Sem material, é uma conversa comum.';
    if ($('tips').classList.contains('muted')) {
      $('tips').textContent = active
        ? 'O apoio aparece aqui quando os entrevistadores fizerem uma pergunta.'
        : 'As dicas aparecem aqui durante a gravação.';
    }
  }

  function contextError(error) {
    $('ctxStatus').className = 'hint error';
    $('ctxStatus').textContent = String(error);
  }

  let listSeq = 0;
  async function listContexts() {
    const seq = ++listSeq;
    const list = $('ctxList');
    try {
      const found = await invoke('copilot_list_contexts', { query: $('ctxQuery').value });
      if (seq !== listSeq) return; // chegou uma busca mais nova
      list.replaceChildren(...found.map(({ source, name }) => {
        const button = document.createElement('button');
        button.type = 'button';
        button.className = 'ghost item';
        const tag = document.createElement('span');
        tag.className = 'tag ' + source;
        tag.textContent = source === 'projeto' ? 'Projeto' : 'Vaga';
        button.append(tag, name);
        button.addEventListener('click', () => {
          invoke('copilot_set_context', { folder: name, source }).then(setContext).catch(contextError);
        });
        return button;
      }));
      if (!found.length) list.textContent = 'Nada com esse nome.';
    } catch (error) {
      list.replaceChildren();
      contextError(error);
    }
  }

  // ---- Preparar a sessão ----
  let prep = { kind: 'conversa', context: '', playbook: '' };
  let kinds = [];

  function prepHint(text, isError) {
    $('prepStatus').className = isError ? 'hint error' : 'hint';
    $('prepStatus').textContent = text;
  }

  function renderKinds() {
    $('kinds').replaceChildren(...kinds.map((kind) => {
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'chip' + (prep.kind === kind.id || (!prep.kind && kind.id === 'conversa') ? ' on' : '');
      button.textContent = kind.label;
      button.addEventListener('click', () => { prep.kind = kind.id; renderKinds(); savePrep(); });
      return button;
    }));
  }

  function showPrepState(stale) {
    if (!prep.context.trim() && !prep.playbook.trim()) {
      prepHint('Opcional. Com contexto, o copiloto escreve o próprio roteiro e segue ele durante a conversa.');
    } else if (stale) {
      prepHint('O roteiro ainda não reflete este contexto. Ele é preparado sozinho ao começar a gravar, ou agora em "Preparar roteiro".');
    } else {
      prepHint('Roteiro pronto: o copiloto vai seguir ele nesta conversa.');
    }
  }

  let prepTimer = 0;
  function savePrep() {
    clearTimeout(prepTimer);
    prepTimer = setTimeout(() => {
      invoke('copilot_set_prep', { kind: prep.kind || 'conversa', context: $('prepContext').value })
        .then((result) => { prep = result.prep; showPrepState(result.prep_stale); })
        .catch((error) => prepHint(String(error), true));
    }, 500);
  }

  async function refresh() {
    const state = await invoke('copilot_get_state');
    config = state.config;
    fillConfig();
    kinds = state.kinds || [];
    prep = state.prep || prep;
    $('prepContext').value = prep.context || '';
    $('playbook').value = prep.playbook || '';
    $('myStyle').value = state.my_style || '';
    renderKinds();
    showPrepState(state.prep_stale);
    setContext(state.context);
    if (!state.context && config.context_root) listContexts();
    setRecording(state.recording);
    setProtection(state.protection);
    if (state.tips) setOutput('tips', { text: state.tips, done: true });
    if (state.answer) setOutput('answer', { text: state.answer, done: true });
    if (state.note_path) $('noteStatus').textContent = 'Salva em ' + state.note_path;
  }

  listen('copilot-session', (event) => setRecording(event.payload.recording));
  listen('copilot-protection', (event) => setProtection(event.payload));
  listen('copilot-tips', (event) => setOutput('tips', event.payload, 'Pensando…'));
  listen('copilot-answer', (event) => {
    setOutput('answer', event.payload, 'Pensando…');
    if (event.payload.done) {
      $('ask').disabled = false;
      $('askArch').disabled = false;
    }
  });
  listen('copilot-note', (event) => {
    const payload = event.payload;
    const status = $('noteStatus');
    status.className = payload.error ? 'hint error' : 'hint';
    if (payload.error) status.textContent = payload.error;
    else if (payload.path) status.textContent = 'Salva em ' + payload.path;
    else status.textContent = 'Gerando a nota final… ' + (payload.text ? payload.text.length + ' caracteres' : '');
    if (payload.done) $('note').disabled = false;
  });

  $('prepContext').addEventListener('input', savePrep);
  $('prepClear').addEventListener('click', () => {
    invoke('copilot_clear_prep').then(() => {
      prep = { kind: 'conversa', context: '', playbook: '' };
      $('prepContext').value = '';
      $('playbook').value = '';
      renderKinds();
      showPrepState(false);
    }).catch((error) => prepHint(String(error), true));
  });
  $('prepare').addEventListener('click', async () => {
    $('prepare').disabled = true;
    clearTimeout(prepTimer);
    try {
      await invoke('copilot_set_prep', { kind: prep.kind || 'conversa', context: $('prepContext').value });
      await invoke('copilot_prepare');
    } catch (error) {
      prepHint(String(error), true);
    } finally {
      $('prepare').disabled = false;
    }
  });
  listen('copilot-prep', (event) => {
    const p = event.payload;
    if (p.error) { prepHint(p.error, true); return; }
    $('playbookBox').open = true;
    $('playbook').value = p.text || '';
    if (p.done) { prep.playbook = p.text; showPrepState(false); } else prepHint('Preparando o roteiro…');
  });
  $('savePlaybook').addEventListener('click', () => {
    invoke('copilot_set_playbook', { playbook: $('playbook').value })
      .then(() => { prep.playbook = $('playbook').value; showPrepState(false); })
      .catch((error) => prepHint(String(error), true));
  });

  // Ditado: grava o microfone e transcreve no motor local do app.
  let dictating = false;
  $('dictate').addEventListener('click', async () => {
    const button = $('dictate');
    if (!dictating) {
      try {
        await invoke('copilot_dictate_start');
        dictating = true;
        button.textContent = 'Parar e transcrever';
        $('meter').hidden = false;
        prepHint('Ouvindo… fale o contexto e clique para parar.');
      } catch (error) {
        prepHint(String(error), true);
      }
      return;
    }
    dictating = false;
    button.disabled = true;
    button.textContent = 'Transcrevendo…';
    $('meter').hidden = true;
    try {
      const text = await invoke('copilot_dictate_stop');
      const area = $('prepContext');
      area.value = (area.value.trim() ? area.value.trim() + '\n' : '') + text;
      savePrep();
      prepHint('Ditado transcrito. Confira o texto acima.');
    } catch (error) {
      prepHint(String(error), true);
    } finally {
      button.disabled = false;
      button.textContent = 'Ditar';
    }
  });
  listen('copilot-voice', (event) => {
    const level = Math.min(1, (event.payload.level || 0) * 8);
    $('meter').firstElementChild.style.width = Math.round(level * 100) + '%';
  });

  // ---- Meu jeito de responder ----
  function styleHint(text, isError) {
    $('styleStatus').className = isError ? 'hint error' : 'hint';
    $('styleStatus').textContent = text;
  }
  $('learnStyle').addEventListener('click', async () => {
    $('learnStyle').disabled = true;
    styleHint('Lendo suas falas nas conversas salvas…');
    try {
      const result = await invoke('copilot_learn_style');
      $('myStyle').value = result.text;
      styleHint('Atualizado com ' + result.lines + ' falas suas de ' + result.sources + ' conversas.');
    } catch (error) {
      styleHint(String(error), true);
    } finally {
      $('learnStyle').disabled = false;
    }
  });
  $('saveStyle').addEventListener('click', () => {
    invoke('copilot_save_style', { text: $('myStyle').value })
      .then(() => styleHint('Salvo.'))
      .catch((error) => styleHint(String(error), true));
  });
  listen('copilot-style', (event) => {
    if (document.activeElement !== $('myStyle')) $('myStyle').value = event.payload.text;
  });

  let listTimer = 0;
  $('ctxQuery').addEventListener('input', () => {
    clearTimeout(listTimer);
    listTimer = setTimeout(listContexts, 150);
  });
  $('ctxClear').addEventListener('click', () => {
    invoke('copilot_set_context', { folder: null }).then((context) => {
      setContext(context);
      listContexts();
    }).catch(contextError);
  });

  $('showNotch').addEventListener('click', () => invoke('copilot_show_notch').catch(() => {}));
  $('record').addEventListener('click', () => {
    $('record').disabled = true;
    invoke('copilot_toggle_recording').catch(() => {}).finally(() => setTimeout(() => { $('record').disabled = false; }, 1500));
  });
  listen('copilot-context', (event) => setContext(event.payload));

  $('reveal').addEventListener('click', () => {
    revealed = true;
    $('warn').hidden = true;
    $('content').classList.remove('masked');
  });

  $('tipsNow').addEventListener('click', () => {
    setOutput('tips', { text: '' }, 'Pensando…');
    invoke('copilot_tips_now').catch((error) => setOutput('tips', { error: String(error) }));
  });

  $('ask').addEventListener('click', () => {
    $('ask').disabled = true;
    $('askArch').disabled = true;
    invoke('copilot_ask', {
      question: $('question').value || null,
      context: $('context').value || null,
    }).catch(() => {}).finally(() => { $('ask').disabled = false; $('askArch').disabled = false; });
  });

  $('askArch').addEventListener('click', () => {
    $('ask').disabled = true;
    $('askArch').disabled = true;
    invoke('copilot_arch', {
      question: $('question').value || null,
      context: $('context').value || null,
    }).catch(() => {}).finally(() => { $('ask').disabled = false; $('askArch').disabled = false; });
  });

  $('note').addEventListener('click', () => {
    $('note').disabled = true;
    invoke('copilot_final_note').catch(() => {}).finally(() => { $('note').disabled = false; });
  });

  $('save').addEventListener('click', async () => {
    const next = Object.assign({}, config);
    textFields.forEach((key) => { next[key] = $(key).value.trim(); });
    checkFields.forEach((key) => { next[key] = $(key).checked; });
    next.interval_secs = Math.max(12, parseInt($('interval_secs').value, 10) || 45);
    next.watch_interval_secs = Math.max(8, parseInt($('watch_interval_secs').value, 10) || 20);
    const status = $('saveStatus');
    try {
      const mainChanged = next.protect_main_window !== config.protect_main_window;
      await invoke('copilot_save_config', { config: next });
      config = next;
      if (mainChanged) {
        setProtection(await invoke('copilot_set_main_protection', { enabled: next.protect_main_window }));
      }
      status.className = 'hint';
      status.textContent = 'Salvo.';
      if ($('ctxPicker').hidden === false) listContexts();
    } catch (error) {
      status.className = 'hint error';
      status.textContent = String(error);
    }
  });

  refresh().catch((error) => setOutput('tips', { error: String(error) }));
})();
