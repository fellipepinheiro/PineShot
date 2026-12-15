# PineShot

**Capture, anote e compartilhe.** Um produto **Pinheiro Soluções**.

Ferramenta de captura de tela para Windows escrita em Rust, no estilo do ShareX: fica na bandeja do sistema, responde a atalhos globais, abre um editor de anotações e envia as imagens para a nuvem.

## Recursos

| Área | O que faz |
|---|---|
| Captura | Região (com detecção de janela e monitor sob o cursor, lupa e mira), tela inteira (todos os monitores), janela ativa e monitor atual. Atraso opcional e cursor opcional. |
| Anotação ao vivo | Depois de selecionar a região, a barra do editor aparece sobre ela: desenhe (seta, formas, texto, etapas, pixelar, desfocar…) e confirme com **Enter**, ou siga para o editor completo. |
| Gravação de tela | **MP4** (H.264 nativo do Windows via Media Foundation, sem FFmpeg) ou **GIF** animado de uma região, janela ou monitor. Moldura vermelha marca a área gravada e a barra REC (parar/descartar) fica invisível no vídeo. O mesmo atalho para a gravação. |
| Seletor de cor | Lupa com zoom de pixel; copia `#RRGGBB` (tecla **C** durante a seleção de região também funciona). |
| Editor | Seta, retângulo, elipse, linha, caneta, marca-texto, texto, etapas numeradas, pixelar, desfocar e cortar. Desfazer/refazer, zoom (Ctrl+roda), mover (botão do meio/direito), copiar, salvar como. |
| Pós-captura | Abrir no editor → salvar → copiar imagem → enviar → copiar link → notificação (cada etapa configurável). |
| Upload | Imgur (Client ID) ou **uploaders personalizados compatíveis com `.sxcu`** (multipart, binary, form, JSON; modelos `{json:caminho}`, `$json:caminho$`, `{response}`, `{filename}`). Importa e exporta `.sxcu`. |
| Histórico | Miniaturas, filtro, abrir, mostrar na pasta, editar, reenviar, copiar caminho e link, e link de exclusão. |
| Sistema | Ícone na bandeja, instância única, iniciar com o Windows (`--silent`), DPI por monitor. |

### Atalhos padrão

| Ação | Atalho |
|---|---|
| Capturar região | `Ctrl+PrintScreen` |
| Tela inteira | `PrintScreen` |
| Janela ativa | `Alt+PrintScreen` |
| Monitor atual | `Shift+PrintScreen` |
| Gravar vídeo (MP4) — iniciar/parar | `Ctrl+Shift+PrintScreen` |
| Gravar GIF — iniciar/parar | `Ctrl+Alt+PrintScreen` |

No Windows 11, desative *Configurações › Acessibilidade › Teclado › "Usar a tecla Print Screen para abrir a captura de tela"* para liberar a tecla PrintScreen.

## Compilar

Pré-requisitos: [Rust](https://rustup.rs) e o Visual Studio Build Tools (C++).

```powershell
# Recomendado: build fora do OneDrive, para não sincronizar GBs de arquivos intermediários
$env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\PineShot-build"
cargo build --release
# Executável: $env:LOCALAPPDATA\PineShot-build\release\PineShot.exe
```

`cargo test` roda os testes do motor de modelos de upload.

## Instalar nas máquinas

O PineShot é instalado em `C:\Program Files\PineShot`, com atalho no menu Iniciar e entrada em "Aplicativos instalados" (para desinstalar). Configurações e histórico ficam em `%APPDATA%\PineShot`, por usuário.

**Sem ferramentas extras.** Copie `installer\install.ps1` e o `PineShot.exe` para a mesma pasta e rode:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

Opções: `-Exe caminho\PineShot.exe`, `-NoStartup` (não iniciar com o Windows), `-Uninstall`.

**Instalador `.exe` (Inno Setup 6).** Gera `dist\PineShot-Setup-0.1.0.exe`, que também instala em `C:\Program Files\PineShot` e aceita instalação silenciosa (`/VERYSILENT`):

```powershell
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" installer\PineShot.iss
```

## Estrutura

```
build.rs          gera o .ico a partir do logo e embute os recursos no .exe
src/main.rs       loop principal (bandeja/atalhos) e fluxo de captura
src/app.rs        estado central: configurações, histórico, bandeja, atalhos e uploads
src/capture.rs    captura GDI, monitores e janelas (Win32)
src/overlay.rs    seleção de região e de cor em tela cheia
src/editor.rs     editor de anotações (egui)
src/record.rs     gravação MP4 (Media Foundation) / GIF, moldura e barra REC
src/render.rs     rasterização final das anotações (tiny-skia + ab_glyph)
src/upload.rs     uploaders .sxcu e Imgur
src/history.rs    histórico (JSON)
src/config.rs     configurações (JSON), nomes de arquivo e salvamento
src/branding.rs   cores, fontes e tema da Pinheiro Soluções
src/logo.rs       logo desenhado em código (ícone do app, da bandeja e das janelas)
```

Os dados ficam em `%APPDATA%\PineShot\` (`settings.json` e `history.json`). As capturas são salvas por padrão em `Imagens\PineShot\AAAA-MM\`.

Para mudar a paleta da marca, edite as constantes em `src/branding.rs` e `src/logo.rs`.

## Ainda não implementado (em relação ao ShareX)

Gravação de áudio, OCR, leitor de QR code, captura com rolagem, fluxos de trabalho múltiplos e encurtadores de URL.

---
© 2026 Pinheiro Soluções
