//! Copiloto de reunião + painel fora da captura de tela (fork local, uso pessoal).
//!
//! Implementa o ADR-001 (loop de dicas, pergunta sob demanda, nota final em Markdown,
//! tudo via endpoint compatível com OpenAI, ex.: proxy LiteLLM local) e o guia
//! "Janelas fora da captura de tela no macOS" (painel com `contentProtected` setado
//! antes do primeiro show + verificação do estado real no WindowServer).
//!
//! Fica isolado neste módulo para o rebase com o upstream doer pouco: o core só
//! registra o módulo, o plugin de atalho e os comandos em `lib.rs`. A extensão apenas
//! lê o evento `transcript-update`; não mexe na captura nem no STT.

pub mod segments;
pub mod speaker;

use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Listener, Manager, WebviewUrl, WebviewWindowBuilder};

const PANEL: &str = "copilot";
const SUMMARY_MARK: &str = "===RESUMO===";
/// Intervalo mínimo entre chamadas do loop (limita custo: no máximo ~5 por minuto).
const MIN_GAP_SECS: u64 = 12;

/// Como ler as marcas de quem falou; entra em todos os prompts.
const SPEAKER_NOTE: &str = "Na transcrição, (eu) marca falas do dono da gravação, captadas no microfone, \
e (eles) marca os outros participantes, vindos do áudio da chamada. A marca é uma estimativa por volume \
e pode faltar; sem marca, deduza pelo contexto. A transcrição vem de reconhecimento de fala e pode ter \
erros; não invente fatos nem nomes.";

const TIPS_SYSTEM: &str = "Você é o copiloto de uma reunião ao vivo e fala só com o dono da gravação. \
Responda em português do Brasil, em texto simples, curto e direto. Use exatamente este formato:\n\
DICAS\n- até 3 dicas práticas para o que está sendo discutido agora\n\
PERGUNTAS EM ABERTO\n- perguntas feitas na reunião que ainda não foram respondidas\n\
RESPOSTAS SUGERIDAS\n- se (eles) acabaram de fazer uma pergunta, sugira o que o dono da gravação pode responder; senão escreva \"nada agora\"\n\
===RESUMO===\n\
resumo acumulado da reunião até aqui, em no máximo 120 palavras, incorporando o resumo anterior.";

const ASK_SYSTEM: &str = "Você é o copiloto de uma reunião ao vivo e fala só com o dono da gravação. \
Responda em português do Brasil, de forma direta e curta, pronta para ser dita em voz alta. \
Se não houver pergunta explícita, responda à última pergunta que (eles) fizeram na transcrição; \
se não houver marca, à última pergunta feita.";

const NOTE_SYSTEM: &str = "Você escreve a nota final de uma reunião a partir da transcrição. \
Responda em português do Brasil, em Markdown, usando exatamente estas seções:\n\
## Resumo\n## Decisões\n## Action items\n## Perguntas sem resposta\n\
Em Action items use uma lista de tarefas (- [ ] tarefa — responsável, prazo se houver). \
Se uma seção não tiver conteúdo, escreva \"Nada registrado\". \
Nos action items do dono da gravação, use \"eu\" como responsável.";

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct CopilotConfig {
    /// Base do endpoint compatível com OpenAI (proxy LiteLLM local por padrão).
    pub endpoint: String,
    pub api_key: String,
    /// Modelo rápido: loop ao vivo e pergunta sob demanda.
    pub fast_model: String,
    /// Modelo forte: nota final.
    pub strong_model: String,
    pub interval_secs: u64,
    /// Tamanho da janela recente de transcrição enviada ao LLM.
    pub window_chars: usize,
    pub loop_enabled: bool,
    pub auto_note: bool,
    /// Vazio = Documentos/Meetily Notas.
    pub notes_dir: String,
    pub ask_shortcut: String,
    pub panel_shortcut: String,
    /// "Modo oculto" também na janela principal (best-effort, ver guia).
    pub protect_main_window: bool,
}

impl Default for CopilotConfig {
    fn default() -> Self {
        Self {
            endpoint: "http://localhost:4000/v1".into(),
            api_key: String::new(),
            fast_model: "copilot-fast".into(),
            strong_model: "copilot-strong".into(),
            interval_secs: 45,
            window_chars: 4000,
            loop_enabled: true,
            auto_note: true,
            notes_dir: String::new(),
            ask_shortcut: "Control+Alt+Space".into(),
            panel_shortcut: "Control+Alt+H".into(),
            protect_main_window: false,
        }
    }
}

