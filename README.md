# PineShot

**Capture, anote e compartilhe.** Um produto **Pinheiro Soluções**.

Ferramenta de captura de tela para Windows escrita em Rust, no estilo do ShareX: fica na bandeja do sistema, responde a atalhos globais, abre um editor de anotações e envia as imagens para a nuvem.

## Recursos

| Área | O que faz |
|---|---|
| Captura | Região (com detecção de janela e monitor sob o cursor, lupa e mira), tela inteira (todos os monitores), janela ativa e monitor atual. Atraso opcional e cursor opcional. |
| Captura com rolagem | Selecione a área: o PineShot rola a página e costura tudo numa imagem alta, com cabeçalhos e rodapés fixos aparecendo uma vez só. **Esc** encerra antes do fim. |
| Anotação ao vivo | Depois de selecionar a região, a barra do editor aparece sobre ela: desenhe (seta, formas, texto, etapas, pixelar, desfocar…) e confirme com **Enter**, ou siga para o editor completo. |
| Gravação de tela | **MP4** (H.264 nativo do Windows via Media Foundation, sem FFmpeg) ou **GIF** animado de uma região, janela ou monitor. Moldura vermelha marca a área gravada e a barra REC (parar/descartar) fica invisível no vídeo. O mesmo atalho para a gravação. |
| Áudio | O MP4 pode incluir o **som do sistema**, o **microfone** ou os dois (AAC). Vem desligado; escolha na tela inicial ou em *Configurações › Geral*. |
| OCR | Copia o texto de uma área da tela com o OCR nativo do Windows, sem enviar nada para a internet. |
| QR code | Lê um ou vários códigos de uma área da tela, inclusive em modo escuro. Mostra o conteúdo; o link só abre se você clicar. |
| Fluxos de trabalho | Crie quantos quiser em *Configurações › Fluxos*: cada um com ação, atalho, atraso, áudio, tarefas pós-captura e destino próprios. Aparecem na tela inicial e na bandeja. |
| Encurtador de URL | is.gd, v.gd, TinyURL ou personalizado (`.sxcu` do tipo URLShortener, com `{input}`). Encurta o link copiado ou, se ativado, os links dos uploads. |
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

Rolagem, OCR, QR code, encurtador e fluxos vêm sem atalho; defina-os em *Configurações*.

No Windows 11, desative *Configurações › Acessibilidade › Teclado › "Usar a tecla Print Screen para abrir a captura de tela"* para liberar a tecla PrintScreen.

## Compilar

