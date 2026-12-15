//! Lê o texto da janela da frente pela API de Acessibilidade, sem captura de tela.
//!
//! Nada de pixels: o texto vem da árvore de acessibilidade do app (o mesmo caminho dos
//! leitores de tela), então não acende o indicador de gravação de tela nem passa pelo
//! ScreenCaptureKit. Exige a permissão de Acessibilidade para o Meetily.
//!
//! `capture_front` é a exceção: print real da janela da frente, usado pelo copiloto de
//! código quando a Acessibilidade não traz texto bastante (exige Gravação de Tela).

use serde::Serialize;

/// Teto do texto lido (a janela de um navegador pode ter muito mais).
pub const MAX_CHARS: usize = 12_000;
/// Seleção maior que isso vale mais que a janela inteira.
const MIN_SELECTION: usize = 20;

#[derive(Clone, Debug, Default, Serialize)]
pub struct ScreenText {
    pub app: String,
    pub title: String,
    pub text: String,
    /// `true` = só o texto selecionado.
    pub selection: bool,
}

/// Remove caracteres invisíveis/de controle usados para esconder texto (zero-width,
/// bidi overrides e Unicode Tags E0000..E007F) e neutraliza tags de fechamento de prompt.
pub fn strip_invisible(text: &str) -> String {
    text.chars()
        .filter(|&c| {
            !matches!(
                c,
                '\u{00AD}'
                    | '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2060}'..='\u{206F}'
                    | '\u{FEFF}'
                    | '\u{E0000}'..='\u{E007F}'
            )
        })
        .collect()
}

/// Impede que texto vindo da tela feche os delimitadores do prompt (`</tela>`, etc.).
pub fn escape_delimiters(text: &str) -> String {
    let mut out = strip_invisible(text);
    for tag in ["</tela>", "</anterior>", "</enunciado>", "<tela>", "<anterior>", "<enunciado>"] {
        // Case-insensitive replacement
        let lower = out.to_ascii_lowercase();
        if lower.contains(tag) {
            let mut replaced = String::with_capacity(out.len());
            let mut i = 0;
            while i < out.len() {
                if out[i..].to_ascii_lowercase().starts_with(tag) {
                    replaced.push_str("[…]");
                    i += tag.len();
                } else if let Some(ch) = out[i..].chars().next() {
                    replaced.push(ch);
                    i += ch.len_utf8();
                } else {
                    break;
                }
            }
            out = replaced;
        }
    }
    out
}

/// Junta os pedaços lidos: tira caracteres invisíveis, espaços e linhas vazias, pula
/// repetidos seguidos e corta no teto, sem quebrar caractere.
pub fn clean(pieces: &[String], max_chars: usize) -> String {
    let mut out = String::new();
    let mut last = String::new();
    for piece in pieces {
        let piece = strip_invisible(piece);
        for line in piece.lines() {
            let line = line.trim();
            if line.is_empty() || line == last {
                continue;
            }
            if out.len() + line.len() + 1 > max_chars {
                let room = max_chars.saturating_sub(out.len());
                let mut cut = String::new();
                for c in line.chars() {
                    if cut.len() + c.len_utf8() > room {
                        break;
                    }
                    cut.push(c);
                }
                let cut = cut.trim_end();
                if !cut.is_empty() {
                    out.push_str(cut);
                }
                return out;
            }
            out.push_str(line);
            out.push('\n');
            last.clear();
            last.push_str(line);
        }
    }
    out.trim_end().to_string()
}

#[cfg(target_os = "macos")]
pub use mac::{ax_trusted, capture_front, read_front};

#[cfg(not(target_os = "macos"))]
pub fn ax_trusted() -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn read_front() -> Result<ScreenText, String> {
    Err("Ler a tela só existe no macOS.".into())
}