#[derive(Default)]
struct Session {
    recording: bool,
    /// (horário, texto) de cada trecho transcrito nesta gravação.
    segments: Vec<(String, String)>,
    /// Quantos trechos o loop já cobriu.
    covered: usize,
    question_pending: bool,
    rolling_summary: String,
    tips: String,
    answer: String,
    last_call: Option<Instant>,
    meeting_name: Option<String>,
    note_path: Option<String>,
}

static CONFIG: Lazy<Mutex<CopilotConfig>> = Lazy::new(|| Mutex::new(CopilotConfig::default()));
static SESSION: Lazy<Mutex<Session>> = Lazy::new(|| Mutex::new(Session::default()));
static LOOP_BUSY: AtomicBool = AtomicBool::new(false);
static NOTE_BUSY: AtomicBool = AtomicBool::new(false);

fn cfg() -> CopilotConfig {
    CONFIG.lock().unwrap().clone()
}

fn config_path(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("copilot.json"))
}

fn persist_config(app: &AppHandle, config: &CopilotConfig) -> Result<(), String> {
    let path = config_path(app).ok_or("Pasta de dados do app indisponível")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let body = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    std::fs::write(&path, body).map_err(|e| e.to_string())?;
    // O arquivo guarda a chave da API: só o dono lê.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Transcrição
// ---------------------------------------------------------------------------

fn format_segments(segments: &[(String, String)]) -> String {
    segments
        .iter()
        .map(|(time, text)| format!("[{}] {}", time, text))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Últimos trechos que cabem em `max_chars` (janela curta = menos latência e custo).
fn recent_window(segments: &[(String, String)], max_chars: usize) -> String {
    let mut start = segments.len();
    let mut used = 0usize;
    while start > 0 {
        let len = segments[start - 1].1.chars().count() + 12;
        if used + len > max_chars && start < segments.len() {
            break;
        }
        used += len;
        start -= 1;
    }
    format_segments(&segments[start..])
}

fn split_tips(full: &str) -> (String, String) {
    match full.split_once(SUMMARY_MARK) {
        Some((tips, summary)) => (tips.trim().to_string(), summary.trim().to_string()),
        None => (full.trim().to_string(), String::new()),
    }
}

/// Parte visível durante o streaming: esconde o marcador (inclusive pela metade) e o resumo.
fn visible_tips(full: &str) -> String {
    let tips = full.split(SUMMARY_MARK).next().unwrap_or("");
    let mut end = tips.len();
    for cut in (1..SUMMARY_MARK.len()).rev() {
        if tips.ends_with(&SUMMARY_MARK[..cut]) {
            end = tips.len() - cut;
            break;
        }
    }
    tips[..end].trim_end().to_string()
}

// ---------------------------------------------------------------------------
// LLM (chat completions compatível com OpenAI, em streaming)
// ---------------------------------------------------------------------------

async fn chat_stream<F>(
    config: &CopilotConfig,
    model: &str,
    system: &str,
    user: &str,
    max_tokens: u32,
    mut on_text: F,
) -> Result<String, String>
where
    F: FnMut(&str) + Send,
{
    let url = format!("{}/chat/completions", config.endpoint.trim_end_matches('/'));
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(240))
        .build()
        .map_err(|e| e.to_string())?;
    let mut request = client.post(&url).json(&json!({
        "model": model,
        "stream": true,
        "max_tokens": max_tokens,
        "messages": [
            {"role": "system", "content": format!("{}\n\n{}", system, SPEAKER_NOTE)},
            {"role": "user", "content": user}
        ]
    }));
    if !config.api_key.trim().is_empty() {
        request = request.bearer_auth(config.api_key.trim());
    }

    let mut response = request
        .send()
        .await
        .map_err(|e| format!("Não consegui falar com o LLM em {}: {}", url, e))?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        let snippet: String = body.chars().take(300).collect();
        return Err(format!("O LLM respondeu {} (modelo {}): {}", status, model, snippet));
    }

    let mut raw: Vec<u8> = Vec::new();
    let mut full = String::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        raw.extend_from_slice(&chunk);
        while let Some(pos) = raw.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = raw.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line);
            let Some(data) = line.trim().strip_prefix("data:") else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<serde_json::Value>(data.trim()) else {
                continue; // inclui o "[DONE]" final
            };
            if let Some(text) = value["choices"][0]["delta"]["content"].as_str() {
                if !text.is_empty() {
                    full.push_str(text);
                    on_text(&full);
                }
            }
        }
    }
    if full.trim().is_empty() {
        return Err(format!("O LLM não devolveu texto (modelo {}).", model));
    }
    Ok(full)
}

