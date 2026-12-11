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

  const textFields = ['endpoint', 'api_key', 'fast_model', 'strong_model', 'notes_dir', 'context_root', 'note_style'];
  const checkFields = ['loop_enabled', 'auto_note', 'protect_main_window'];
  let config = {};
  let revealed = false; // o usuário escolheu ver mesmo sem a proteção confirmada

  function setRecording(recording) {
    $('rec').textContent = recording ? 'gravando' : 'parado';
    $('rec').className = recording ? 'pill live' : 'pill';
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
    } else {
      el.textContent = payload.text || emptyText;
      el.className = payload.text ? 'out' : 'out muted';
    }
  }

  function fillConfig() {
    textFields.forEach((key) => { $(key).value = config[key] || ''; });
    checkFields.forEach((key) => { $(key).checked = !!config[key]; });
    $('interval_secs').value = config.interval_secs || 45;
    $('askHint').textContent = config.ask_shortcut ? 'Atalho global: ' + config.ask_shortcut : '';
  }

  // Modo entrevista: a vaga escolhida dá o material que o copiloto usa.
  function setContext(context) {
    const active = !!context;
    $('ctxClear').hidden = !active;
    $('ctxPicker').hidden = active;
    $('ctxStatus').className = 'hint';
    $('ctxStatus').textContent = active
      ? context.folder + ' · ' + context.files.join(', ') + ' (' + Math.round(context.chars / 1000) + ' mil caracteres)'
      : 'Conversa comum. Para ter apoio numa entrevista, busque a vaga abaixo antes de gravar.';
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
      const folders = await invoke('copilot_list_contexts', { query: $('ctxQuery').value });
      if (seq !== listSeq) return; // chegou uma busca mais nova
      list.replaceChildren(...folders.map((folder) => {
        const button = document.createElement('button');
        button.type = 'button';
        button.className = 'ghost item';
        button.textContent = folder;
        button.addEventListener('click', () => {
          invoke('copilot_set_context', { folder }).then(setContext).catch(contextError);
        });
        return button;
      }));
      if (!folders.length) list.textContent = 'Nenhuma vaga com esse nome.';
    } catch (error) {
      list.replaceChildren();
      contextError(error);
    }
  }

  async function refresh() {
    const state = await invoke('copilot_get_state');
    config = state.config;
    fillConfig();
    setContext(state.context);
    if (!state.context && config.context_root) listContexts();
    setRecording(state.recording);
    setProtection(state.protection);
    if (state.tips) setOutput('tips', { text: state.tips });
    if (state.answer) setOutput('answer', { text: state.answer });
    if (state.note_path) $('noteStatus').textContent = 'Salva em ' + state.note_path;
  }

  listen('copilot-session', (event) => setRecording(event.payload.recording));
  listen('copilot-protection', (event) => setProtection(event.payload));
  listen('copilot-tips', (event) => setOutput('tips', event.payload, 'Pensando…'));
  listen('copilot-answer', (event) => {
    setOutput('answer', event.payload, 'Pensando…');
    if (event.payload.done) $('ask').disabled = false;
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
    invoke('copilot_ask', {
      question: $('question').value || null,
      context: $('context').value || null,
    }).catch(() => {}).finally(() => { $('ask').disabled = false; });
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