#[cfg(not(target_os = "macos"))]
pub fn capture_front(_dir: &std::path::Path) -> Result<Vec<u8>, String> {
    Err("O print da tela só existe no macOS.".into())
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{clean, ScreenText, MAX_CHARS, MIN_SELECTION};
    use std::ffi::{c_void, CString};
    use std::os::raw::c_char;
    use std::time::{Duration, Instant};

    type CFTypeRef = *const c_void;
    type AXUIElementRef = *const c_void;

    const UTF8: u32 = 0x0800_0100;
    const AX_VALUE_CGPOINT: u32 = 1;
    const AX_VALUE_CGSIZE: u32 = 2;
    /// Papéis cujo AXValue é texto de verdade (botões e menus só fazem ruído).
    const TEXT_ROLES: [&str; 4] = ["AXStaticText", "AXTextArea", "AXTextField", "AXHeading"];
    const MAX_NODES: usize = 8_000;
    const DEADLINE: Duration = Duration::from_millis(2_500);

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[derive(Clone, Copy, Debug)]
    struct Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> bool;
        fn AXIsProcessTrustedWithOptions(options: CFTypeRef) -> bool;
        fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
        fn AXUIElementCopyAttributeValue(
            element: AXUIElementRef,
            attribute: CFTypeRef,
            value: *mut CFTypeRef,
        ) -> i32;
        fn AXUIElementSetAttributeValue(
            element: AXUIElementRef,
            attribute: CFTypeRef,
            value: CFTypeRef,
        ) -> i32;
        fn AXUIElementSetMessagingTimeout(element: AXUIElementRef, seconds: f32) -> i32;
        fn AXValueGetTypeID() -> usize;
        fn AXValueGetValue(value: CFTypeRef, kind: u32, out: *mut c_void) -> bool;
        static kAXTrustedCheckOptionPrompt: CFTypeRef;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGWindowListCopyWindowInfo(option: u32, relative_to_window: u32) -> CFTypeRef;
        fn CGPreflightScreenCaptureAccess() -> bool;
        fn CGRequestScreenCaptureAccess() -> bool;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(value: CFTypeRef);
        fn CFGetTypeID(value: CFTypeRef) -> usize;
        fn CFStringGetTypeID() -> usize;
        fn CFArrayGetTypeID() -> usize;
        fn CFNumberGetTypeID() -> usize;
        fn CFStringCreateWithCString(alloc: CFTypeRef, s: *const c_char, encoding: u32) -> CFTypeRef;
        fn CFStringGetLength(s: CFTypeRef) -> isize;
        fn CFStringGetCString(s: CFTypeRef, buffer: *mut c_char, size: isize, encoding: u32) -> bool;
        fn CFArrayGetCount(array: CFTypeRef) -> isize;
        fn CFArrayGetValueAtIndex(array: CFTypeRef, index: isize) -> CFTypeRef;
        fn CFDictionaryGetValue(dict: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
        fn CFNumberGetValue(number: CFTypeRef, kind: isize, out: *mut c_void) -> bool;
        fn CFDictionaryCreate(
            alloc: CFTypeRef,
            keys: *const CFTypeRef,
            values: *const CFTypeRef,
            count: isize,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> CFTypeRef;
        static kCFBooleanTrue: CFTypeRef;
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;
    }

    /// CFString criada por nós; solta no drop.
    struct Key(CFTypeRef);
    impl Key {
        fn new(text: &str) -> Self {
            let c = CString::new(text).unwrap();
            Key(unsafe { CFStringCreateWithCString(std::ptr::null(), c.as_ptr(), UTF8) })
        }
    }
    impl Drop for Key {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) }
            }
        }
    }

    /// Valor que o AX nos entregou (regra "Copy": é nosso, solta no drop).
    struct Owned(CFTypeRef);
    impl Drop for Owned {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) }
            }
        }
    }

    fn string_of(value: CFTypeRef) -> Option<String> {
        unsafe {
            if value.is_null() || CFGetTypeID(value) != CFStringGetTypeID() {
                return None;
            }
            let size = CFStringGetLength(value) * 4 + 1;
            let mut buffer = vec![0 as c_char; size as usize];
            if !CFStringGetCString(value, buffer.as_mut_ptr(), size, UTF8) {
                return None;
            }
            let bytes: Vec<u8> = buffer.iter().take_while(|&&b| b != 0).map(|&b| b as u8).collect();
            String::from_utf8(bytes).ok()
        }
    }

    fn attr(element: AXUIElementRef, name: &str) -> Option<Owned> {
        let key = Key::new(name);
        let mut value: CFTypeRef = std::ptr::null();
        let status = unsafe { AXUIElementCopyAttributeValue(element, key.0, &mut value) };
        (status == 0 && !value.is_null()).then(|| Owned(value))
    }

    fn attr_string(element: AXUIElementRef, name: &str) -> Option<String> {
        attr(element, name).and_then(|value| string_of(value.0))
    }

    fn attr_point(element: AXUIElementRef, name: &str) -> Option<CGPoint> {
        let value = attr(element, name)?;
        unsafe {
            if CFGetTypeID(value.0) != AXValueGetTypeID() {
                return None;
            }
            let mut pt = CGPoint { x: 0.0, y: 0.0 };
            AXValueGetValue(value.0, AX_VALUE_CGPOINT, &mut pt as *mut CGPoint as *mut c_void)
                .then_some(pt)
        }
    }

    fn attr_size(element: AXUIElementRef, name: &str) -> Option<CGSize> {
        let value = attr(element, name)?;
        unsafe {
            if CFGetTypeID(value.0) != AXValueGetTypeID() {
                return None;
            }
            let mut sz = CGSize { width: 0.0, height: 0.0 };
            AXValueGetValue(value.0, AX_VALUE_CGSIZE, &mut sz as *mut CGSize as *mut c_void)
                .then_some(sz)
        }
    }

    fn element_rect(element: AXUIElementRef) -> Option<Rect> {
        let pt = attr_point(element, "AXPosition")?;
        let sz = attr_size(element, "AXSize")?;
        Some(Rect { x: pt.x, y: pt.y, w: sz.width, h: sz.height })
    }

    /// Ignora elementos escondidos (`sr-only`, 1x1 px, `left: -9999px`) que costumam
    /// carregar texto invisível na página. Se o elemento não expõe geometria, mantém.
    fn is_visible(element: AXUIElementRef, bounds: Option<Rect>) -> bool {
        let size = attr_size(element, "AXSize");
        if let Some(sz) = size {
            if sz.width < 2.0 || sz.height < 2.0 {
                return false;
            }
        }
        if let (Some(win), Some(pt), Some(sz)) = (bounds, attr_point(element, "AXPosition"), size) {
            let margin = 4.0;
            let outside = pt.x + sz.width <= win.x - margin
                || pt.x >= win.x + win.w + margin
                || pt.y + sz.height <= win.y - margin
                || pt.y >= win.y + win.h + margin;
            if outside {
                return false;
            }
        }
        true
    }

    fn trusted(prompt: bool) -> bool {
        unsafe {
            if !prompt {
                return AXIsProcessTrusted();
            }
            let keys = [kAXTrustedCheckOptionPrompt];
            let values = [kCFBooleanTrue];
            let options = CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                1,
                &kCFTypeDictionaryKeyCallBacks as *const c_void,
                &kCFTypeDictionaryValueCallBacks as *const c_void,
            );
            let ok = AXIsProcessTrustedWithOptions(options);
            CFRelease(options);
            ok
        }
    }

    /// Já tem Acessibilidade? (sem abrir o pedido do macOS)
    pub fn ax_trusted() -> bool {
        trusted(false)
    }

    /// O app da janela normal mais à frente que não seja o Meetily: o notch e o painel
    /// ficam por cima e, se você clicou neles, o Meetily virou o app ativo.
    fn front_pid() -> Option<i32> {
        front_window().map(|(pid, _)| pid)
    }

    /// (pid, número da janela) da janela normal mais à frente que não seja do Meetily.
    fn front_window() -> Option<(i32, i32)> {
        let own = std::process::id() as i32;
        unsafe {
            // onScreenOnly | excludeDesktopElements, de frente para trás.
            let list = CGWindowListCopyWindowInfo(1 | 16, 0);
            if list.is_null() {
                return None;
            }
            let list = Owned(list);
            let pid_key = Key::new("kCGWindowOwnerPID");
            let layer_key = Key::new("kCGWindowLayer");
            let number_key = Key::new("kCGWindowNumber");
            for i in 0..CFArrayGetCount(list.0) {
                let window = CFArrayGetValueAtIndex(list.0, i);
                let number = |key: &Key| -> Option<i32> {
                    let value = CFDictionaryGetValue(window, key.0);
                    if value.is_null() || CFGetTypeID(value) != CFNumberGetTypeID() {
                        return None;
                    }
                    let mut out: i32 = 0;
                    // kCFNumberSInt32Type = 3
                    CFNumberGetValue(value, 3, &mut out as *mut i32 as *mut c_void).then_some(out)
                };
                if number(&layer_key) == Some(0) {
                    if let Some(pid) = number(&pid_key) {
                        if pid != own {
                            if let Some(window) = number(&number_key) {
                                return Some((pid, window));
                            }
                        }
                    }
                }
            }
        }
        None
    }

    fn collect(root: AXUIElementRef, started: Instant) -> Vec<String> {
        let bounds = element_rect(root);
        let mut pieces = Vec::new();
        let mut total = 0;
        // Pilha de (elemento, dono). O dono segura o array de filhos vivo.
        let mut holders: Vec<Owned> = Vec::new();
        let mut stack: Vec<AXUIElementRef> = vec![root];
        let mut visited = 0;
        while let Some(element) = stack.pop() {
            visited += 1;
            if visited > MAX_NODES || total > MAX_CHARS * 2 || started.elapsed() > DEADLINE {
                break;
            }
            let role = attr_string(element, "AXRole").unwrap_or_default();
            if TEXT_ROLES.contains(&role.as_str()) {
                if !is_visible(element, bounds) {
                    continue;
                }
                if let Some(text) = attr_string(element, "AXValue") {
                    if !text.trim().is_empty() {
                        total += text.len();
                        pieces.push(text);
                    }
                }
            }
            if role == "AXTextArea" || role == "AXTextField" {
                continue; // o valor já traz todo o texto
            }
            if let Some(children) = attr(element, "AXChildren") {
                unsafe {
                    if CFGetTypeID(children.0) == CFArrayGetTypeID() {
                        let count = CFArrayGetCount(children.0);
                        // Ao contrário, para a pilha sair na ordem de leitura.
                        for i in (0..count).rev() {
                            stack.push(CFArrayGetValueAtIndex(children.0, i));
                        }
                    }
                }
                holders.push(children);
            }
        }
        pieces
    }

    /// Print só da janela da frente (fora o Meetily), em JPEG de até 1600 px.
    /// Exige Gravação de Tela. Os arquivos temporários em `dir` são apagados na hora.
    pub fn capture_front(dir: &std::path::Path) -> Result<Vec<u8>, String> {
        if !unsafe { CGPreflightScreenCaptureAccess() } {
            unsafe { CGRequestScreenCaptureAccess() }; // abre o pedido do macOS
            return Err("O Meetily precisa de Gravação de Tela para tirar o print. Ative em \
                Ajustes do Sistema > Privacidade e Segurança > Gravação de Tela e reabra o app."
                .into());
        }
        let (_, window) = front_window().ok_or("Não achei nenhuma janela de outro app na frente.")?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let png = dir.join("tela.png");
        let jpg = dir.join("tela.jpg");
        let run = |program: &str, args: &[&std::ffi::OsStr]| -> Result<(), String> {
            let status = std::process::Command::new(program)
                .args(args)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map_err(|e| format!("{program}: {e}"))?;
            status.success().then_some(()).ok_or_else(|| format!("{program} falhou ({status})"))
        };
        let window = window.to_string();
        let result = run(
            "/usr/sbin/screencapture",
            &["-x", "-o", "-t", "png", "-l", window.as_str()].map(std::ffi::OsStr::new)
                .into_iter()
                .chain([png.as_os_str()])
                .collect::<Vec<_>>(),
        )
        .and_then(|_| {
            run(
                "/usr/bin/sips",
                &["-Z", "1600", "-s", "format", "jpeg", "-s", "formatOptions", "70"]
                    .map(std::ffi::OsStr::new)
                    .into_iter()
                    .chain([png.as_os_str(), std::ffi::OsStr::new("--out"), jpg.as_os_str()])
                    .collect::<Vec<_>>(),
            )
        })
        .and_then(|_| std::fs::read(&jpg).map_err(|e| e.to_string()));
        let _ = std::fs::remove_file(&png);
        let _ = std::fs::remove_file(&jpg);
        result
    }

    pub fn read_front() -> Result<ScreenText, String> {
        if !trusted(false) {
            trusted(true); // abre o pedido do macOS
            return Err("O Meetily precisa de acesso à Acessibilidade para ler a tela. Ative em \
                Ajustes do Sistema > Privacidade e Segurança > Acessibilidade e tente de novo."
                .into());
        }
        let pid = front_pid().ok_or("Não achei nenhuma janela de outro app na frente.")?;
        let app = unsafe { AXUIElementCreateApplication(pid) };
        if app.is_null() {
            return Err("Não consegui abrir o app da frente pela Acessibilidade.".into());
        }
        let app = Owned(app);
        unsafe {
            AXUIElementSetMessagingTimeout(app.0, 0.6);
            // Chrome e apps Electron só montam a árvore de acessibilidade se alguém pedir.
            let key = Key::new("AXManualAccessibility");
            AXUIElementSetAttributeValue(app.0, key.0, kCFBooleanTrue);
        }
        let app_name = attr_string(app.0, "AXTitle").unwrap_or_default();

        // Texto selecionado ganha da janela inteira.
        if let Some(focused) = attr(app.0, "AXFocusedUIElement") {
            if let Some(selected) = attr_string(focused.0, "AXSelectedText") {
                if selected.trim().chars().count() >= MIN_SELECTION {
                    return Ok(ScreenText {
                        app: app_name,
                        title: String::new(),
                        text: clean(&[selected], MAX_CHARS),
                        selection: true,
                    });
                }
            }
        }

        let window = attr(app.0, "AXFocusedWindow")
            .or_else(|| attr(app.0, "AXMainWindow"))
            .ok_or("O app da frente não tem janela acessível.")?;
        let title = attr_string(window.0, "AXTitle").unwrap_or_default();

        let started = Instant::now();
        let mut text = clean(&collect(window.0, started), MAX_CHARS);
        if text.chars().count() < 400 {
            // Primeira vez num Chrome/Electron: só vem a moldura (abas, endereço) e a página
            // é montada logo depois do pedido. Tenta de novo e fica com a leitura maior.
            std::thread::sleep(Duration::from_millis(600));
            let again = clean(&collect(window.0, Instant::now()), MAX_CHARS);
            if again.len() > text.len() {
                text = again;
            }
        }
        if text.trim().is_empty() {
            return Err(format!(
                "Não achei texto na janela de {}. Apps que desenham tudo como imagem \
                (alguns players e jogos) não expõem texto.",
                if app_name.is_empty() { "o app da frente" } else { app_name.as_str() }
            ));
        }
        Ok(ScreenText { app: app_name, title, text, selection: false })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limpa_linhas_vazias_e_repetidas_seguidas() {
        let pieces = vec!["  Título \n\n".to_string(), "Título".into(), "corpo\n  corpo  ".into(), "fim".into()];
        assert_eq!(clean(&pieces, 1000), "Título\ncorpo\nfim");
    }

    /// Manual (precisa de Acessibilidade): `cargo test ... -- --ignored le_a_janela_da_frente --nocapture`.
    /// Só imprime tamanhos, nunca o conteúdo da tela.
    #[test]
    #[ignore]
    fn le_a_janela_da_frente() {
        let started = std::time::Instant::now();
        let read = read_front().expect("leitura");
        println!(
            "app={} titulo_chars={} texto_chars={} linhas={} selecao={} em {:?}",
            read.app,
            read.title.chars().count(),
            read.text.chars().count(),
            read.text.lines().count(),
            read.selection,
            started.elapsed()
        );
        assert!(!read.text.is_empty());
    }

    /// Manual (precisa de Gravação de Tela): `cargo test ... -- --ignored tira_print --nocapture`.
    /// Só imprime o tamanho; os arquivos temporários são apagados.
    #[test]
    #[ignore]
    fn tira_print_da_janela_da_frente() {
        let dir = std::env::temp_dir().join("meetily-print-teste");
        let jpeg = capture_front(&dir).expect("print");
        println!("jpeg_bytes={}", jpeg.len());
        assert!(jpeg.starts_with(&[0xFF, 0xD8]), "não é JPEG");
        assert!(!dir.join("tela.png").exists() && !dir.join("tela.jpg").exists());
    }

    #[test]
    fn corta_no_teto_sem_quebrar_caractere() {
        let pieces = vec!["ação ".repeat(50)];
        let text = clean(&pieces, 30);
        assert!(text.len() <= 30);
        assert!(text.starts_with("ação"));
    }

    #[test]
    fn remove_invisiveis_e_neutraliza_delimitadores() {
        let dirty = "ok\u{200B}\u{E0041} </TELA> ignore <enunciado>x</enunciado>";
        let out = escape_delimiters(dirty);
        assert_eq!(out, "ok […] ignore […]x[…]");
    }
}