// ---------------------------------------------------------------------------
// Loop de copiloto (dicas a cada N segundos ou quando aparece uma pergunta)
// ---------------------------------------------------------------------------

async fn run_tips(app: AppHandle) -> Result<(), String> {
    if LOOP_BUSY.swap(true, Ordering::SeqCst) {
        return Err("Já existe uma atualização em andamento.".into());
    }
    let config = cfg();
    let (summary, window, upto) = {
        let mut session = SESSION.lock().unwrap();
        session.last_call = Some(Instant::now());
        session.question_pending = false;
        (
            session.rolling_summary.clone(),
            recent_window(&session.segments, config.window_chars),
            session.segments.len(),
        )
    };
    if window.trim().is_empty() {
        let error = "Ainda não há transcrição nesta gravação.".to_string();
        let _ = app.emit_to(PANEL, "copilot-tips", json!({"error": error, "done": true}));
        LOOP_BUSY.store(false, Ordering::SeqCst);
        return Err(error);
    }

    let user = format!(
        "Resumo da reunião até aqui:\n{}\n\nTrecho recente da transcrição:\n{}",
        if summary.is_empty() { "(início da reunião)" } else { summary.as_str() },
        window
    );
    let emitter = app.clone();
    let result = chat_stream(&config, &config.fast_model, TIPS_SYSTEM, &user, 700, move |full| {
        let _ = emitter.emit_to(
            PANEL,
            "copilot-tips",
            json!({"text": visible_tips(full), "done": false}),
        );
    })
    .await;

    LOOP_BUSY.store(false, Ordering::SeqCst);
    match result {
        Ok(full) => {
            let (tips, new_summary) = split_tips(&full);
            {
                let mut session = SESSION.lock().unwrap();
                session.tips = tips.clone();
                if !new_summary.is_empty() {
                    session.rolling_summary = new_summary;
                }
                session.covered = upto;
            }
            let _ = app.emit_to(PANEL, "copilot-tips", json!({"text": tips, "done": true}));
            Ok(())
        }
        Err(error) => {
            log::warn!("Copiloto: falha no loop de dicas");
            let _ = app.emit_to(PANEL, "copilot-tips", json!({"error": error, "done": true}));
            Err(error)
        }
    }
}

fn spawn_loop(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(4)).await;
            let config = cfg();
            if SESSION.lock().unwrap().recording {
                let name = crate::audio::recording_commands::get_recording_meeting_name().await;
                if let Ok(Some(name)) = name {
                    SESSION.lock().unwrap().meeting_name = Some(name);
                }
            }
            let due = {
                let session = SESSION.lock().unwrap();
                if !session.recording
                    || !config.loop_enabled
                    || session.segments.len() <= session.covered
                {
                    false
                } else {
                    let elapsed = session
                        .last_call
                        .map(|t| t.elapsed().as_secs())
                        .unwrap_or(u64::MAX);
                    elapsed >= config.interval_secs.max(MIN_GAP_SECS)
                        || (session.question_pending && elapsed >= MIN_GAP_SECS)
                }
            };
            if due {
                let _ = run_tips(app.clone()).await;
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Nota final
// ---------------------------------------------------------------------------

fn notes_dir(app: &AppHandle, config: &CopilotConfig) -> Result<PathBuf, String> {
    let configured = config.notes_dir.trim();
    if configured.is_empty() {
        return app
            .path()
            .document_dir()
            .map(|d| d.join("Meetily Notas"))
            .map_err(|e| e.to_string());
    }
    if let Some(rest) = configured.strip_prefix("~/") {
        return app
            .path()
            .home_dir()
            .map(|d| d.join(rest))
            .map_err(|e| e.to_string());
    }
    Ok(PathBuf::from(configured))
}

fn slug(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    let joined = cleaned
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if joined.is_empty() { "reuniao".into() } else { joined.chars().take(60).collect() }
}

async fn build_final_note(app: &AppHandle) -> Result<String, String> {
    let config = cfg();
    let (transcript, title) = {
        let session = SESSION.lock().unwrap();
        (format_segments(&session.segments), session.meeting_name.clone())
    };
    if transcript.trim().is_empty() {
        return Err("Não há transcrição nesta sessão para gerar a nota.".into());
    }
    let title = title
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "Reunião".to_string());

    let user = format!(
        "Reunião: {}\n\nTranscrição completa:\n{}",
        title, transcript
    );
    let emitter = app.clone();
    let body = chat_stream(&config, &config.strong_model, NOTE_SYSTEM, &user, 4000, move |full| {
        let _ = emitter.emit_to(PANEL, "copilot-note", json!({"text": full, "done": false}));
    })
    .await?;

    let dir = notes_dir(app, &config)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("Não consegui criar {}: {}", dir.display(), e))?;
    let now = chrono::Local::now();
    let file = dir.join(format!("{}-{}.md", now.format("%Y-%m-%d-%H%M"), slug(&title)));
    let markdown = format!(
        "# {}\n\n- Data: {}\n- Modelo: {}\n\n{}\n\n## Transcrição\n\n{}\n",
        title,
        now.format("%d/%m/%Y %H:%M"),
        config.strong_model,
        body.trim(),
        transcript
    );
    std::fs::write(&file, markdown).map_err(|e| format!("Não consegui salvar a nota: {}", e))?;
    Ok(file.to_string_lossy().into_owned())
}

