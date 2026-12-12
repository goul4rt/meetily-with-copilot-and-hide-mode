//! Material de apoio de uma conversa de trabalho: a pasta de um projeto.
//!
//! A raiz tem uma pasta por projeto (cliente, sistema, demanda), com código e documentos
//! misturados. Só os documentos entram: README, ADRs, notas e diagramas em texto, dos
//! mais rasos e mais "de visão geral" para os mais fundos, até um teto de caracteres.

use super::briefing::Briefing;
use std::path::{Path, PathBuf};

/// Teto do material inteiro (caracteres): o mesmo das vagas.
const TOTAL_CAP: usize = 44_000;
/// Teto por arquivo, para um documento grande não tomar o material todo.
const FILE_CAP: usize = 6_000;
/// Arquivo maior que isso é dump, log ou export: fica de fora.
const MAX_FILE_BYTES: u64 = 300_000;
const MAX_WALK: usize = 20_000;
const MAX_DEPTH: usize = 6;

const DOC_EXTENSIONS: [&str; 6] = ["md", "mdx", "txt", "puml", "adoc", "rst"];
const SKIP_DIRS: [&str; 16] = [
    "node_modules", ".git", ".venv", "venv", "dist", "build", "target", "__pycache__", ".next",
    "Pods", "coverage", ".idea", ".vscode", "vendor", ".gradle", ".expo",
];
/// Nomes de arquivo que podem guardar segredo (env de exemplo às vezes vem preenchido).
const SECRET_HINTS: [&str; 6] = ["env", "secret", "credential", "password", "token", "chave"];
/// Nomes que costumam explicar o projeto: entram primeiro.
const OVERVIEW_HINTS: [&str; 14] = [
    "readme", "claude", "agents", "contexto", "context", "overview", "visao", "arquitetura",
    "architecture", "adr", "decis", "requisito", "escopo", "proposta",
];

/// Pastas de projeto (filhas diretas, não ocultas) que contêm todas as palavras de
/// `query`, da modificada mais recentemente para a mais antiga.
pub fn list(root: &Path, query: &str, limit: usize) -> Vec<String> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut found: Vec<(std::time::SystemTime, String)> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let modified = entry.metadata().and_then(|m| m.modified()).ok()?;
            Some((modified, name))
        })
        .filter(|(_, name)| !name.starts_with('.'))
        .filter(|(_, name)| {
            let lower = name.to_lowercase();
            words.iter().all(|word| lower.contains(word))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().take(limit).map(|(_, name)| name).collect()
}

/// Documento candidato: caminho relativo, profundidade e se o nome sugere visão geral.
struct Doc {
    rel: String,
    path: PathBuf,
    depth: usize,
    overview: bool,
    bytes: u64,
}

fn walk(dir: &Path, base: &Path, depth: usize, seen: &mut usize, out: &mut Vec<Doc>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        *seen += 1;
        if *seen > MAX_WALK {
            return;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            if !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_str()) {
                walk(&path, base, depth + 1, seen, out);
            }
            continue;
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if !kind.is_file() || !DOC_EXTENSIONS.contains(&ext.as_str()) {
            continue;
        }
        let bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if bytes == 0 || bytes > MAX_FILE_BYTES {
            continue;
        }
        let rel = path.strip_prefix(base).unwrap_or(&path).to_string_lossy().to_string();
        let lower = rel.to_lowercase();
        // Pode ter segredo: não vai para o LLM.
        let file = name.to_lowercase();
        if SECRET_HINTS.iter().any(|hint| file.contains(hint)) {
            continue;
        }
        out.push(Doc {
            overview: OVERVIEW_HINTS.iter().any(|hint| lower.contains(hint)),
            rel,
            path,
            depth,
            bytes,
        });
    }
}

/// Ordem de leitura: visão geral antes, raso antes de fundo, pequeno antes de grande.
fn rank(docs: &mut [Doc]) {
    docs.sort_by(|a, b| {
        b.overview
            .cmp(&a.overview)
            .then(a.depth.cmp(&b.depth))
            .then(a.bytes.cmp(&b.bytes))
            .then(a.rel.cmp(&b.rel))
    });
}

fn cut(text: &str, cap: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= cap {
        return text.to_string();
    }
    let kept: String = text.chars().take(cap).collect();
    format!("{kept}\n[…cortado]")
}

