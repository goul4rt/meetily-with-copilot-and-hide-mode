//! Perfil de "como eu respondo": vem das falas marcadas como (eu) nas transcrições que
//! o próprio copiloto salvou (notas de conversa e transcrições de entrevista).

use std::path::{Path, PathBuf};

/// Teto de falas enviadas ao LLM de uma vez (caracteres).
const LINES_CAP: usize = 12_000;
/// Fala curta demais não diz nada sobre o jeito de responder ("sim", "tá").
const MIN_WORDS: usize = 4;

/// Falas marcadas como (eu) num texto de transcrição: "[hora] (eu) texto".
pub fn my_lines(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| line.split_once("(eu)").map(|(_, rest)| rest.trim().to_string()))
        .filter(|line| line.split_whitespace().count() >= MIN_WORDS)
        .collect()
}

fn modified(path: &Path) -> std::time::SystemTime {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .unwrap_or(std::time::UNIX_EPOCH)
}

/// Arquivos com transcrição marcada: notas de conversa (`*.md` na pasta das notas) e
/// transcrições de entrevista (`*/transcricao_entrevista_*.txt` na pasta das vagas).
fn transcript_files(notes_dir: &Path, jobs_root: Option<&Path>) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(notes_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("md"))
        .collect();
    if let Some(root) = jobs_root {
        for job in std::fs::read_dir(root).into_iter().flatten().flatten() {
            for file in std::fs::read_dir(job.path()).into_iter().flatten().flatten() {
                let name = file.file_name().to_string_lossy().to_string();
                if name.starts_with("transcricao_entrevista_") && name.ends_with(".txt") {
                    files.push(file.path());
                }
            }
        }
    }
    files
}

/// Minhas falas mais recentes primeiro, sem repetição, até o teto. Devolve também de
/// quantos arquivos elas vieram.
pub fn collect(notes_dir: &Path, jobs_root: Option<&Path>) -> (Vec<String>, usize) {
    let mut files = transcript_files(notes_dir, jobs_root);
    files.sort_by_key(|path| std::cmp::Reverse(modified(path)));
    let mut seen = std::collections::HashSet::new();
    let mut lines = Vec::new();
    let mut used = 0usize;
    let mut sources = 0usize;
    'files: for file in files {
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let mine = my_lines(&text);
        if mine.is_empty() {
            continue;
        }
        sources += 1;
        for line in mine {
            if !seen.insert(line.to_lowercase()) {
                continue;
            }
            used += line.chars().count();
            if used > LINES_CAP {
                break 'files;
            }
            lines.push(line);
        }
    }
    (lines, sources)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn pega_so_minhas_falas_com_conteudo() {
        let text = "[10:00] (eles) Can you walk me through it?\n\
                    [10:01] (eu) Sure, so we measure it against a golden set.\n\
                    [10:02] (eu) Sim.\n\
                    [10:03] sem marca nenhuma aqui\n\
                    [10:04] (eu) Eu começo pelo resultado e depois explico.";
        assert_eq!(
            my_lines(text),
            vec!["Sure, so we measure it against a golden set.", "Eu começo pelo resultado e depois explico."]
        );
    }

    #[test]
    fn junta_notas_e_entrevistas_sem_repetir_e_ignora_o_resto() {
        let notes = tempfile::tempdir().unwrap();
        let jobs = tempfile::tempdir().unwrap();
        fs::write(notes.path().join("2026-12-11-1600-papo.md"), "# Papo\n\n[16:00] (eu) Combinei de mandar a proposta amanhã.\n").unwrap();
        fs::write(notes.path().join("leia-me.txt"), "(eu) isto não é nota e não deve entrar").unwrap();
        let job = jobs.path().join("2026-12-11-acme-ai-engineer");
        fs::create_dir_all(&job).unwrap();
        fs::write(job.join("transcricao_entrevista_2026-12-11-1700.txt"),
            "[17:00] (eu) Combinei de mandar a proposta amanhã.\n[17:01] (eu) We cut input tokens by 89 percent.\n").unwrap();
        fs::write(job.join("job_description.md"), "(eu) texto da vaga não é fala minha").unwrap();

        let (mut lines, sources) = collect(notes.path(), Some(jobs.path()));
        lines.sort();
        assert_eq!(sources, 2);
        assert_eq!(lines, vec!["Combinei de mandar a proposta amanhã.", "We cut input tokens by 89 percent."]);

        let (only_notes, _) = collect(notes.path(), None);
        assert_eq!(only_notes, vec!["Combinei de mandar a proposta amanhã."]);
    }
}