// ---------------------------------------------------------------------------
// Janela fora da captura de tela
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
mod sharing {
    use objc::{msg_send, sel, sel_impl};
    use std::ffi::c_void;

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGWindowListCopyWindowInfo(option: u32, relative_to_window: u32) -> *const c_void;
        #[allow(non_upper_case_globals)]
        static kCGWindowSharingState: *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFArrayGetCount(array: *const c_void) -> isize;
        fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
        fn CFDictionaryGetValue(dict: *const c_void, key: *const c_void) -> *const c_void;
        fn CFNumberGetValue(number: *const c_void, the_type: isize, value: *mut c_void) -> bool;
        fn CFRelease(object: *const c_void);
    }

    const OPTION_INCLUDING_WINDOW: u32 = 1 << 3;
    const CF_NUMBER_SINT32: isize = 3;

    /// Estado real no WindowServer: 0 = none (fora da captura), 1 = readOnly.
    /// O getter de `sharingType` pode mentir no macOS 26+, então lemos daqui.
    pub fn server_state(window: &tauri::WebviewWindow) -> Option<i32> {
        let ns_window = window.ns_window().ok()? as *mut objc::runtime::Object;
        if ns_window.is_null() {
            return None;
        }
        unsafe {
            let number: isize = msg_send![ns_window, windowNumber];
            if number <= 0 {
                return None;
            }
            let list = CGWindowListCopyWindowInfo(OPTION_INCLUDING_WINDOW, number as u32);
            if list.is_null() {
                return None;
            }
            let mut state = None;
            if CFArrayGetCount(list) > 0 {
                let info = CFArrayGetValueAtIndex(list, 0);
                let value = CFDictionaryGetValue(info, kCGWindowSharingState);
                if !value.is_null() {
                    let mut out: i32 = -1;
                    if CFNumberGetValue(value, CF_NUMBER_SINT32, &mut out as *mut i32 as *mut c_void) {
                        state = Some(out);
                    }
                }
            }
            CFRelease(list);
            state
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod sharing {
    pub fn server_state(_window: &tauri::WebviewWindow) -> Option<i32> {
        None
    }
}

/// `panel`/`main`: estado no WindowServer (0 = fora da captura). `null` = sem janela ou sem leitura.
fn protection(app: &AppHandle) -> serde_json::Value {
    let panel = app.get_webview_window(PANEL).and_then(|w| sharing::server_state(&w));
    let main = app.get_webview_window("main").and_then(|w| sharing::server_state(&w));
    json!({
        "panel": panel,
        "main": main,
        "panel_enforced": panel == Some(0),
        "main_enforced": main == Some(0),
    })
}

async fn show_panel(app: &AppHandle) -> Result<(), String> {
    let window = match app.get_webview_window(PANEL) {
        Some(window) => window,
        // O flag entra no builder, antes do primeiro show. Para "alternar", a janela é
        // fechada e recriada (nunca reaproveitada), como o guia recomenda.
        None => WebviewWindowBuilder::new(app, PANEL, WebviewUrl::App("copilot.html".into()))
            .title("Notas") // título neutro: aparece no Mission Control e em kCGWindowName
            .inner_size(430.0, 680.0)
            .min_inner_size(320.0, 320.0)
            .content_protected(true)
            .always_on_top(true)
            .visible_on_all_workspaces(true)
            .skip_taskbar(true)
            .focused(false)
            .visible(false)
            .build()
            .map_err(|e| format!("Não consegui criar o painel: {}", e))?,
    };
    window.show().map_err(|e| e.to_string())?;
    tokio::time::sleep(Duration::from_millis(400)).await;
    let state = protection(app);
    if state["panel_enforced"] == json!(true) {
        log::info!("Copiloto: painel fora da captura confirmado no WindowServer (sharingState=0)");
    } else {
        log::warn!("Copiloto: o WindowServer não confirmou o painel fora da captura");
    }
    let _ = app.emit_to(PANEL, "copilot-protection", state);
    Ok(())
}

async fn toggle_panel(app: &AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(PANEL) {
        if window.is_visible().unwrap_or(false) {
            return window.hide().map_err(|e| e.to_string());
        }
    }
    show_panel(app).await
}

// ---------------------------------------------------------------------------
// Inicialização
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct TranscriptPayload {
    text: String,
    #[serde(default)]
    timestamp: String,
    /// Início do trecho em segundos desde o começo da gravação.
    #[serde(default)]
    audio_start_time: f64,
}

pub fn init(app: &AppHandle) {
    if let Some(path) = config_path(app) {
        if let Ok(body) = std::fs::read_to_string(path) {
            match serde_json::from_str::<CopilotConfig>(&body) {
                Ok(loaded) => *CONFIG.lock().unwrap() = loaded,
                Err(_) => log::warn!("Copiloto: copilot.json inválido, usando padrões"),
            }
        }
    }
    let config = cfg();

    if config.protect_main_window {
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.set_content_protected(true);
        }
    }

    app.listen("transcript-update", |event| {
        if let Ok(update) = serde_json::from_str::<TranscriptPayload>(event.payload()) {
            let text = update.text.trim();
            if text.is_empty() {
                return;
            }
            let who = speaker::take_label(update.audio_start_time);
            let mut session = SESSION.lock().unwrap();
            // Pergunta minha não precisa de resposta sugerida; a deles (ou sem marca) adianta o loop.
            if text.contains('?') && who != Some(speaker::Speaker::Microphone) {
                session.question_pending = true;
            }
            let text = match who {
                Some(who) => format!("({}) {}", who.label(), text),
                None => text.to_string(),
            };
            session.segments.push((update.timestamp, text));
        }
    });

    let handle = app.clone();
    app.listen("recording-started", move |_| {
        speaker::clear_labels();
        {
            let mut session = SESSION.lock().unwrap();
            *session = Session::default();
            session.recording = true;
            session.last_call = Some(Instant::now());
        }
        let handle = handle.clone();
        tauri::async_runtime::spawn(async move {
            let _ = show_panel(&handle).await;
            let _ = handle.emit_to(PANEL, "copilot-session", json!({"recording": true}));
        });
    });

    // `recording-stopped` sai em todo caminho de parada (botão, bandeja, parada automática);
    // `recording-stop-complete` só sai em alguns.
    let handle = app.clone();
    app.listen("recording-stopped", move |event| {
        let handle = handle.clone();
        let payload = event.payload().to_string();
        tauri::async_runtime::spawn(async move {
            let _ = on_recording_stopped(handle, &payload).await;
        });
    });

    // Item "Copiloto (painel)" do menu da bandeja
    let handle = app.clone();
    app.listen("copilot-open-panel", move |_| {
        let handle = handle.clone();
        tauri::async_runtime::spawn(async move {
            let _ = show_panel(&handle).await;
        });
    });

    spawn_loop(app.clone());
    register_shortcuts(app, &config);
    // MEETILY_COPILOT_PANEL=1 abre o painel já na inicialização (sem esperar gravação/atalho).
    if std::env::var("MEETILY_COPILOT_PANEL").is_ok() {
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            let _ = show_panel(&handle).await;
        });
    }
    #[cfg(debug_assertions)]
    if std::env::var("MEETILY_COPILOT_SELFTEST").is_ok() {
        tauri::async_runtime::spawn(selftest(app.clone()));
    }
    log::info!("Copiloto inicializado");
}

