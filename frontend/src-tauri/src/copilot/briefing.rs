//! Material de apoio de uma entrevista: a pasta da vaga no repositório de candidaturas.
//!
//! O repositório tem uma pasta por vaga (`AAAA-MM-DD-empresa-cargo/`) com a descrição da
//! vaga, o CV enviado e o prep; as histórias e as lições de entrevistas anteriores ficam
//! em `career-ops-data/stories/`. Tudo é lido como texto, cortado por um teto por arquivo
//! e entregue ao LLM como a única fonte do que o candidato pode afirmar.

use std::path::{Path, PathBuf};

/// Material carregado de uma pasta de vaga.
#[derive(Clone, Debug)]
pub struct Briefing {
    /// Nome da pasta da vaga (filha direta da raiz).
    pub folder: String,
    /// Caminho da pasta: é onde a análise e a transcrição são salvas.
    pub dir: PathBuf,
    /// Arquivos que entraram no material, para o painel mostrar.
    pub files: Vec<String>,
    /// Texto pronto para o prompt.
    pub text: String,
}

const STORIES_DIR: &str = "career-ops-data/stories";
const LESSONS_FILE: &str = "_licoes_entrevistas.md";
/// Teto do material inteiro (em caracteres): limita latência e custo de cada dica.
const TOTAL_CAP: usize = 44_000;

fn cut(text: &str, cap: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= cap {
        return text.to_string();
    }
    let kept: String = text.chars().take(cap).collect();
    format!("{kept}\n[…cortado]")
}

fn is_job_folder(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() > 11
        && bytes[..10].iter().enumerate().all(|(i, b)| match i {
            4 | 7 => *b == b'-',
            _ => b.is_ascii_digit(),
        })
        && bytes[10] == b'-'
}

/// Pastas de vaga cujo nome contém todas as palavras de `query`, da mais recente para a mais antiga.
pub fn list(root: &Path, query: &str, limit: usize) -> Vec<String> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| is_job_folder(name))
        .filter(|name| {
            let lower = name.to_lowercase();
            words.iter().all(|word| lower.contains(word))
        })
        .collect();
    names.sort_by(|a, b| b.cmp(a));
    names.truncate(limit);
    names
}

/// O CV como o entrevistador leu, sem os dados de contato (não precisam ir para o LLM).
fn render_cv(json: &str) -> Option<String> {
    let data: serde_json::Value = serde_json::from_str(json).ok()?;
    let text = |value: &serde_json::Value| value.as_str().unwrap_or("").trim().to_string();
    let mut out = vec![text(&data["headline"]), text(&data["summary"])];
    let bullets = |item: &serde_json::Value, out: &mut Vec<String>| {
        for bullet in item["bullets"].as_array().into_iter().flatten() {
            out.push(format!("- {}", text(bullet)));
        }
    };
    for job in data["experience"].as_array().into_iter().flatten() {
        out.push(format!(
            "\n{} — {} ({})",
            text(&job["title"]),
            text(&job["company"]),
            text(&job["period"])
        ));
        bullets(job, &mut out);
    }
    for project in data["projects"].as_array().into_iter().flatten() {
        out.push(format!(
            "\nProjeto {}: {} {}",
            text(&project["name"]),
            text(&project["tagline"]),
            text(&project["meta"])
        ));
        bullets(project, &mut out);
    }
    for skill in data["technical_skills"].as_array().into_iter().flatten() {
        out.push(format!("{}: {}", text(&skill["category"]), text(&skill["items"])));
    }
    let rendered = out.join("\n").trim().to_string();
    (!rendered.is_empty()).then_some(rendered)
}

/// Arquivos que o próprio copiloto grava na pasta: não voltam como material.
fn is_own_output(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.starts_with("entrevista_") || lower.starts_with("transcricao") || lower.contains("transcript")
}

/// Seções do material e de onde cada uma veio.
#[derive(Default)]
struct Material {
    files: Vec<String>,
    parts: Vec<String>,
}

