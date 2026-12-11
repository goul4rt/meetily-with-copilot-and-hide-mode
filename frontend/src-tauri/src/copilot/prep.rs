//! Preparação da sessão: o que o dono da gravação conta antes de começar (tipo da
//! conversa e contexto, digitado ou ditado) e o roteiro que o planejador escreve a
//! partir disso. O roteiro vira parte das instruções do copiloto durante a conversa.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// Tipos de conversa oferecidos no painel: (id, rótulo).
pub const KINDS: [(&str, &str); 5] = [
    ("conversa", "Conversa"),
    ("entrevista", "Entrevista"),
    ("pitch", "Pitch"),
    ("venda", "Venda"),
    ("1on1", "1:1"),
];

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Prep {
    /// Um dos ids de `KINDS`.
    pub kind: String,
    /// O que ele contou: com quem, sobre o quê, o que quer.
    pub context: String,
    /// Roteiro escrito pelo planejador (editável no painel).
    pub playbook: String,
    /// Impressão digital do que gerou o roteiro; diferente da atual = roteiro desatualizado.
    pub playbook_for: String,
}

pub fn kind_label(kind: &str) -> &'static str {
    KINDS
        .iter()
        .find(|(id, _)| *id == kind)
        .map(|(_, label)| *label)
        .unwrap_or("Conversa")
}

impl Prep {
    /// Há algo preparado: contexto ou roteiro.
    pub fn active(&self) -> bool {
        !self.context.trim().is_empty() || !self.playbook.trim().is_empty()
    }

    /// O que define o roteiro: tipo, contexto e a vaga escolhida (se houver).
    pub fn fingerprint(&self, job: Option<&str>) -> String {
        format!("{}\n{}\n{}", self.kind, self.context.trim(), job.unwrap_or(""))
    }

    /// Precisa (re)gerar o roteiro antes da conversa.
    pub fn stale(&self, job: Option<&str>) -> bool {
        !self.context.trim().is_empty()
            && (self.playbook.trim().is_empty() || self.playbook_for != self.fingerprint(job))
    }

    /// Bloco para o prompt de sistema do copiloto ao vivo.
    pub fn render(&self) -> String {
        let mut out = format!("# Preparação desta sessão\n\nTipo de conversa: {}", kind_label(&self.kind));
        if !self.context.trim().is_empty() {
            out.push_str(&format!("\n\n## O que ele contou antes de começar\n{}", self.context.trim()));
        }
        if !self.playbook.trim().is_empty() {
            out.push_str(&format!("\n\n## Roteiro\n{}", self.playbook.trim()));
        }
        out
    }

    pub fn load(path: &Path) -> Prep {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|body| serde_json::from_str(&body).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let body = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, body).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prep(context: &str) -> Prep {
        Prep { kind: "pitch".into(), context: context.into(), ..Prep::default() }
    }

    #[test]
    fn sem_contexto_nem_roteiro_nao_ha_sessao_preparada() {
        assert!(!Prep::default().active());
        assert!(!prep("   ").active());
        assert!(prep("Pitch para a Acme").active());
    }

    #[test]
    fn roteiro_fica_desatualizado_quando_muda_tipo_contexto_ou_vaga() {
        let mut p = prep("Pitch para a Acme");
        assert!(p.stale(None), "sem roteiro ainda");
        p.playbook = "## Objetivo\nFechar piloto.".into();
        p.playbook_for = p.fingerprint(None);
        assert!(!p.stale(None));
        assert!(p.stale(Some("2026-12-11-acme-ai-engineer")), "trocou a vaga");
        let mut other_kind = p.clone();
        other_kind.kind = "venda".into();
        assert!(other_kind.stale(None));
        let mut other_context = p.clone();
        other_context.context.push_str(" com o CTO");
        assert!(other_context.stale(None));
        // Roteiro editado à mão sem contexto: não há o que regerar.
        let manual = Prep { playbook: "meu roteiro".into(), ..Prep::default() };
        assert!(!manual.stale(None));
    }

    #[test]
    fn bloco_do_prompt_traz_tipo_contexto_e_roteiro() {
        let mut p = prep("Pitch para a Acme, 10 minutos");
        p.playbook = "## Objetivo\nFechar piloto.".into();
        let text = p.render();
        assert!(text.contains("Tipo de conversa: Pitch"));
        assert!(text.contains("Pitch para a Acme, 10 minutos"));
        assert!(text.ends_with("## Roteiro\n## Objetivo\nFechar piloto."));
        assert_eq!(kind_label("desconhecido"), "Conversa");
    }

    #[test]
    fn salva_e_le_de_volta() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("copilot_session.json");
        let mut p = prep("Pitch para a Acme");
        p.playbook = "roteiro".into();
        p.save(&path).unwrap();
        assert_eq!(Prep::load(&path), p);
        assert_eq!(Prep::load(&dir.path().join("nao-existe.json")), Prep::default());
    }
}