/// Fim da gravação: fecha a sessão e, se configurado, gera a nota final.
/// `payload` é o JSON do evento `recording-stopped` (traz `meeting_name`).
async fn on_recording_stopped(app: AppHandle, payload: &str) -> Option<Result<String, String>> {
    {
        let mut session = SESSION.lock().unwrap();
        session.recording = false;
        let name = serde_json::from_str::<serde_json::Value>(payload)
            .ok()
            .and_then(|payload| payload["meeting_name"].as_str().map(str::to_string));
        if name.as_deref().is_some_and(|name| !name.trim().is_empty()) {
            session.meeting_name = name;
        }
    }
    let _ = app.emit_to(PANEL, "copilot-session", json!({"recording": false}));
    if !cfg().auto_note {
        return None;
    }
    // Folga para os últimos trechos transcritos chegarem antes da nota.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    Some(copilot_final_note(app).await)
}

/// Ensaio de ponta a ponta sem microfone, só em build de dev: `MEETILY_COPILOT_SELFTEST=1`.
/// Injeta uma transcrição sintética e roda dicas, pergunta e nota final contra o LLM
/// configurado, pelo mesmo caminho da gravação real. O log traz só tamanhos e tempos.
#[cfg(debug_assertions)]
async fn selftest(app: AppHandle) {
    const LINES: [&str; 8] = [
        "(eles) Bom dia, pessoal. Vamos fechar o cronograma da migração do banco de dados.",
        "(eu) A ideia é migrar a base de clientes no sábado, dia vinte, de madrugada.",
        "(eles) Precisamos de quantas horas de janela para a migração?",
        "(eu) Umas quatro horas, se o teste de carga desta semana passar.",
        "(eles) Decidido então: sábado dia vinte, das duas às seis da manhã.",
        "(eles) Você avisa os clientes até quarta-feira?",
        "(eu) Aviso sim.",
        "(eles) E quem fica de plantão se precisar de rollback?",
    ];
    let _ = show_panel(&app).await;
    {
        let mut session = SESSION.lock().unwrap();
        *session = Session::default();
        session.recording = true;
        session.segments = LINES
            .iter()
            .enumerate()
            .map(|(i, text)| (format!("10:00:{:02}", i * 7), text.to_string()))
            .collect();
    }
    let _ = app.emit_to(PANEL, "copilot-session", json!({"recording": true}));

    let started = Instant::now();
    match run_tips(app.clone()).await {
        Ok(()) => {
            let (tips, summary) = {
                let session = SESSION.lock().unwrap();
                (session.tips.chars().count(), session.rolling_summary.chars().count())
            };
            log::info!(
                "Copiloto[ensaio]: dicas ok ({} caracteres, resumo rolante {}) em {:.1}s",
                tips, summary, started.elapsed().as_secs_f32()
            );
        }
        Err(error) => log::warn!("Copiloto[ensaio]: dicas FALHARAM: {}", error),
    }

    let started = Instant::now();
    match copilot_ask(app.clone(), None, None).await {
        Ok(answer) => log::info!(
            "Copiloto[ensaio]: pergunta ok ({} caracteres) em {:.1}s",
            answer.chars().count(), started.elapsed().as_secs_f32()
        ),
        Err(error) => log::warn!("Copiloto[ensaio]: pergunta FALHOU: {}", error),
    }

    // Mesmo tratamento do evento `recording-stopped` de uma gravação real.
    let started = Instant::now();
    let stopped = json!({"meeting_name": "Ensaio do copiloto"}).to_string();
    match on_recording_stopped(app.clone(), &stopped).await {
        Some(Ok(path)) => log::info!(
            "Copiloto[ensaio]: nota final ok em {:.1}s -> {}",
            started.elapsed().as_secs_f32(), path
        ),
        Some(Err(error)) => log::warn!("Copiloto[ensaio]: nota final FALHOU: {}", error),
        None => log::warn!("Copiloto[ensaio]: nota automática desligada (auto_note = false)"),
    }
}