impl Material {
    /// Acrescenta uma seção, cortada em `cap` caracteres; texto ausente ou vazio não entra.
    fn add(&mut self, label: &str, source: &str, text: Option<String>, cap: usize) {
        if let Some(text) = text.filter(|text| !text.trim().is_empty()) {
            self.files.push(source.to_string());
            self.parts.push(format!("## {}\n{}", label, cut(&text, cap)));
        }
    }
}

/// Lê o material da vaga `folder`, que precisa ser uma pasta filha direta de `root`.
pub fn load(root: &Path, folder: &str) -> Result<Briefing, String> {
    if folder.is_empty() || folder.contains(['/', '\\']) || folder.starts_with('.') {
        return Err("Escolha uma pasta da lista.".into());
    }
    let dir = root.join(folder);
    if !dir.is_dir() {
        return Err(format!("Não achei a pasta {}.", dir.display()));
    }

    let mut material = Material::default();
    let read = |path: PathBuf| std::fs::read_to_string(path).ok();

    material.add("Vaga (o que eles pedem)", "job_description.md", read(dir.join("job_description.md")), 6_000);
    material.add(
        "CV que o entrevistador leu",
        "adapted_data.json",
        read(dir.join("adapted_data.json")).and_then(|json| render_cv(&json)),
        9_000,
    );
    material.add(
        "Pontos esticados do CV (cuidado ao afirmar)",
        "stretch.md",
        read(dir.join("stretch.md")),
        2_500,
    );
    material.add("Prep desta entrevista", "interview_prep.md", read(dir.join("interview_prep.md")), 10_000);
    material.add(
        "Roteiro de treino desta vaga",
        "treino_entrevista.md",
        read(dir.join("treino_entrevista.md")),
        4_000,
    );

    // Pasta sem os arquivos padrão (ex.: só anotações de estudo): entra o que houver de texto.
    if material.parts.is_empty() {
        let mut extra: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                let is_text = matches!(path.extension().and_then(|e| e.to_str()), Some("md" | "txt"));
                is_text && !is_own_output(name)
            })
            .collect();
        extra.sort();
        for path in extra {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
            material.add(&format!("Anotações ({name})"), &name, read(path), 12_000);
        }
    }

    let stories_dir = root.join(STORIES_DIR);
    let mut stories = read(stories_dir.join("_index.md")).unwrap_or_default();
    let mut story_files: Vec<PathBuf> = std::fs::read_dir(&stories_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.ends_with(".md") && !name.starts_with('_')
        })
        .collect();
    story_files.sort();
    for path in story_files {
        if let Some(story) = read(path) {
            stories.push_str("\n\n");
            stories.push_str(story.trim());
        }
    }
    material.add("Histórias prontas (STAR)", "histórias STAR", Some(stories), 8_000);
    material.add(
        "Lições de entrevistas anteriores",
        "lições de entrevistas",
        read(stories_dir.join(LESSONS_FILE)),
        7_000,
    );

    if material.parts.is_empty() {
        return Err(format!("A pasta {folder} não tem material de texto para usar."));
    }
    let text = cut(&format!("# Material\n\n{}", material.parts.join("\n\n")), TOTAL_CAP);
    Ok(Briefing { folder: folder.to_string(), dir, files: material.files, text })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn root_with_jobs() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        let job = root.path().join("2026-12-11-acme-ai-engineer");
        fs::create_dir_all(&job).unwrap();
        fs::write(job.join("job_description.md"), "Procuramos pessoa com RAG.").unwrap();
        fs::write(
            job.join("adapted_data.json"),
            r#"{"name":"Fulana","email":"fulana@example.com","phone":"+55 11 90000-0000",
                "headline":"AI Engineer","summary":"Faço agentes.",
                "experience":[{"title":"Engenheira","company":"Acme","period":"2025 - hoje",
                               "bullets":["Cortei 89% dos tokens."]}],
                "technical_skills":[{"category":"IA","items":"RAG, evals"}]}"#,
        )
        .unwrap();
        fs::write(job.join("entrevista_2026-12-11-1000.md"), "análise antiga").unwrap();
        fs::create_dir_all(root.path().join("2026-11-02-acme-backend")).unwrap();
        fs::create_dir_all(root.path().join("2026-12-01-outra-mobile")).unwrap();
        fs::create_dir_all(root.path().join("curriculo_base")).unwrap();
        let stories = root.path().join(STORIES_DIR);
        fs::create_dir_all(&stories).unwrap();
        fs::write(stories.join("_index.md"), "| competência | história |").unwrap();
        fs::write(stories.join("acme-rag.md"), "Situação: triagem cara.").unwrap();
        fs::write(stories.join(LESSONS_FILE), "Erro 1: diminuir o ponto forte.").unwrap();
        root
    }

    #[test]
    fn lista_so_pastas_de_vaga_que_batem_com_a_busca_da_mais_nova_para_a_mais_antiga() {
        let root = root_with_jobs();
        assert_eq!(
            list(root.path(), "ACME", 8),
            vec!["2026-12-11-acme-ai-engineer", "2026-11-02-acme-backend"]
        );
        assert_eq!(list(root.path(), "acme engineer", 8), vec!["2026-12-11-acme-ai-engineer"]);
        // Sem busca: todas as vagas, e nada que não seja pasta de vaga.
        assert_eq!(list(root.path(), "", 8).len(), 3);
        assert_eq!(list(root.path(), "", 2).len(), 2);
    }

    #[test]
    fn material_junta_vaga_cv_historias_e_licoes_sem_dados_de_contato() {
        let root = root_with_jobs();
        let briefing = load(root.path(), "2026-12-11-acme-ai-engineer").unwrap();

        for expected in [
            "Procuramos pessoa com RAG.",
            "Engenheira — Acme (2025 - hoje)",
            "- Cortei 89% dos tokens.",
            "IA: RAG, evals",
            "Situação: triagem cara.",
            "Erro 1: diminuir o ponto forte.",
        ] {
            assert!(briefing.text.contains(expected), "faltou: {expected}");
        }
        assert!(!briefing.text.contains("fulana@example.com"));
        assert!(!briefing.text.contains("90000-0000"));
        // A análise que o próprio copiloto gravou antes não volta como material.
        assert!(!briefing.text.contains("análise antiga"));
        assert_eq!(
            briefing.files,
            vec!["job_description.md", "adapted_data.json", "histórias STAR", "lições de entrevistas"]
        );
        assert_eq!(briefing.dir, root.path().join("2026-12-11-acme-ai-engineer"));
    }

    #[test]
    fn pasta_sem_arquivos_padrao_usa_as_anotacoes_que_houver() {
        let root = root_with_jobs();
        let job = root.path().join("2026-12-01-outra-mobile");
        fs::write(job.join("intensivao.md"), "Ruby em 1 hora.").unwrap();
        fs::write(job.join("transcricao_entrevista_outra.txt"), "fala antiga").unwrap();

        let briefing = load(root.path(), "2026-12-01-outra-mobile").unwrap();
        assert!(briefing.text.contains("Ruby em 1 hora."));
        assert!(!briefing.text.contains("fala antiga"));
    }

    #[test]
    fn arquivo_grande_e_cortado_no_teto() {
        let root = root_with_jobs();
        let job = root.path().join("2026-12-11-acme-ai-engineer");
        fs::write(job.join("job_description.md"), "é".repeat(20_000)).unwrap();

        let briefing = load(root.path(), "2026-12-11-acme-ai-engineer").unwrap();
        assert!(briefing.text.contains("[…cortado]"));
        assert!(briefing.text.matches('é').count() <= 6_000 + 20);
    }

    #[test]
    fn recusa_caminho_fora_da_raiz_e_pasta_que_nao_existe() {
        let root = root_with_jobs();
        assert!(load(root.path(), "../segredo").is_err());
        assert!(load(root.path(), "2026-12-11-acme-ai-engineer/..").is_err());
        assert!(load(root.path(), "").is_err());
        assert!(load(root.path(), "2026-01-01-nao-existe").is_err());
    }
}