/// Lê os documentos do projeto `folder`, que precisa ser uma pasta filha direta de `root`.
pub fn load(root: &Path, folder: &str) -> Result<Briefing, String> {
    if folder.is_empty() || folder.contains(['/', '\\']) || folder.starts_with('.') {
        return Err("Escolha uma pasta da lista.".into());
    }
    let dir = root.join(folder);
    if !dir.is_dir() {
        return Err(format!("Não achei a pasta {folder}."));
    }
    let mut docs = Vec::new();
    let mut seen = 0;
    walk(&dir, &dir, 0, &mut seen, &mut docs);
    let total_docs = docs.len();
    rank(&mut docs);

    let mut files = Vec::new();
    let mut parts = vec![format!(
        "# Material do projeto {folder}\nDocumentos do projeto em que eu trabalho. Use para entender o \
         assunto, os termos e as decisões já tomadas. Não invente nada além do que está aqui."
    )];
    let mut total = parts[0].len();
    for doc in &docs {
        if total >= TOTAL_CAP {
            break;
        }
        let Ok(text) = std::fs::read_to_string(&doc.path) else { continue };
        if text.trim().is_empty() {
            continue;
        }
        let room = (TOTAL_CAP - total).min(FILE_CAP);
        if room < 400 {
            break;
        }
        let part = format!("## {}\n{}", doc.rel, cut(&text, room));
        total += part.len();
        parts.push(part);
        files.push(doc.rel.clone());
    }
    if files.is_empty() {
        return Err(format!(
            "A pasta {folder} não tem documentos em texto (.md, .txt, .puml…) para usar."
        ));
    }
    if total_docs > files.len() {
        parts.push(format!(
            "(Entraram {} de {} documentos do projeto; os demais ficaram de fora pelo tamanho.)",
            files.len(),
            total_docs
        ));
    }
    Ok(Briefing { folder: folder.to_string(), dir, files, text: parts.join("\n\n") })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("copiloto-projeto-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn le_documentos_com_visao_geral_primeiro_e_ignora_codigo_e_dependencias() {
        let root = tmp("ordem");
        let p = root.join("sistema");
        std::fs::create_dir_all(p.join("docs/adr")).unwrap();
        std::fs::create_dir_all(p.join("node_modules/lib")).unwrap();
        std::fs::create_dir_all(p.join("src")).unwrap();
        std::fs::write(p.join("docs/notas.md"), "notas soltas").unwrap();
        std::fs::write(p.join("docs/adr/001-banco.md"), "usamos postgres").unwrap();
        std::fs::write(p.join("README.md"), "o sistema faz X").unwrap();
        std::fs::write(p.join("node_modules/lib/README.md"), "lixo").unwrap();
        std::fs::write(p.join("src/main.ts"), "codigo").unwrap();
        std::fs::write(p.join("env.example.txt"), "API_KEY=abc").unwrap();

        let b = load(&root, "sistema").unwrap();
        assert_eq!(b.files, vec!["README.md", "docs/adr/001-banco.md", "docs/notas.md"]);
        assert!(b.text.contains("o sistema faz X"));
        assert!(!b.text.contains("lixo"));
        assert!(!b.text.contains("codigo"));
    }

    #[test]
    fn respeita_o_teto_e_avisa_o_que_ficou_de_fora() {
        let root = tmp("teto");
        let p = root.join("grande");
        std::fs::create_dir_all(&p).unwrap();
        for i in 0..20 {
            std::fs::write(p.join(format!("doc{i:02}.md")), "x".repeat(5_000)).unwrap();
        }
        let b = load(&root, "grande").unwrap();
        assert!(b.text.chars().count() <= TOTAL_CAP + 500);
        assert!(b.files.len() < 20);
        assert!(b.text.contains("de 20 documentos"));
    }

    #[test]
    fn recusa_pasta_fora_da_raiz_e_lista_por_palavra() {
        let root = tmp("lista");
        std::fs::create_dir_all(root.join("Faturamento")).unwrap();
        std::fs::create_dir_all(root.join("portal-credito")).unwrap();
        std::fs::create_dir_all(root.join(".escondida")).unwrap();
        assert!(load(&root, "../etc").is_err());
        assert_eq!(list(&root, "fat", 8), vec!["Faturamento"]);
        assert_eq!(list(&root, "", 8).len(), 2);
    }

    /// Manual: `MEETILY_PROJECTS=~/pasta cargo test ... -- --ignored le_projetos_reais --nocapture`.
    /// Só imprime quantidades e nomes de arquivo, nunca o conteúdo.
    #[test]
    #[ignore]
    fn le_projetos_reais() {
        let root = PathBuf::from(std::env::var("MEETILY_PROJECTS").expect("MEETILY_PROJECTS"));
        for name in list(&root, "", 50) {
            let started = std::time::Instant::now();
            match load(&root, &name) {
                Ok(b) => println!(
                    "{name}: {} docs, {} caracteres em {:?}; primeiros: {:?}",
                    b.files.len(),
                    b.text.chars().count(),
                    started.elapsed(),
                    b.files.iter().take(4).collect::<Vec<_>>()
                ),
                Err(e) => println!("{name}: {e}"),
            }
        }
    }
}