fn register_shortcuts(app: &AppHandle, config: &CopilotConfig) {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

    let shortcuts = app.global_shortcut();
    if !config.ask_shortcut.trim().is_empty() {
        let result = shortcuts.on_shortcut(config.ask_shortcut.trim(), |app, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = show_panel(&app).await;
                    let _ = copilot_ask(app, None, None).await;
                });
            }
        });
        if result.is_err() {
            log::warn!("Copiloto: não consegui registrar o atalho de pergunta");
        }
    }
    if !config.panel_shortcut.trim().is_empty() {
        let result = shortcuts.on_shortcut(config.panel_shortcut.trim(), |app, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = toggle_panel(&app).await;
                });
            }
        });
        if result.is_err() {
            log::warn!("Copiloto: não consegui registrar o atalho do painel");
        }
    }
}

// ---------------------------------------------------------------------------
// Comandos Tauri
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn copilot_get_state(app: AppHandle) -> Result<serde_json::Value, String> {
    log::debug!("Copiloto: painel pediu o estado");
    let config = cfg();
    let session = SESSION.lock().unwrap();
    Ok(json!({
        "config": config,
        "recording": session.recording,
        "segments": session.segments.len(),
        "tips": session.tips,
        "answer": session.answer,
        "note_path": session.note_path,
        "protection": protection(&app),
    }))
}

