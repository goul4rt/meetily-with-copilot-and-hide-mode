# Changelog do fork

Mudanças deste fork em relação ao [Meetily](https://github.com/Zackriya-Solutions/meetily) 0.5.0. O histórico do projeto original está nas [releases dele](https://github.com/Zackriya-Solutions/meetily/releases).

## [Não lançado]

### Adicionado

- **Projetos de trabalho**: uma segunda pasta de material, com uma subpasta por projeto. O copiloto lê os documentos do projeto escolhido (visão geral primeiro, até 44 mil caracteres), sem código, dependências nem arquivos com cara de segredo. As notas vão para uma subpasta com o nome do projeto.
- **Gravar/parar** pelo notch, pelo painel e com `Control+Alt+R`, sem trazer a janela principal para frente.

### Mudado

- Painel: o card "Material de apoio" vem primeiro e busca vagas e projetos juntos, com uma etiqueta de origem.
- README: crédito ao Perssua como inspiração.

## [0.5.0-copiloto.1] - 2026-12-11

Primeira versão pública do fork. Só macOS.

### Adicionado

- **Copiloto ao vivo**: dicas a cada 45 s ou logo depois de uma pergunta, resposta sob demanda (`Control+Alt+Space`) e nota final em Markdown ao parar a gravação. Fala com qualquer endpoint compatível com a API da OpenAI, com um modelo rápido para o ao vivo e um forte para a nota.
- **Notch** no topo da tela com a dica do momento. Abre sozinho quando há algo útil e fecha quando não há. Mostrar ou esconder: `Control+Alt+H`.
- **Proteção contra captura de tela** no notch e no painel, criada antes de a janela aparecer e conferida no WindowServer (`kCGWindowSharingState`). Sem confirmação, o conteúdo fica oculto.
- **Ler a tela** (`Control+Alt+S` ou botão no notch): lê o texto da janela da frente pela API de Acessibilidade, sem captura de pixels, e responde em cima dele. Dá prioridade ao texto selecionado. Em navegadores Chromium, faz uma segunda leitura porque a página só é montada depois do primeiro pedido.
- **Sessão preparada**: tipo (conversa, entrevista, pitch, venda, 1:1), contexto digitado ou ditado e um roteiro escrito pelo modelo forte (objetivo, objeções prováveis, cuidados, checklist), editável e seguido pelo copiloto. Se estiver desatualizado, é gerado ao começar a gravar.
- **Ditado** do contexto pelo microfone, transcrito localmente pelo mesmo motor do app.
- **Modo entrevista**: lê a pasta da vaga (descrição, currículo adaptado, histórias STAR, lições anteriores) e, ao parar, salva a análise e a transcrição na pasta da vaga.
- **Meu jeito de responder**: perfil em primeira pessoa aprendido das suas falas, atualizado ao fim de cada conversa com pelo menos 8 falas suas.
- **Eu x eles**: marca cada trecho da transcrição do copiloto pela energia do microfone e do áudio do sistema antes da mixagem.
- **Modo discreto**: sem ícone na barra de menus, janela principal fora da captura e, durante a gravação, sem ícone no Dock.
- Item "Copiloto (painel)" no menu da bandeja (quando o modo discreto está desligado).
- `scripts/copilot-install.sh` (instala o build em `/Applications`) e `scripts/capture-probe.swift` (mede se uma janela protegida sai na captura).

### Mudado

- Notas em tom pessoal, em primeira pessoa e sem jargão corporativo. Seções vazias são omitidas.
- VAD com pausa de 1 s em vez de 0,5 s, para trechos com mais contexto. Trechos acima de ~25 s são cortados no ponto mais silencioso.
- Português como idioma padrão da transcrição.
- O plugin de atalho global fica fixo em `=2.3.2`, porque versões novas exigem atualizar o Tauri inteiro. O `rust-toolchain.toml` fixa o Rust 1.99.1.

### Removido

- Atualização automática: sem endpoint, o app não é trocado pela release do Meetily original.

### Corrigido

- A nota final não saía quando a gravação era parada pelo botão da tela. Agora o copiloto ouve o evento `recording-stopped`, que sai em todo caminho de parada.