Pré-requisitos: [Rust](https://rustup.rs) e o Visual Studio Build Tools (C++).

```powershell
# Recomendado: build fora do OneDrive, para não sincronizar GBs de arquivos intermediários
$env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\PineShot-build"
cargo build --release
# Executável: $env:LOCALAPPDATA\PineShot-build\release\PineShot.exe
```

`cargo test` roda os testes automáticos. Dois são manuais, porque fazem som ou movem o mouse: `audio_sincronizado` e `rola_janela_real` (veja os comentários no código).

## Instalar nas máquinas

O `PineShot.exe` é um executável nativo e autônomo: não precisa do Rust nem do Visual C++ Redistributable (o runtime C é embutido via `.cargo/config.toml`). Funciona no Windows 10 e 11 (64 bits).

O PineShot é instalado em `C:\Program Files\PineShot`, com atalho no menu Iniciar e entrada em "Aplicativos instalados" (para desinstalar). Configurações e histórico ficam em `%APPDATA%\PineShot`, por usuário.

**MSI (recomendado para distribuir).** `dist\PineShot-0.2.0-x64.msi`: duplo clique, ou instalação silenciosa/em massa (GPO, Intune):

```powershell
msiexec /i PineShot-0.2.0-x64.msi /qn
```

Para gerar o MSI (usa o WiX 5; `cargo build --release` incluso):

```powershell
powershell -ExecutionPolicy Bypass -File installer\build-msi.ps1
```

**Script PowerShell (sem ferramentas extras).** Copie `installer\install.ps1` e o `PineShot.exe` para a mesma pasta e rode:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

Opções: `-Exe caminho\PineShot.exe`, `-NoStartup` (não iniciar com o Windows), `-Uninstall`.

**Instalador `.exe` (Inno Setup 6).** Gera `dist\PineShot-Setup-0.2.0.exe`, que também instala em `C:\Program Files\PineShot` e aceita instalação silenciosa (`/VERYSILENT`):

```powershell
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" installer\PineShot.iss
```

## Linux (Fedora e outras distribuições) — AppImage

`dist/PineShot-0.2.0-x86_64.AppImage` roda em qualquer distribuição x86_64 com glibc 2.28 ou mais nova (Fedora 29+, Ubuntu 20.04+, Debian 10+), sem instalar dependências:

```bash
chmod +x PineShot-0.2.0-x86_64.AppImage
./PineShot-0.2.0-x86_64.AppImage
```

Para integrá-lo ao menu de aplicativos, use o [Gear Lever](https://flathub.org/apps/it.mijorus.gearlever) (Flathub) ou copie para `~/Applications`.

**Atalhos de teclado.** O Wayland não deixa aplicativos registrarem atalhos globais. Crie-os em *Configurações › Teclado › Atalhos de teclado › Atalhos personalizados*, apontando para o AppImage com um destes argumentos (uma instância já aberta recebe o pedido):

| Argumento | Ação |
|---|---|
| `--region` | Capturar região (com anotação ao vivo) |
| `--fullscreen` | Capturar tela inteira |
| `--window` | Janela ativa (no Wayland, tela inteira) |
| `--color` | Seletor de cor |
| `--record-gif` / `--record-video` | Gravar (somente em sessões X11) |
| `--ocr` / `--qr` | Copiar texto / ler QR code |
| `--scroll` | Captura com rolagem (somente em sessões X11) |
| `--shorten` | Encurtar o link copiado |
| `"--workflow=Nome"` | Executar um fluxo de trabalho |
| `--open` / `--folder` | Abrir o PineShot / a pasta de capturas |

**Diferenças em relação ao Windows:**
- **Captura:** no Wayland (padrão do Fedora), passa pelo portal do sistema. Na primeira vez, o GNOME pede permissão. A seleção não "encaixa" em janelas, porque o Wayland não informa onde elas estão.
- **Gravação de vídeo/GIF:** ainda não funciona no Wayland, só em sessões X11. O MP4 usa o `ffmpeg` instalado no sistema (`sudo dnf install ffmpeg-free`).
- **Áudio:** gravado pelo `ffmpeg` via PulseAudio/PipeWire.
- **OCR:** usa o Tesseract do sistema (`sudo dnf install tesseract tesseract-langpack-por`).
- **Captura com rolagem:** só em sessões X11; o Wayland não deixa um programa rolar a janela de outro.
- **Bandeja:** não há ícone de bandeja (o GNOME não exibe por padrão). Abrir o PineShot de novo traz a janela principal.

**Compilar o AppImage** (em qualquer Linux ou WSL; sem `sudo` nem pacotes `-dev`: usa rustup + zig + cargo-zigbuild):

```bash
packaging/linux/build-appimage.sh
```

## Estrutura

```
build.rs          gera o .ico a partir do logo e embute os recursos no .exe
src/main.rs       loop principal (bandeja/atalhos) e fluxo de captura
src/app.rs        estado central: configurações, histórico, bandeja, atalhos e uploads
src/capture.rs    captura GDI, monitores e janelas (Win32)
src/capture_linux.rs  captura no Linux: X11 (x11rb) e Wayland (portal XDG via D-Bus)
src/instance.rs   instância única e comandos de linha (--region etc.) por plataforma
src/overlay.rs    seleção de região e de cor em tela cheia
src/editor.rs     editor de anotações (egui)
src/scroll.rs     captura com rolagem e costura dos quadros
src/input.rs      roda do mouse, cursor e tecla Esc por plataforma
src/audio.rs      som do sistema e microfone (WASAPI)
src/ocr.rs        OCR (Windows.Media.Ocr; Tesseract no Linux)
src/qr.rs         leitor de QR code
src/textwindow.rs janela de resultado do OCR e do QR code
src/workflow.rs   fluxos de trabalho
src/record.rs     gravação MP4 (Media Foundation no Windows, ffmpeg no Linux) / GIF, moldura e barra REC
installer/        MSI (WiX), script PowerShell e Inno Setup
packaging/linux/  AppImage (AppRun, .desktop, scripts de build)
src/render.rs     rasterização final das anotações (tiny-skia + ab_glyph)
src/upload.rs     uploaders .sxcu, Imgur e encurtadores de URL
src/history.rs    histórico (JSON)
src/config.rs     configurações (JSON), nomes de arquivo e salvamento
src/branding.rs   cores, fontes e tema da Pinheiro Soluções
src/logo.rs       logo desenhado em código (ícone do app, da bandeja e das janelas)
```

Os dados ficam em `%APPDATA%\PineShot\` (`settings.json` e `history.json`). As capturas são salvas por padrão em `Imagens\PineShot\AAAA-MM\`.

Para mudar a paleta da marca, edite as constantes em `src/branding.rs` e `src/logo.rs`.

---
© 2026 Pinheiro Soluções