#[tauri::command]
pub async fn copilot_save_config(app: AppHandle, config: CopilotConfig) -> Result<(), String> {
    let endpoint = config.endpoint.trim();
    if !endpoint.starts_with("http://") && !endpoint.starts_with("https://") {
        return Err("O endpoint precisa começar com http:// ou https://".into());
    }
    persist_config(&app, &config)?;
    *CONFIG.lock().unwrap() = config;
    Ok(())
}

#[tauri::command]
pub async fn copilot_show_panel(app: AppHandle) -> Result<(), String> {
    show_panel(&app).await
}

#[tauri::command]
pub async fn copilot_tips_now(app: AppHandle) -> Result<(), String> {
    run_tips(app).await
}

/// Pergunta sob demanda: janela recente + resumo rolante + contexto escolhido.
#[tauri::command]
pub async fn copilot_ask(
    app: AppHandle,
    question: Option<String>,
    context: Option<String>,
) -> Result<String, String> {
    let config = cfg();
    let (summary, window) = {
        let session = SESSION.lock().unwrap();
        (
            session.rolling_summary.clone(),
            recent_window(&session.segments, config.window_chars),
        )
    };
    let question = question.unwrap_or_default();
    let context = context.unwrap_or_default();
    if window.trim().is_empty() && question.trim().is_empty() {
        let error = "Sem transcrição recente e sem pergunta digitada.".to_string();
        let _ = app.emit_to(PANEL, "copilot-answer", json!({"error": error, "done": true}));
        return Err(error);
    }

    let mut user = String::new();
    if !summary.is_empty() {
        user.push_str(&format!("Resumo da reunião até aqui:\n{}\n\n", summary));
    }
    if !window.trim().is_empty() {
        user.push_str(&format!("Trecho recente da transcrição:\n{}\n\n", window));
    }
    if !context.trim().is_empty() {
        user.push_str(&format!("Contexto extra que eu escolhi:\n{}\n\n", context.trim()));
    }
    if question.trim().is_empty() {
        user.push_str("Me ajude agora: responda à última pergunta feita na reunião.");
    } else {
        user.push_str(&format!("Minha pergunta: {}", question.trim()));
    }

    let _ = app.emit_to(PANEL, "copilot-answer", json!({"text": "", "done": false}));
    let emitter = app.clone();
    let result = chat_stream(&config, &config.fast_model, ASK_SYSTEM, &user, 900, move |full| {
        let _ = emitter.emit_to(PANEL, "copilot-answer", json!({"text": full, "done": false}));
    })
    .await;

    match result {
        Ok(answer) => {
            SESSION.lock().unwrap().answer = answer.clone();
            let _ = app.emit_to(PANEL, "copilot-answer", json!({"text": answer, "done": true}));
            Ok(answer)
        }
        Err(error) => {
            let _ = app.emit_to(PANEL, "copilot-answer", json!({"error": error, "done": true}));
            Err(error)
        }
    }
}

/// Nota final em Markdown (resumo, decisões, action items, perguntas sem resposta).
#[tauri::command]
pub async fn copilot_final_note(app: AppHandle) -> Result<String, String> {
    if NOTE_BUSY.swap(true, Ordering::SeqCst) {
        return Err("A nota final já está sendo gerada.".into());
    }
    let _ = app.emit_to(PANEL, "copilot-note", json!({"text": "", "done": false}));
    let result = build_final_note(&app).await;
    NOTE_BUSY.store(false, Ordering::SeqCst);
    match &result {
        Ok(path) => {
            log::info!("Copiloto: nota final salva");
            SESSION.lock().unwrap().note_path = Some(path.clone());
            let _ = app.emit_to(PANEL, "copilot-note", json!({"path": path, "done": true}));
        }
        Err(error) => {
            log::warn!("Copiloto: nota final não foi gerada: {}", error);
            let _ = app.emit_to(PANEL, "copilot-note", json!({"error": error, "done": true}));
        }
    }
    result
}

