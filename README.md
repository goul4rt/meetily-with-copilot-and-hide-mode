# Meetily + Copiloto (fork não oficial)

> Fork pessoal do [Meetily](https://github.com/Zackriya-Solutions/meetily), sem vínculo com os autores originais. Acrescenta um **copiloto de reunião ao vivo** que fica **fora da captura de tela** no macOS. A gravação e a transcrição continuam 100% locais; só o texto vai para o LLM que você configurar.
>
> *Unofficial fork of Meetily that adds a live meeting copilot (tips, answers, interview and pitch prep) shown in a notch that screen sharing does not capture. An open-source take on real-time meeting copilots like Perssua, with on-device recording and transcription. macOS only. Docs in Portuguese.*

**Inspirado no [Perssua](https://perssua.com/pt)**, o copiloto de IA para reuniões em tempo real do Lucas Montano: a ideia de ouvir a conversa e sugerir respostas, fatos e argumentos na hora, numa janela que só você vê. Este fork é uma alternativa **open source e gratuita** a essa ideia, com gravação e transcrição no seu Mac, feita em cima do Meetily, e não tem nenhuma ligação com o Perssua nem com o Meetily.

<p align="center"><a href="https://goul4rt.github.io/meetily-with-copilot-and-hide-mode/"><b>Site do projeto</b></a> · <a href="https://github.com/goul4rt/meetily-with-copilot-and-hide-mode/releases/latest"><b>Baixar para macOS</b></a></p>

<p align="center">
  <img src="docs/copiloto/notch-dicas.png" width="760" alt="Notch do copiloto aberto sobre uma chamada, com a pergunta, o que puxar, um cuidado e o que vale perguntar" />
</p>

## O que o fork adiciona

| | |
| --- | --- |
| **Notch no topo da tela** | Uma pílula preta presa na barra de menus mostra a dica do momento. Abre sozinha quando há algo útil e fecha quando não há. Clique para ver tudo. |
| **Fora da captura de tela** | O notch, o painel e (no modo discreto) a janela principal ficam marcados como não capturáveis. O app confere no WindowServer e, se o sistema não confirmar, esconde o conteúdo. |
| **Dicas ao vivo** | A cada 45 s, ou logo depois de uma pergunta, o modelo rápido lê o trecho recente e diz: qual foi a pergunta, o que puxar, o que evitar e o que vale perguntar. |
| **Resposta na hora** | `Control+Alt+Space` escreve a resposta para a última pergunta da conversa, no seu jeito de falar. |
| **Ler a tela** | `Control+Alt+S` lê o texto da janela da frente pela **API de Acessibilidade** (sem print, sem ScreenCaptureKit) e responde em cima dele. Se houver texto selecionado, usa só a seleção. |
| **Sessão preparada** | Antes de começar, escolha o tipo (conversa, entrevista, pitch, venda, 1:1) e conte o contexto, digitando ou ditando. O modelo forte escreve um roteiro com objetivo, objeções prováveis e checklist, e o copiloto segue esse roteiro durante a conversa. |
| **Projetos de trabalho** | Aponte a pasta dos seus projetos (uma subpasta por cliente ou sistema). Escolha o projeto antes da reunião e o copiloto lê os documentos dele (README, ADRs, notas, diagramas em texto) para entender os termos e as decisões. Código, dependências e arquivos com cara de segredo ficam de fora. |
| **Modo entrevista** | Aponte uma pasta com uma subpasta por vaga (descrição, currículo adaptado, histórias STAR, lições de entrevistas anteriores). As dicas usam esse material, e ao parar sai uma análise da entrevista na pasta da vaga. |
| **Meu jeito de responder** | Um perfil em primeira pessoa aprendido das suas falas nas conversas gravadas. As respostas sugeridas seguem esse perfil. É editável. |
| **Notas em tom pessoal** | Ao parar, sai uma nota em Markdown em primeira pessoa ("combinei", "fiquei de"), sem jargão corporativo, com a transcrição anexada. |
| **Eu x eles** | A transcrição do copiloto marca cada trecho como `(eu)` ou `(eles)` pela energia do microfone e do áudio do sistema, antes da mixagem. Funciona melhor com fone. |
| **Transcrição melhor em português** | VAD com pausa de 1 s (trechos com mais contexto), corte de trechos longos no ponto mais silencioso e português como idioma padrão. Recomendado: Whisper large-v3-turbo. |
| **Gravar pelo notch** | Botão Gravar/Parar no notch e no painel, e `Control+Alt+R`, sem trazer a janela principal para frente. |
| **Modo discreto** | Sem ícone na barra de menus e, durante a gravação, sem ícone no Dock. |

<table>
  <tr>
    <td width="50%"><img src="docs/copiloto/notch-fechado.png" alt="Notch fechado no topo da tela mostrando a pergunta do entrevistador" /><br><sub>Fechado: a dica do momento em uma linha.</sub></td>
    <td width="50%"><img src="docs/copiloto/notch-tela.png" alt="Notch com a resposta gerada a partir do texto lido da tela" /><br><sub>Depois de <code>Control+Alt+S</code>: resposta em cima do que estava na tela.</sub></td>
  </tr>
</table>

<p align="center">
  <img src="docs/copiloto/painel.png" width="360" alt="Painel do copiloto com a sessão de pitch preparada e o roteiro gerado" />
  <br><sub>Painel: material de apoio (vaga ou projeto), preparar a sessão, roteiro editável, pergunta e nota final.</sub>
</p>

Os prints usam dados fictícios. Eles foram feitos num navegador com a API do Tauri simulada, porque o notch e o painel não aparecem em capturas de tela de verdade, e essa é a ideia.

## Atalhos

| Atalho | O que faz |
| --- | --- |
| `Control+Alt+R` | Inicia ou para a gravação |
| `Control+Alt+Space` | Responde à última pergunta da conversa |
| `Control+Alt+S` | Lê a janela da frente e responde em cima dela |
| `Control+Alt+H` | Mostra ou esconde o notch |

## Como rodar

Só macOS (testado no macOS 27 em Apple Silicon).

**Mais rápido:** baixe o `.dmg` da [última release](https://github.com/goul4rt/meetily-with-copilot-and-hide-mode/releases/latest). O app não é assinado pela Apple; depois de arrastar para Aplicativos, libere com `xattr -dr com.apple.quarantine /Applications/meetily.app`. Depois, siga o passo 4.

**Compilando:**

1. Pré-requisitos: Xcode Command Line Tools, `cmake` (`brew install cmake`), Node e Rust. O `rust-toolchain.toml` fixa o Rust 1.99.1.
2. Siga a [preparação do sidecar](docs/BUILDING.md#first-run-sidecar-setup) do Meetily. O `llama-helper` só compila com:
   ```bash
   export CMAKE_DISABLE_FIND_PACKAGE_OpenSSL=TRUE
   ```
3. Build e instalação:
   ```bash
   cd frontend
   npx -y pnpm@9.15.9 install --frozen-lockfile
   npx -y pnpm@9.15.9 run tauri:build
   ../scripts/copilot-install.sh   # copia para /Applications (feche o Meetily antes)
   ```
4. No app, abra o painel (botão **Painel** no notch) e, em **Configuração**, informe um endpoint compatível com a API da OpenAI (por exemplo, um [LiteLLM](https://github.com/BerriAI/litellm)), a chave e os nomes do modelo rápido e do forte. A configuração fica em `~/Library/Application Support/com.meetily.ai/copilot.json`, com permissão 600, e nunca vai para o repositório.
5. Permissões pedidas pelo macOS: microfone e áudio do sistema (gravação) e Acessibilidade (só para ler a tela). Como o build é assinado ad hoc, o macOS pode pedir de novo a cada build.

Para desenvolver: `cd frontend && npx -y pnpm@9.15.9 run tauri:dev`. O código do copiloto está em `frontend/src-tauri/src/copilot/` (Rust e prompts) e em `frontend/public/copilot.*` e `notch.*` (interface).

## Pasta de vagas (modo entrevista)

Em **Configuração > Pasta das vagas**, aponte uma pasta com este formato. Tudo é opcional, exceto o nome da subpasta:

```text
vagas/
├── 2026-12-10-acme-ai-engineer/     # AAAA-MM-DD-empresa-cargo
│   ├── job_description.md           # a vaga
│   ├── adapted_data.json            # currículo adaptado (contatos são ignorados)
│   ├── stretch.md                   # pontos esticados do currículo, para o copiloto avisar
│   ├── interview_prep.md            # preparação desta entrevista
│   └── outras notas .md ou .txt
├── career-ops-data/stories/         # histórias STAR (_index.md + uma por arquivo)
└── _licoes_entrevistas.md           # lições das entrevistas anteriores
```

Ao parar a gravação, o copiloto salva `entrevista_<data>.md` (análise) e `transcricao_entrevista_<data>.txt` na pasta da vaga.

## Pasta de projetos (conversas de trabalho)

Em **Configuração > Pasta dos projetos de trabalho**, aponte uma pasta com uma subpasta por projeto. O copiloto lê `.md`, `.mdx`, `.txt`, `.puml`, `.adoc` e `.rst`, começando pelos que parecem visão geral (README, contexto, arquitetura, ADR, decisões, requisitos) e pelos mais rasos, até 44 mil caracteres. Ignora `node_modules`, `.git`, builds e arquivos com `env`, `secret`, `token` ou `password` no nome. As notas dessas reuniões vão para uma subpasta com o nome do projeto dentro da pasta de notas, nunca para dentro do repositório do projeto.

## Limites conhecidos

- **"Fora da captura" depende do app que captura.** `screencapture` e o ScreenCaptureKit respeitam a marca (medido com `scripts/capture-probe.swift`), mas o macOS não garante isso para todo app. Teste no Zoom, no Meet ou no Teams que você usa antes de confiar.
- **O ponto laranja do microfone** é do sistema e aparece com qualquer app gravando, inclusive o da própria chamada.
- **Eu x eles** é uma estimativa por energia do sinal. Sem fone, a voz dos outros entra no microfone e a marca erra.
- **Ler a tela** só pega texto que o app expõe para acessibilidade. Canvas, vídeo e imagens ficam de fora.
- O atualizador automático está desligado neste fork, para o app não ser trocado pelo Meetily original.

## Uso responsável

Avise as pessoas que a conversa está sendo gravada e respeite a lei do seu país sobre gravação. Muitas entrevistas e provas proíbem ajuda externa: o copiloto não muda essas regras, e quem decide usá-lo é responsável por isso.

## Mudanças

Veja o [CHANGELOG](CHANGELOG.md).

---

<details>
<summary><b>README original do Meetily</b></summary>

<div align="center" style="border-bottom: none">
    <h1>
        <img src="docs/Meetily-6.png" style="border-radius: 10px;" />
        <br>
        Privacy-First AI Meeting Assistant
    </h1>
    <a href="https://trendshift.io/repositories/21958" target="_blank"><img src="https://trendshift.io/api/badge/repositories/21958" alt="Zackriya-Solutions%2Fmeetily | Trendshift" style="width: 250px; height: 55px;" width="250" height="55"/></a>
    <br>
    <br>
    <a href="https://github.com/Zackriya-Solutions/meetily/releases/"><img src="https://img.shields.io/badge/Pre_Release-Link-brightgreen" alt="Pre-Release"></a>
    <a href="https://github.com/Zackriya-Solutions/meetily/releases"><img alt="GitHub Repo stars" src="https://img.shields.io/github/stars/Zackriya-Solutions/meetily?style=flat">
</a>
 <a href="https://github.com/Zackriya-Solutions/meetily/releases"> <img alt="GitHub Downloads (all assets, all releases)" src="https://img.shields.io/github/downloads/Zackriya-Solutions/meetily/total?style=plastic"> </a>
    <a href="https://github.com/Zackriya-Solutions/meetily/releases"><img src="https://img.shields.io/badge/License-MIT-blue" alt="License"></a>
    <a href="https://github.com/Zackriya-Solutions/meetily/releases"><img src="https://img.shields.io/badge/Supported_OS-macOS,_Windows-white" alt="Supported OS"></a>
    <a href="https://github.com/Zackriya-Solutions/meetily/releases"><img alt="GitHub Tag" src="https://img.shields.io/github/v/tag/Zackriya-Solutions/meetily?include_prereleases&color=yellow">
</a>
    <br>
    <h3>
    <br>
    Open Source • Privacy-First • Enterprise-Ready
    </h3>
    <p align="center">
    Get latest <a href="https://www.zackriya.com/meetily-subscribe/"><b>Product updates</b></a> <br><br>
    <a href="https://meetily.ai"><b>Website</b></a> •
    <a href="https://www.linkedin.com/company/106363062/"><b>LinkedIn</b></a> •
    <a href="https://discord.gg/crRymMQBFH"><b>Meetily Discord</b></a> •
    <a href="https://discord.com/invite/vCFJvN4BwJ"><b>Privacy-First AI</b></a> •
    <a href="https://www.reddit.com/r/meetily/"><b>Reddit</b></a>
</p>
    <p align="center">

A privacy-first AI meeting assistant that captures, transcribes, and summarizes meetings entirely on your infrastructure. Built by expert AI engineers passionate about data sovereignty and open source solutions. Perfect for enterprises that need advanced meeting intelligence without compromising on privacy, compliance, or control.

</p>

<p align="center">
    <img src="docs/meetily_demo.gif" width="650" alt="Meetily Demo" />
    <br>
    <a href="https://youtu.be/6FnhSC_eSz8">View full Demo Video</a>
</p>

</div>

---

> **Meetily PRO Upgrade Offer** - Meetily PRO is available for users who need speaker identification, API, MCP and other integrations, advanced exports, custom summary workflows, and team-ready features. Use coupon code **LAUNCH20** for **20% off** until the next Meetily Community Edition release. Pro adds speaker identification (who said what), custom summary templates, PDF/DOCX export, and MCP, CLI and webhook integrations. [Explore Meetily PRO →](https://meetily.ai/pro/)

---

<details>
<summary>Table of Contents</summary>

- [Introduction](#introduction)
- [Why Meetily?](#why-meetily)
- [Features](#features)
- [Installation](#installation)
- [Key Features in Action](#key-features-in-action)
- [System Architecture](#system-architecture)
- [For Developers](#for-developers)
- [Meetily PRO](#meetily-pro)
- [Contributing](#contributing)
- [License](#license)

</details>

## Introduction

Meetily is a privacy-first AI meeting assistant that runs entirely on your local machine. It captures your meetings, transcribes them in real-time, and generates summaries with a local model by default. Audio and transcription never leave your device. If you choose a cloud AI provider for summaries, only the transcript text is sent to it. This makes it the perfect solution for professionals and enterprises who need to maintain complete control over their sensitive information.

## Why Meetily?

While there are many meeting transcription tools available, this solution stands out by offering:

- **Privacy First:** All processing happens locally on your device.
- **Cost-Effective:** Uses open-source AI models instead of expensive APIs.
- **Flexible:** Works offline and supports multiple meeting platforms.
- **Customizable:** Self-host and modify for your specific needs.

<details>

Note: Official builds are only on meetily.ai and github.com/Zackriya-Solutions/meetily/releases.
    
<summary>The Privacy Problem</summary>

Meeting AI tools create significant privacy and compliance risks across all sectors:

- **$4.4M average cost per data breach** (IBM 2024)
- **€5.88 billion in GDPR fines** issued by 2025
- **400+ unlawful recording cases** filed in California this year

Whether you're a defense consultant, enterprise executive, legal professional, or healthcare provider, your sensitive discussions shouldn't live on servers you don't control. Cloud meeting tools promise convenience but deliver privacy nightmares with unclear data storage practices and potential unauthorized access.

**Meetily solves this:** Complete data sovereignty on your infrastructure, zero vendor lock-in, and full control over your sensitive conversations.

</details>

## Features

- **Local First:** All processing is done on your machine. No data ever leaves your computer.
- **Real-time Transcription:** Get a live transcript of your meeting as it happens.
- **AI-Powered Summaries:** Generate summaries of your meetings using powerful language models.
- **Multi-Platform:** Native apps for Windows and macOS (Apple Silicon). On Linux, build from source.
- **Open Source:** Meetily is open source and free to use.
- **Flexible AI Provider Support:** Choose from Ollama (local), Claude, Groq, OpenRouter, or use your own OpenAI-compatible endpoint.

## Installation

### Windows and macOS

| Platform | Download Link | Instructions |
|----------|---------------|-------------|
| **Windows (x64)** | [.exe installer](https://github.com/Zackriya-Solutions/meetily/releases/download/v0.5.0/meetily_0.5.0_x64-setup.exe) | Download and run the installer |
| **macOS (Apple Silicon)** | [.dmg installer](https://github.com/Zackriya-Solutions/meetily/releases/download/v0.5.0/meetily_0.5.0_aarch64.dmg) | Open the installer, drag **Meetily** to Applications, then open it from Applications |

> **Windows compatibility:** The packaged installer uses a Vulkan-enabled Whisper build. It requires an AVX2-capable x64 CPU; AVX-512 is not required. CUDA acceleration requires a source build configured with a compatible NVIDIA CUDA toolchain.

### Linux (recommended): one-line install

Requires x86_64 Linux with glibc 2.35 or newer (.deb preferred, otherwise AppImage).

```sh
curl -fsSL https://raw.githubusercontent.com/Zackriya-Solutions/meetily/main/scripts/install-linux.sh | sh
```

<details>
<summary><b>Linux: installer options and manual installation</b></summary>

Pass options after `sh -s --`:

```sh
# Install the AppImage instead of the .deb
curl -fsSL https://raw.githubusercontent.com/Zackriya-Solutions/meetily/main/scripts/install-linux.sh | sh -s -- --appimage

# Uninstall (keeps your meetings and settings unless you add --purge)
curl -fsSL https://raw.githubusercontent.com/Zackriya-Solutions/meetily/main/scripts/install-linux.sh | sh -s -- --uninstall
```

Run it with `--help` to see all options.

#### Manual install (.deb / AppImage)

| Package | Download Link | Instructions |
|---------|---------------|--------------|
| **.deb** (x64, Debian/Ubuntu-compatible) | [.deb package](https://github.com/Zackriya-Solutions/meetily/releases/download/v0.5.0/meetily_0.5.0_amd64.deb) | `sudo apt install ./meetily_0.5.0_amd64.deb`, or alternatively `sudo dpkg -i meetily_0.5.0_amd64.deb` |
| **AppImage** (x64) | [AppImage](https://github.com/Zackriya-Solutions/meetily/releases/download/v0.5.0/meetily_0.5.0_amd64.AppImage) | `chmod +x meetily_0.5.0_amd64.AppImage`, then `./meetily_0.5.0_amd64.AppImage`. System dependencies still apply; see the [Linux guide](https://github.com/Zackriya-Solutions/meetily/blob/main/docs/building_in_linux.md) |

</details>

To build from source, see [Building on Linux](docs/building_in_linux.md) or [General Build Instructions](docs/BUILDING.md).

## Key Features in Action

### 🎯 Local Transcription

Transcribe meetings entirely on your device using **Whisper** or **Parakeet** models. No cloud required.

<p align="center">
    <img src="docs/home.png" width="650" style="border-radius: 10px;" alt="Meetily Demo" />
</p>

### 📥 Import & Enhance `Beta`

Import existing audio files to generate transcripts, or enhance to re-transcribe any recorded meeting with a different model or language, all processed locally.

> Contributed by [Jeremi Joslin](https://github.com/jeremi), improved by [Vishnu P S](https://github.com/p-s-vishnu) and [Mohammed Safvan](https://github.com/mohammedsafvan)

<p align="center">
    <img src="docs/meetily-export.gif" width="650" style="border-radius: 10px;" alt="Import and Enhance" />
</p>

### 🤖 AI-Powered Summaries

Generate meeting summaries with your choice of AI provider. **Ollama** (local) is recommended, with support for Claude, Groq, OpenRouter, and OpenAI.

<p align="center">
    <img src="docs/summary.png" width="650" style="border-radius: 10px;" alt="Summary generation" />
</p>

<p align="center">
    <img src="docs/editor1.png" width="650" style="border-radius: 10px;" alt="Editor Summary generation" />
</p>

### 🔒 Privacy-First Design

All data stays on your machine. Transcription models, recordings, and transcripts are stored locally.

<p align="center">
    <img src="docs/settings.png" width="650" style="border-radius: 10px;" alt="Local Transcription and storage" />
</p>

### 🌐 Custom OpenAI Endpoint Support

Use your own OpenAI-compatible endpoint for AI summaries. Perfect for organizations with custom AI infrastructure or preferred providers.

<p align="center">
    <img src="docs/custom.png" width="650" style="border-radius: 10px;" alt="Custom OpenAI Endpoint Configuration" />
</p>

### 🎙️ Professional Audio Mixing

Capture microphone and system audio simultaneously with intelligent ducking and clipping prevention.

<p align="center">
    <img src="docs/audio.png" width="650" style="border-radius: 10px;" alt="Device selection" />
</p>

### ⚡ GPU Acceleration

Acceleration depends on the platform and build you use:

- **macOS packages:** Metal and CoreML are enabled automatically.
- **Windows packages:** Whisper is built with Vulkan support.
- **Linux:** Build from source with the acceleration configuration appropriate for your system.

CUDA is available through an appropriately configured NVIDIA source build; the standard Windows installer does not select it automatically.

## System Architecture

Meetily is a single, self-contained application built with [Tauri](https://tauri.app/). It uses a Rust-based backend to handle all the core logic, and a Next.js frontend for the user interface.

For more details, see the [Architecture documentation](docs/architecture.md).

## For Developers

If you want to contribute to Meetily or build it from source, you'll need to have Rust and Node.js installed. For detailed build instructions, please see the [Building from Source guide](docs/BUILDING.md).

## Meetily Pro

<p align="center">
    <img src="docs/pv2.1.png" width="650" style="border-radius: 10px;" alt="Upcoming version" />
</p>

**Meetily PRO** is a professional solution with advanced features for serious users and teams. 

### Community Thank-You Offer

Meetily Community Edition will remain **free and open source (MIT)**. PRO exists for users and teams who want a more advanced meeting workflow, including speaker identification, custom summary templates, advanced exports, auto-meeting detection, and AI assistant integrations (MCP, CLI, webhooks), and self-hosted deployment options for teams.

For the community that helped Meetily grow, we are making the upgrade easier: use coupon code **LAUNCH20** for **20% off Meetily PRO** until the next Meetily Community Edition release.

### Key Advantages Over Community Edition:

- **Custom Summary Templates**: Tailor summaries to your specific workflow and needs
- **Advanced Export Options**: PDF, DOCX, and Markdown exports with formatting
- **Auto-detect and Join Meetings**: Automatic meeting detection and joining
- **Speaker Identification**: Who said what, on your device, live and on imported audio
- **Chat with Meetings**: AI-powered meeting insights and queries *(Coming Soon)*
- **Calendar Integration**: Seamless integration with your calendar *(Coming Soon)*
- **Self-Hosted Deployment**: Deploy on your own infrastructure for teams with our enterprise plan
- **GDPR Compliance Built-In**: Privacy by design architecture with complete audit trails
- **Priority Support**: Dedicated support for PRO users

### Who is PRO for?

- **Teams and organizations** (2-100 users) requiring self-hosted deployment
- **Power users** who need advanced export formats and custom workflows
- **Compliance-focused organizations** requiring GDPR readiness

> **Note:** Meetily Community Edition remains **free & open source forever** (MIT) with local transcription, AI summaries, and core features. PRO is a separate professional solution for users who need enhanced accuracy and advanced capabilities.

Pro is $10/user/month, billed annually, with a 14-day free trial.

For organizations needing 100+ users or managed compliance solutions, explore [https://meetily.ai/](https://meetily.ai/pricing).

**Learn more about pricing and features:** [https://meetily.ai/pro/](https://meetily.ai/pro/)

## Contributing

We welcome contributions to Meetily! Before starting, search existing issues and PRs and read [CONTRIBUTING.md](CONTRIBUTING.md). Coding agents should also follow [AGENTS.md](AGENTS.md). Use the [issue forms](https://github.com/Zackriya-Solutions/meetily/issues/new/choose) for actionable bug reports, feature requests, and documentation problems; ask usage questions in the [Meetily community chat](https://discord.gg/crRymMQBFH).

Thanks for all the contributions. Our community is what makes this project possible.

## License

MIT License - Feel free to use this project for your own purposes.

## Acknowledgments

- We borrowed some code from [Whisper.cpp](https://github.com/ggerganov/whisper.cpp).
- We borrowed some code from [Screenpipe](https://github.com/mediar-ai/screenpipe).
- We borrowed some code from [transcribe-rs](https://crates.io/crates/transcribe-rs).
- Thanks to **NVIDIA** for developing the **Parakeet** model.
- Thanks to [istupakov](https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx) for providing the **ONNX conversion** of the Parakeet model.

## Star History

[![Star History Chart](https://api.star-history.com/chart?repos=Zackriya-Solutions/meetily&type=date&legend=top-left)](https://www.star-history.com/?repos=Zackriya-Solutions%2Fmeetily&type=date&legend=bottom-right)

</details>