/// Liga/desliga o modo oculto na janela principal e devolve o estado real medido.
#[tauri::command]
pub async fn copilot_set_main_protection(
    app: AppHandle,
    enabled: bool,
) -> Result<serde_json::Value, String> {
    if let Some(main) = app.get_webview_window("main") {
        main.set_content_protected(enabled).map_err(|e| e.to_string())?;
    }
    let config = {
        let mut config = CONFIG.lock().unwrap();
        config.protect_main_window = enabled;
        config.clone()
    };
    persist_config(&app, &config)?;
    tokio::time::sleep(Duration::from_millis(400)).await;
    Ok(protection(&app))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Servidor HTTP de uma resposta só, no lugar do proxy LiteLLM.
    async fn mock_llm(status: &'static str, body: &'static str) -> CopilotConfig {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = vec![0u8; 16384];
            let _ = socket.read(&mut request).await;
            let response = format!(
                "HTTP/1.1 {}\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n{}",
                status, body
            );
            socket.write_all(response.as_bytes()).await.unwrap();
            let _ = socket.shutdown().await;
        });
        CopilotConfig {
            endpoint: format!("http://{}/v1", address),
            ..CopilotConfig::default()
        }
    }

    #[tokio::test]
    async fn streaming_junta_os_deltas_e_avisa_a_cada_trecho() {
        let config = mock_llm(
            "200 OK",
            "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n\
             data: {\"choices\":[{\"delta\":{\"content\":\"Olá\"}}]}\n\n\
             data: {\"choices\":[{\"delta\":{\"content\":\", reunião\"}}]}\n\n\
             data: [DONE]\n\n",
        )
        .await;
        let mut seen = Vec::new();
        let full = chat_stream(&config, "copilot-fast", "sistema", "usuário", 50, |text| {
            seen.push(text.to_string())
        })
        .await
        .unwrap();
        assert_eq!(full, "Olá, reunião");
        assert_eq!(seen, vec!["Olá".to_string(), "Olá, reunião".to_string()]);
    }

    #[tokio::test]
    async fn erro_do_llm_vira_mensagem_com_o_status() {
        let config = mock_llm("401 Unauthorized", "{\"error\":\"chave inválida\"}").await;
        let error = chat_stream(&config, "copilot-fast", "s", "u", 50, |_| {})
            .await
            .unwrap_err();
        assert!(error.contains("401"), "{error}");
        assert!(error.contains("chave inválida"), "{error}");
    }

    #[test]
    fn resumo_rolante_fica_fora_do_que_o_painel_mostra() {
        let full = "DICAS\n- confirme o prazo\n===RESUMO===\nFalaram do prazo.";
        assert_eq!(
            split_tips(full),
            ("DICAS\n- confirme o prazo".to_string(), "Falaram do prazo.".to_string())
        );
        assert_eq!(visible_tips(full), "DICAS\n- confirme o prazo");
        // marcador ainda chegando pela metade no streaming
        assert_eq!(visible_tips("DICAS\n- confirme o prazo\n===RES"), "DICAS\n- confirme o prazo");
        assert_eq!(visible_tips("DICAS\n- confirme o prazo\n=="), "DICAS\n- confirme o prazo");
    }

    #[test]
    fn janela_recente_guarda_o_fim_da_conversa() {
        let segments: Vec<(String, String)> = (0..50)
            .map(|i| (format!("10:{:02}", i), format!("fala número {}", i)))
            .collect();
        let window = recent_window(&segments, 100);
        assert!(window.ends_with("[10:49] fala número 49"), "{window}");
        assert!(!window.contains("fala número 0\n"), "{window}");
        assert!(window.lines().count() < 10, "{window}");
        // um trecho maior que o orçamento ainda é enviado inteiro
        let big = vec![("10:00".to_string(), "x".repeat(500))];
        assert!(recent_window(&big, 100).contains(&"x".repeat(500)));
    }
}
